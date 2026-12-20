//! A workspace is one thesis folder. Everything lives inside it, so the folder
//! can be copied to a USB stick or synced and keeps working:
//!
//! ```text
//! my-thesis/
//!   main.tex, chapters/…          LaTeX sources
//!   references.bib                generated from the library
//!   papers/                       attached PDFs
//!   build/                        compiler output
//!   .spine/ settings.json         workspace settings
//!   .spine/ library.json          papers, notes, annotations
//! ```

use crate::compiler::CompileSettings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const META_DIR: &str = ".spine";
/// The folder's name before the app was called Spine; moved on open.
pub const LEGACY_META_DIR: &str = ".thesis";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSettings {
    /// Main LaTeX file relative to the root.
    pub main_file: String,
    /// Compile the open .tex file instead, when it is a whole document
    /// (has \documentclass); the main file otherwise.
    pub compile_open_file: bool,
    /// Generated bibliography file relative to the root.
    pub bib_file: String,
    /// Folder for attached paper PDFs relative to the root.
    pub papers_dir: String,
    pub compile: CompileSettings,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            main_file: "main.tex".into(),
            compile_open_file: false,
            bib_file: "references.bib".into(),
            papers_dir: "papers".into(),
            compile: CompileSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNode {
    pub name: String,
    /// Path relative to the workspace root with `/` separators.
    pub rel: String,
    pub is_dir: bool,
    pub children: Vec<FileNode>,
}

#[derive(Debug, Clone)]
pub struct Workspace {
    pub root: PathBuf,
    pub settings: WorkspaceSettings,
}

pub const TEXT_EXTENSIONS: &[&str] = &["tex", "bib", "sty", "cls", "bst", "bbx", "cbx", "md", "txt", "tikz", "csv", "dat", "ltx", "def", "cfg"];

pub fn is_text_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TEXT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Theses made before the rename keep their data in `.thesis/`: move it to
/// `.spine/`. If both exist, `.spine/` wins and `.thesis/` is left alone.
pub fn migrate_meta_dir(root: &Path) -> Result<(), String> {
    let old = root.join(LEGACY_META_DIR);
    let new = root.join(META_DIR);
    if old.is_dir() && !new.exists() {
        std::fs::rename(&old, &new).map_err(|e| format!("Could not move {} to {}: {e}", old.display(), new.display()))?;
    }
    Ok(())
}

impl Workspace {
    pub fn meta_dir(&self) -> PathBuf {
        self.root.join(META_DIR)
    }
    pub fn settings_path(&self) -> PathBuf {
        self.meta_dir().join("settings.json")
    }
    pub fn library_path(&self) -> PathBuf {
        self.meta_dir().join("library.json")
    }
    pub fn bib_path(&self) -> PathBuf {
        self.root.join(&self.settings.bib_file)
    }
    /// Where attached PDFs go. Always a dedicated sub-folder: a setting that
    /// would put them in the root (next to the .tex files), outside the
    /// workspace, or in the build or `.spine` folders falls back to `papers/`.
    pub fn papers_dir(&self) -> PathBuf {
        if self.papers_dir_problem().is_some() {
            return self.root.join(WorkspaceSettings::default().papers_dir);
        }
        self.root.join(&self.settings.papers_dir)
    }

    /// Why the configured papers folder can't be used, if it can't.
    pub fn papers_dir_problem(&self) -> Option<&'static str> {
        use crate::fsutil::normalize;
        let root = normalize(&self.root);
        let dir = normalize(&self.root.join(self.settings.papers_dir.trim()));
        let out = normalize(&self.out_dir());
        if dir == root {
            Some("must be a sub-folder, so PDFs don't mix with the .tex files")
        } else if !dir.starts_with(&root) {
            Some("must be inside the project folder")
        } else if dir.starts_with(&out) || out.starts_with(&dir) {
            Some("can't overlap the build folder")
        } else if dir.starts_with(normalize(&self.meta_dir())) {
            Some("can't be inside .spine")
        } else {
            None
        }
    }
    pub fn main_path(&self) -> PathBuf {
        self.root.join(&self.settings.main_file)
    }
    pub fn out_dir(&self) -> PathBuf {
        self.root.join(&self.settings.compile.out_dir)
    }
    pub fn name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.root.display().to_string())
    }

    /// Open an existing folder as a workspace (any folder works; settings are
    /// created on first save).
    pub fn open(root: &Path) -> Result<Self, String> {
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let root = crate::fsutil::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        migrate_meta_dir(&root)?;
        let settings_path = root.join(META_DIR).join("settings.json");
        let mut settings = match std::fs::read_to_string(&settings_path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", settings_path.display()))?,
            Err(_) => WorkspaceSettings::default(),
        };
        if !root.join(&settings.main_file).is_file()
            && let Some(main) = guess_main_file(&root) {
                log::info!("{} not found, using {main} as the main file", settings.main_file);
                settings.main_file = main;
            }
        log::debug!("project settings: {settings:?}");
        Ok(Self { root, settings })
    }

    /// Create a new thesis in `root` from `template`. Existing files are
    /// never overwritten; a folder that already has a main.tex is refused.
    pub fn create(root: &Path, title: &str, author: &str, template: Template) -> Result<Self, String> {
        log::info!("creating a new project in {}", root.display());
        if root.join("main.tex").exists() {
            return Err(format!("{} already contains a main.tex — open it instead", root.display()));
        }
        std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let write = |rel: &str, content: String| -> Result<(), String> {
            let p = root.join(rel);
            if p.exists() {
                return Ok(());
            }
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&p, content).map_err(|e| format!("{}: {e}", p.display()))
        };
        match template {
            Template::Thesis => {
                std::fs::create_dir_all(root.join("figures")).map_err(|e| e.to_string())?;
                write("main.tex", main_template(title, author))?;
                for (file, chapter) in TEMPLATE_CHAPTERS {
                    write(
                        &format!("chapters/{file}.tex"),
                        format!("\\chapter{{{chapter}}}\n\\label{{ch:{file}}}\n\n% TODO: write the {} chapter\n", chapter.to_lowercase()),
                    )?;
                }
            }
            Template::Empty => write("main.tex", empty_template(title, author))?,
        }
        write("references.bib", crate::library::BIB_HEADER.to_string())?;
        write(".gitignore", crate::git::GITIGNORE.into())?;
        let ws = Self::open(root)?;
        std::fs::create_dir_all(ws.papers_dir()).map_err(|e| e.to_string())?;
        ws.save_settings()?;
        Ok(ws)
    }

    /// Why a new thesis can't be created at `root`, if it can't.
    pub fn check_new_location(root: &Path) -> Option<String> {
        if root.join("main.tex").exists() {
            Some("That folder already has a main.tex. Open it instead, or pick another name.".into())
        } else if root.is_file() {
            Some("A file with that name already exists.".into())
        } else {
            None
        }
    }

    pub fn save_settings(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.settings).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(&self.settings_path(), json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Text files of the workspace as a tree (build, papers and hidden folders excluded).
    pub fn file_tree(&self) -> Vec<FileNode> {
        let skip: Vec<PathBuf> = vec![self.out_dir(), self.papers_dir()];
        list_dir(&self.root, &self.root, &skip, 0)
    }

    pub fn rel(&self, path: &Path) -> String {
        crate::fsutil::relative_to(path, &self.root).unwrap_or_else(|| path.display().to_string())
    }
}

