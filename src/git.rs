//! Version control through the system `git` executable: status, staging,
//! commits, history, rolling back and remotes. Only push, pull and fetch
//! touch the network, and only when asked.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

mod parse;
mod state;
mod sync;

pub use parse::*;
pub(crate) use state::{Event, GitState};
pub(crate) use sync::merge_driver_exe;

/// Locate a git executable without triggering the macOS "install developer
/// tools" prompt (the /usr/bin/git stub shows it when the tools are missing).
pub fn find_git() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    // A portable git in a `git` folder next to the app, like `tex/`.
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    for base in exe_dir.as_deref().map(crate::config::portable_bases).unwrap_or_default() {
        candidates.push(base.join("git/bin/git"));
        candidates.push(base.join("git/cmd/git.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push(dir.join(if cfg!(windows) { "git.exe" } else { "git" }));
        }
    }
    candidates.extend(
        ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git", r"C:\Program Files\Git\cmd\git.exe"].map(PathBuf::from),
    );
    candidates.into_iter().find(|p| {
        if !p.is_file() {
            return false;
        }
        if cfg!(target_os = "macos") && p == Path::new("/usr/bin/git") {
            // Only a stub unless the command line tools or Xcode are installed.
            return Path::new("/Library/Developer/CommandLineTools/usr/bin/git").exists()
                || Path::new("/Applications/Xcode.app/Contents/Developer/usr/bin/git").exists();
        }
        true
    })
}

/// A git repository (or a folder that could become one).
#[derive(Debug, Clone)]
pub struct Git {
    pub bin: PathBuf,
    /// Folder git runs in: the repository root once it exists.
    pub dir: PathBuf,
}