fn list_dir(dir: &Path, root: &Path, skip: &[PathBuf], depth: usize) -> Vec<FileNode> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut nodes: Vec<FileNode> = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || skip.contains(&path) {
            continue;
        }
        let rel = crate::fsutil::relative_to(&path, root).unwrap_or_else(|| name.clone());
        if path.is_dir() {
            if depth >= 8 || name == "node_modules" || name == "target" {
                continue;
            }
            let children = list_dir(&path, root, skip, depth + 1);
            // Folders without text files are left out, except empty ones
            // (just made with New folder).
            let empty = std::fs::read_dir(&path).is_ok_and(|mut rd| rd.next().is_none());
            if !children.is_empty() || empty {
                nodes.push(FileNode { name, rel, is_dir: true, children });
            }
        } else if is_text_file(&path) {
            nodes.push(FileNode { name, rel, is_dir: false, children: vec![] });
        }
    }
    // Folders first, then files; alphabetical.
    nodes.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    nodes
}

/// Find the file containing `\documentclass` at the top level (prefers main/thesis names).
pub fn guess_main_file(root: &Path) -> Option<String> {
    let mut candidates: Vec<String> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "tex"))
        .filter(|e| std::fs::read_to_string(e.path()).map(|s| s.contains("\\documentclass")).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    candidates.sort_by_key(|n| (!matches!(n.as_str(), "main.tex" | "thesis.tex"), n.clone()));
    candidates.into_iter().next()
}

/// Starting point of a new thesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Template {
    /// Report class, title page, abstract, contents, five chapters, natbib.
    #[default]
    Thesis,
    /// Only a minimal main.tex with the bibliography wired up.
    Empty,
}

const TEMPLATE_CHAPTERS: [(&str, &str); 5] =
    [("introduction", "Introduction"), ("background", "Background"), ("methods", "Methods"), ("results", "Results"), ("conclusion", "Conclusion")];

fn empty_template(title: &str, author: &str) -> String {
    let title = if title.trim().is_empty() { "My Project" } else { title.trim() };
    let author = if author.trim().is_empty() { "Your Name" } else { author.trim() };
    format!(
        r"\documentclass{{report}}

\usepackage[T1]{{fontenc}}
\usepackage[round,authoryear]{{natbib}}

\title{{{title}}}
\author{{{author}}}

\begin{{document}}

\maketitle

\bibliographystyle{{plainnat}}
\bibliography{{references}}

\end{{document}}
"
    )
}

/// A folder name for a thesis title: lowercase words joined by dashes.
pub fn folder_name_for(title: &str) -> String {
    let mut out = String::new();
    let words = title.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '/' | ':' | ',' | '.')).map(crate::bibtex::to_ascii_key_part);
    for word in words.filter(|w| !w.is_empty()).take(6) {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&word);
    }
    if out.is_empty() { "my-project".into() } else { out }
}

fn main_template(title: &str, author: &str) -> String {
    let title = if title.trim().is_empty() { "My Project" } else { title.trim() };
    let author = if author.trim().is_empty() { "Your Name" } else { author.trim() };
    format!(
        r"\documentclass[11pt,a4paper,oneside]{{report}}

\usepackage[utf8]{{inputenc}}
\usepackage[T1]{{fontenc}}
\usepackage{{lmodern}}
\usepackage{{microtype}}
\usepackage{{amsmath,amssymb}}
\usepackage{{graphicx}}
\usepackage{{booktabs}}
\usepackage[margin=2.5cm]{{geometry}}
\usepackage[round,authoryear]{{natbib}}
\usepackage[hidelinks]{{hyperref}}

\graphicspath{{{{figures/}}}}

\title{{{title}}}
\author{{{author}}}
\date{{\today}}

\begin{{document}}

\maketitle

\begin{{abstract}}
% TODO: write the abstract
\end{{abstract}}

\tableofcontents

\include{{chapters/introduction}}
\include{{chapters/background}}
\include{{chapters/methods}}
\include{{chapters/results}}
\include{{chapters/conclusion}}

\bibliographystyle{{plainnat}}
\bibliography{{references}}

\end{{document}}
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_scaffolds_a_compilable_layout() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("thesis");
        let ws = Workspace::create(&root, "Deep Things", "A. Student", Template::Thesis).unwrap();
        let main = std::fs::read_to_string(ws.main_path()).unwrap();
        assert!(main.contains("\\title{Deep Things}"));
        assert!(main.contains("\\include{chapters/introduction}"));
        assert!(main.contains("\\graphicspath{{figures/}}"));
        assert!(root.join("chapters/conclusion.tex").is_file());
        assert!(ws.settings_path().is_file());
        assert!(ws.papers_dir().is_dir());
        assert!(Workspace::create(&root, "", "", Template::Thesis).is_err(), "refuses to overwrite");
    }

    #[test]
    fn old_thesis_folder_is_moved_to_spine() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".thesis")).unwrap();
        std::fs::write(dir.path().join(".thesis/library.json"), "{}").unwrap();
        std::fs::write(dir.path().join("main.tex"), "\\documentclass{report}").unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        assert!(ws.root.join(".spine/library.json").is_file());
        assert!(!ws.root.join(".thesis").exists());
        // both present: nothing is touched
        std::fs::create_dir_all(dir.path().join(".thesis")).unwrap();
        Workspace::open(dir.path()).unwrap();
        assert!(dir.path().join(".thesis").is_dir() && dir.path().join(".spine/library.json").is_file());
    }

    #[test]
    fn open_loads_settings_and_guesses_main() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.tex"), "just a fragment").unwrap();
        std::fs::write(dir.path().join("thesis.tex"), "\\documentclass{book}").unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        assert_eq!(ws.settings.main_file, "thesis.tex");
        let mut ws = ws;
        ws.settings.papers_dir = "pdfs".into();
        ws.save_settings().unwrap();
        let again = Workspace::open(dir.path()).unwrap();
        assert_eq!(again.settings.papers_dir, "pdfs");
        assert!(Workspace::open(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn papers_folder_never_mixes_with_sources_or_build() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "\\documentclass{report}").unwrap();
        let mut ws = Workspace::open(dir.path()).unwrap();
        let fallback = ws.root.join("papers");
        for bad in ["", ".", "  ", "./", "..", "../elsewhere", "build", "build/pdfs", ".spine", "chapters/.."] {
            ws.settings.papers_dir = bad.into();
            assert!(ws.papers_dir_problem().is_some(), "{bad:?} should be refused");
            assert_eq!(ws.papers_dir(), fallback, "{bad:?} falls back to papers/");
        }
        for good in ["papers", "pdfs", "refs/pdfs"] {
            ws.settings.papers_dir = good.into();
            assert_eq!(ws.papers_dir_problem(), None, "{good:?}");
            assert_eq!(ws.papers_dir(), ws.root.join(good));
        }
    }

    #[test]
    fn file_tree_lists_text_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::create_dir_all(root.join("papers")).unwrap();
        std::fs::create_dir_all(root.join("figures")).unwrap();
        std::fs::write(root.join("main.tex"), "").unwrap();
        std::fs::write(root.join("Zeta.bib"), "").unwrap();
        std::fs::write(root.join("chapters/a.tex"), "").unwrap();
        std::fs::write(root.join("build/main.tex"), "").unwrap();
        std::fs::write(root.join("papers/x.txt"), "").unwrap();
        std::fs::write(root.join("figures/plot.png"), "").unwrap();
        std::fs::write(root.join(".hidden.tex"), "").unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        let ws = Workspace::open(root).unwrap();
        let tree = ws.file_tree();
        let names: Vec<_> = tree.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["chapters", "empty", "main.tex", "Zeta.bib"]);
        assert_eq!(tree[0].children[0].rel, "chapters/a.tex");
    }

    /// The template must compile out of the box (skipped without TeX).
    #[test]
    fn template_compiles_when_tex_is_available() {
        use crate::compiler::*;
        let tc = Toolchain::discover(None);
        let Ok(pipeline) = resolve(&CompileSettings::default(), &tc) else {
            eprintln!("skipping: no TeX toolchain installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "T", "A", Template::Thesis).unwrap();
        let req = CompileRequest {
            root: ws.root.clone(),
            main: ws.settings.main_file.clone(),
            settings: ws.settings.compile.clone(),
            pipeline,
            glossary_tools: Vec::new(),
        };
        let job = CompileJob::start(req, || {});
        let mut log = Vec::new();
        let outcome = loop {
            match job.rx.recv_timeout(std::time::Duration::from_secs(180)).expect("timed out") {
                CompileEvent::Finished(o) => break o,
                CompileEvent::Output(l) => log.push(l),
            }
        };
        assert!(outcome.pdf.is_some(), "{}\n{}", outcome.summary, log.join("\n"));
        assert!(outcome.success, "{}: {:?}\n{}", outcome.summary, outcome.diagnostics, log.join("\n"));
    }

    #[test]
    fn text_file_detection() {
        assert!(is_text_file(Path::new("a/b.TEX")));
        assert!(is_text_file(Path::new("refs.bib")));
        assert!(!is_text_file(Path::new("fig.png")));
        assert!(!is_text_file(Path::new("Makefile")));
    }

    #[test]
    fn empty_template_is_minimal_and_compilable_shape() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("new").join("thesis");
        let ws = Workspace::create(&root, "Quiet Work", "B. Writer", Template::Empty).unwrap();
        let main = std::fs::read_to_string(root.join("main.tex")).unwrap();
        assert!(main.contains("\\documentclass{report}") && main.contains("\\title{Quiet Work}") && main.contains("\\bibliography{references}"));
        assert!(main.contains("\\begin{document}") && main.contains("\\end{document}"));
        assert!(!root.join("chapters").exists() && !root.join("figures").exists());
        assert!(root.join("references.bib").is_file() && ws.papers_dir().is_dir());
        assert!(std::fs::read_to_string(root.join(".gitignore")).unwrap().contains("build/"));
        assert!(Workspace::check_new_location(&root).is_some());
        assert!(Workspace::check_new_location(&dir.path().join("other")).is_none());
    }

    #[test]
    fn folder_names_from_titles() {
        assert_eq!(folder_name_for("Learning Things Offline"), "learning-things-offline");
        assert_eq!(folder_name_for("Étude: des réseaux/neurones"), "etude-des-reseaux-neurones");
        assert_eq!(folder_name_for("   "), "my-project");
        assert_eq!(folder_name_for("a b c d e f g h"), "a-b-c-d-e-f");
    }
}