impl Git {
    pub fn new(bin: PathBuf, dir: PathBuf) -> Self {
        Git { bin, dir }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.bin);
        c.current_dir(&self.dir)
            .args(["-c", "core.quotepath=off", "-c", "color.ui=false"])
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0") // fail instead of waiting for a password prompt nobody sees
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        c
    }

    /// Run git and return stdout, or stderr as the error.
    pub fn run(&self, args: &[&str]) -> Result<String, String> {
        let start = std::time::Instant::now();
        let out = self.command(args).output().map_err(|e| {
            log::error!("could not run {} {}: {e}", self.bin.display(), crate::logging::redact_args(args));
            format!("could not run git: {e}")
        })?;
        let took = start.elapsed();
        if out.status.success() {
            log::debug!("git {} ({} ms, in {})", crate::logging::redact_args(args), took.as_millis(), self.dir.display());
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err = if err.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { err };
            let err = if err.is_empty() { format!("git {} failed", args.first().unwrap_or(&"")) } else { err };
            // Probes such as rev-parse fail on purpose outside a repository.
            log::debug!(
                "git {} failed with {} ({} ms, in {}): {}",
                crate::logging::redact_args(args),
                out.status,
                took.as_millis(),
                self.dir.display(),
                crate::logging::redact_url(&err)
            );
            Err(err)
        }
    }

    /// The repository containing `dir`, if any.
    pub fn open(bin: PathBuf, dir: &Path) -> Option<Git> {
        let probe = Git::new(bin.clone(), dir.to_path_buf());
        let top = probe.run(&["rev-parse", "--show-toplevel"]).ok()?;
        let top = PathBuf::from(top.trim());
        Some(Git::new(bin, crate::fsutil::canonicalize(&top).unwrap_or(top)))
    }

    /// Create a repository in `dir` with a gitignore for LaTeX output.
    pub fn init(bin: PathBuf, dir: &Path) -> Result<Git, String> {
        let g = Git::new(bin.clone(), dir.to_path_buf());
        if g.run(&["init", "-b", "main"]).is_err() {
            g.run(&["init"])?; // git older than 2.28
        }
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, GITIGNORE).map_err(|e| e.to_string())?;
        }
        g.ensure_gitattributes()?;
        Git::open(bin, dir).ok_or_else(|| "repository was not created".to_string())
    }

    /// Status, without files whose only change is their line endings (CRLF
    /// against LF, e.g. after switching between Windows and macOS): their
    /// diff is empty, so listing them only gets in the way.
    pub fn status(&self) -> Result<RepoStatus, String> {
        let mut st = self.run(&["status", "--porcelain=v1", "-b", "-z", "--untracked-files=all"]).map(|s| parse_status(&s))?;
        let eol_candidate = |c: &FileChange| c.index == ' ' && c.worktree == 'M';
        if st.changes.iter().any(eol_candidate)
            && let Ok(out) = self.run(&["diff", "--no-ext-diff", "--no-renames", "--ignore-cr-at-eol", "--numstat", "-z"])
        {
            let real = parse_numstat_paths(&out);
            st.changes.retain(|c| !eol_candidate(c) || real.contains(&c.path));
        }
        Ok(st)
    }

    /// Write Spine's `.gitattributes` (LF line endings everywhere) at the
    /// repository root, unless the repository already has one.
    pub fn ensure_gitattributes(&self) -> Result<(), String> {
        let path = self.dir.join(".gitattributes");
        if path.exists() {
            return Ok(());
        }
        std::fs::write(&path, GITATTRIBUTES).map_err(|e| e.to_string())
    }

    /// Make git track the library's PDFs in `dir` (the papers folder), even
    /// when the .gitignore ignores PDFs, as many LaTeX ones do (`*.pdf`, for
    /// the compiled thesis): if a PDF there would be ignored, lines that
    /// un-ignore the folder go at the end of the repository's .gitignore.
    /// True when the .gitignore was changed.
    pub fn ensure_tracked(&self, dir: &Path) -> Result<bool, String> {
        let Some(parts) = self.parts_of(dir) else { return Ok(false) };
        let probe = format!("{}/spine-probe.pdf", parts.join("/"));
        if !self.is_ignored(&probe) {
            return Ok(false);
        }
        self.unignore(&probe, &papers_unignore(&parts))
    }

    /// The same for one of Spine's own files in `.spine/`, once it exists.
    /// Only that file: what else the .gitignore keeps out of git (the
    /// chatbot's conversations, say) stays out. A project that is ignored as
    /// a whole is left alone.
    pub fn ensure_file_tracked(&self, file: &Path) -> Result<bool, String> {
        let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return Ok(false) };
        let Some(parts) = self.parts_of(dir) else { return Ok(false) };
        let rel = parts.join("/");
        let path = format!("{rel}/{}", name.to_string_lossy());
        let project = parts[..parts.len() - 1].join("/");
        if !file.is_file() || !self.is_ignored(&path) || (!project.is_empty() && self.is_ignored(&project)) {
            return Ok(false);
        }
        self.unignore(&path, &file_unignore(&rel, &path, self.is_ignored(&rel)))
    }

    /// The folders from the repository's root down to `dir`; None outside
    /// the repository and for the root itself.
    fn parts_of(&self, dir: &Path) -> Option<Vec<String>> {
        let dir = crate::fsutil::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let rel = dir.strip_prefix(&self.dir).ok()?;
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        (!parts.is_empty()).then_some(parts)
    }

    /// Would git ignore `rel`? Never true of a file it already tracks.
    fn is_ignored(&self, rel: &str) -> bool {
        // Exit 0: ignored. 1: not ignored (or an error), so nothing to do.
        self.run(&["check-ignore", "-q", "--", rel]).is_ok()
    }

    /// Add `lines` to the end of the repository's .gitignore so that `rel`
    /// isn't ignored any more. Undone when it doesn't help (a .gitignore
    /// further down wins), so the lines don't pile up.
    fn unignore(&self, rel: &str, lines: &str) -> Result<bool, String> {
        let path = self.dir.join(".gitignore");
        let before = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        let sep = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
        std::fs::write(&path, format!("{before}{sep}{lines}")).map_err(|e| e.to_string())?;
        if self.is_ignored(rel) {
            log::warn!("{rel}: still ignored after updating .gitignore, so it was put back");
            std::fs::write(&path, before).map_err(|e| e.to_string())?;
            return Ok(false);
        }
        log::info!("{rel}: .gitignore now keeps it in git");
        Ok(true)
    }

    pub fn log(&self, limit: usize) -> Result<Vec<Commit>, String> {
        let n = format!("-n{limit}");
        match self.run(&["log", &n, LOG_FORMAT]) {
            Ok(s) => Ok(parse_log(&s)),
            Err(e) if e.contains("does not have any commits") => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    pub fn remotes(&self) -> Result<Vec<Remote>, String> {
        self.run(&["remote", "-v"]).map(|s| parse_remotes(&s))
    }

    /// Name and email used for commits, if configured.
    pub fn identity(&self) -> (Option<String>, Option<String>) {
        let get = |k: &str| self.run(&["config", "--get", k]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        (get("user.name"), get("user.email"))
    }

    /// Store the commit identity for this repository only.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<(), String> {
        self.run(&["config", "user.name", name.trim()])?;
        self.run(&["config", "user.email", email.trim()])?;
        Ok(())
    }

    pub fn stage(&self, paths: &[String]) -> Result<(), String> {
        let mut args = vec!["add", "-A", "--"];
        args.extend(paths.iter().map(String::as_str));
        self.run(&args).map(drop)
    }

    pub fn stage_all(&self) -> Result<(), String> {
        self.run(&["add", "-A"]).map(drop)
    }

    pub fn unstage(&self, paths: &[String], unborn: bool) -> Result<(), String> {
        let mut args = if unborn { vec!["rm", "--cached", "-r", "-q", "--"] } else { vec!["reset", "-q", "HEAD", "--"] };
        args.extend(paths.iter().map(String::as_str));
        self.run(&args).map(drop)
    }

    /// Throw away unstaged changes to a file, as VS Code does: the file goes
    /// back to its staged version (or the last commit). Staged work is kept.
    /// Untracked files are deleted.
    pub fn discard(&self, change: &FileChange) -> Result<(), String> {
        if change.is_untracked() {
            let p = self.dir.join(&change.path);
            if !crate::fsutil::normalize(&p).starts_with(&self.dir) {
                return Err("path is outside the repository".into());
            }
            return std::fs::remove_file(&p).map_err(|e| e.to_string());
        }
        self.run(&["checkout", "-q", "--", &change.path]).map(drop)
    }

    /// Commit what is staged; with `all`, stage everything first.
    pub fn commit(&self, message: &str, all: bool) -> Result<String, String> {
        if message.trim().is_empty() {
            return Err("Write a commit message first".into());
        }
        if all {
            self.stage_all()?;
        }
        self.run(&["commit", "-q", "-m", message])?;
        self.run(&["rev-parse", "--short", "HEAD"]).map(|s| s.trim().to_string())
    }

    /// Undo a commit by adding a new commit with the opposite changes.
    pub fn revert(&self, hash: &str) -> Result<(), String> {
        check_hash(hash)?;
        match self.run(&["revert", "--no-edit", hash]) {
            Ok(_) => Ok(()),
            Err(e) => {
                let _ = self.run(&["revert", "--abort"]);
                Err(format!("Could not revert cleanly, nothing was changed.\n{e}"))
            }
        }
    }

    /// Move the branch back to `hash`, restoring every file to that commit.
    /// The current state is kept on a backup branch, and uncommitted
    /// changes are stashed, so nothing is lost. Returns the backup name.
    pub fn rollback(&self, hash: &str) -> Result<RollbackResult, String> {
        check_hash(hash)?;
        let status = self.status()?;
        let mut backup = backup_branch_name(now_secs());
        let mut n = 2;
        while self.run(&["rev-parse", "--verify", "-q", &format!("refs/heads/{backup}")]).is_ok() {
            backup = format!("{}-{n}", backup_branch_name(now_secs()));
            n += 1;
        }
        self.run(&["branch", &backup])?;
        let stashed = if status.changes.is_empty() {
            false
        } else {
            self.run(&["stash", "push", "-u", "-q", "-m", "Uncommitted changes before rollback"])?;
            true
        };
        self.run(&["reset", "-q", "--hard", hash])?;
        Ok(RollbackResult { backup, stashed })
    }

    pub fn add_remote(&self, name: &str, url: &str) -> Result<(), String> {
        if !is_valid_remote_name(name) {
            return Err(format!("“{name}” is not a valid remote name"));
        }
        if !is_plausible_remote_url(url) {
            return Err("That does not look like a repository URL (https://…, git@host:path or a folder)".into());
        }
        self.run(&["remote", "add", name, url.trim()]).map(drop)
    }

    pub fn remove_remote(&self, name: &str) -> Result<(), String> {
        self.run(&["remote", "remove", name]).map(drop)
    }

    /// Push the current branch, setting its upstream on first push.
    pub fn push(&self, remote: &str, status: &RepoStatus) -> Result<String, String> {
        let branch = status.branch.as_deref().ok_or("Not on a branch")?;
        if status.upstream.is_some() {
            self.run(&["push", "-q"])
        } else {
            self.run(&["push", "-q", "-u", remote, branch])
        }
        .map(|_| format!("Pushed {branch}"))
    }

    /// A merge stopped on conflicts, waiting for a commit.
    fn merge_in_progress(&self) -> bool {
        self.run(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok()
    }

    pub fn fetch(&self) -> Result<String, String> {
        self.run(&["fetch", "-q", "--all", "--prune"]).map(|_| "Fetched".to_string())
    }

    /// Diff of one file, staged or unstaged; untracked files show as added.
    pub fn file_diff(&self, change: &FileChange, staged: bool) -> Result<String, String> {
        if change.is_untracked() {
            let text = std::fs::read(self.dir.join(&change.path)).map_err(|e| e.to_string())?;
            if text.contains(&0) {
                return Ok("Binary file".into());
            }
            let text = String::from_utf8_lossy(&text);
            let mut out = format!("New file {}\n@@ -0,0 +1,{} @@\n", change.path, text.lines().count());
            for l in text.lines() {
                out.push('+');
                out.push_str(l);
                out.push('\n');
            }
            return Ok(out);
        }
        let mut args = vec!["diff", "--no-ext-diff"];
        if staged {
            args.push("--cached");
        }
        args.push("--");
        args.push(&change.path);
        self.run(&args)
    }

    /// Message, stats and patch of a commit.
    pub fn show(&self, hash: &str) -> Result<String, String> {
        check_hash(hash)?;
        self.run(&["show", "--no-ext-diff", "--stat", "--patch", "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n    %B", hash])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackResult {
    pub backup: String,
    pub stashed: bool,
}

fn check_hash(h: &str) -> Result<(), String> {
    if !h.is_empty() && h.len() <= 64 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(format!("not a commit id: {h}"))
    }
}

// ---------------------------------------------------------------------------
// Background execution: git never runs on the UI thread.

#[cfg(test)]
mod repo_tests;
#[cfg(test)]
mod tests;
