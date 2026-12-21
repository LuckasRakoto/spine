//! Version control through the system `git` executable: status, staging,
//! commits, history, rolling back and remotes. Only push, pull and fetch
//! touch the network, and only when asked.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// One changed path as reported by `git status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Path relative to the repository root.
    pub path: String,
    /// Original path for renames.
    pub from: Option<String>,
    /// Status letter in the index (staged side), ' ' if unchanged.
    pub index: char,
    /// Status letter in the working tree, ' ' if unchanged.
    pub worktree: char,
}

impl FileChange {
    pub fn is_untracked(&self) -> bool {
        self.index == '?'
    }
    pub fn is_conflicted(&self) -> bool {
        matches!((self.index, self.worktree), ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D'))
    }
    pub fn is_staged(&self) -> bool {
        !self.is_untracked() && !self.is_conflicted() && self.index != ' '
    }
    pub fn is_unstaged(&self) -> bool {
        self.is_untracked() || self.is_conflicted() || self.worktree != ' '
    }
    /// Letter shown next to the file: the one for the given side.
    pub fn letter(&self, staged: bool) -> char {
        if self.is_untracked() {
            'U'
        } else if self.is_conflicted() {
            '!'
        } else if staged {
            self.index
        } else {
            self.worktree
        }
    }
}

pub fn letter_meaning(c: char) -> &'static str {
    match c {
        'M' => "Modified",
        'A' => "Added",
        'D' => "Deleted",
        'R' => "Renamed",
        'C' => "Copied",
        'T' => "Type changed",
        'U' => "Untracked",
        '!' => "Conflict",
        _ => "Changed",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoStatus {
    /// Current branch, None when HEAD is detached.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// True before the first commit.
    pub unborn: bool,
    pub changes: Vec<FileChange>,
}

impl RepoStatus {
    pub fn staged(&self) -> impl Iterator<Item = &FileChange> {
        self.changes.iter().filter(|c| c.is_staged())
    }
    pub fn unstaged(&self) -> impl Iterator<Item = &FileChange> {
        self.changes.iter().filter(|c| c.is_unstaged())
    }
    pub fn has_staged(&self) -> bool {
        self.staged().next().is_some()
    }
}

/// Parse `git status --porcelain=v1 -b -z`.
pub fn parse_status(out: &str) -> RepoStatus {
    let mut st = RepoStatus::default();
    let mut parts = out.split('\0').filter(|s| !s.is_empty()).peekable();
    if let Some(head) = parts.peek().and_then(|p| p.strip_prefix("## ")) {
        parse_branch_line(head, &mut st);
        parts.next();
    }
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let mut chars = entry.chars();
        let index = chars.next().unwrap_or(' ');
        let worktree = chars.next().unwrap_or(' ');
        let path = entry[3..].to_string();
        let from = if matches!(index, 'R' | 'C') || matches!(worktree, 'R' | 'C') { parts.next().map(str::to_string) } else { None };
        st.changes.push(FileChange { path, from, index, worktree });
    }
    st
}

fn parse_branch_line(head: &str, st: &mut RepoStatus) {
    if let Some(rest) = head.strip_prefix("No commits yet on ").or_else(|| head.strip_prefix("Initial commit on ")) {
        st.unborn = true;
        st.branch = Some(rest.trim().to_string());
        return;
    }
    if head.starts_with("HEAD (no branch)") {
        return;
    }
    let (names, tracking) = match head.find(" [") {
        Some(i) => (&head[..i], Some(head[i + 2..].trim_end_matches(']'))),
        None => (head, None),
    };
    match names.split_once("...") {
        Some((b, u)) => {
            st.branch = Some(b.to_string());
            st.upstream = Some(u.to_string());
        }
        None => st.branch = Some(names.to_string()),
    }
    for part in tracking.into_iter().flat_map(|t| t.split(", ")) {
        if let Some(n) = part.strip_prefix("ahead ") {
            st.ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            st.behind = n.parse().unwrap_or(0);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub author: String,
    pub time: u64,
    pub subject: String,
    /// Branch and tag names pointing at this commit.
    pub refs: Vec<String>,
}

const LOG_FORMAT: &str = "--pretty=format:%H%x1f%h%x1f%an%x1f%at%x1f%D%x1f%s%x1e";

/// Parse `git log` output produced with [`LOG_FORMAT`].
pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            let f: Vec<&str> = rec.splitn(6, '\x1f').collect();
            if f.len() < 6 {
                return None;
            }
            let refs = f[4]
                .split(", ")
                .filter(|r| !r.is_empty())
                .map(|r| r.trim_start_matches("HEAD -> ").trim_start_matches("tag: ").to_string())
                .filter(|r| r != "HEAD")
                .collect();
            Some(Commit {
                hash: f[0].to_string(),
                short: f[1].to_string(),
                author: f[2].to_string(),
                time: f[3].parse().unwrap_or(0),
                refs,
                subject: f[5].trim_end().to_string(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

/// Parse `git remote -v` (fetch lines only).
pub fn parse_remotes(out: &str) -> Vec<Remote> {
    let mut v: Vec<Remote> = Vec::new();
    for line in out.lines() {
        let mut it = line.split_whitespace();
        if let (Some(name), Some(url)) = (it.next(), it.next())
            && !v.iter().any(|r| r.name == name)
        {
            v.push(Remote { name: name.to_string(), url: url.to_string() });
        }
    }
    v
}

/// Git remote names follow branch-name rules; keep to a safe subset.
pub fn is_valid_remote_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.starts_with('.')
        && !name.ends_with(".lock")
        && !name.contains("..")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}

/// Accept the URL forms git understands; reject anything that would be
/// parsed as an option.
pub fn is_plausible_remote_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return false;
    }
    ["https://", "http://", "ssh://", "git://", "file://"].iter().any(|p| url.starts_with(p))
        || (url.contains('@') && url.contains(':')) // scp-like: git@host:user/repo.git
        || url.starts_with('/')
        || url.starts_with("./")
        || url.starts_with("../")
        || url.starts_with('~')
        || (url.len() > 2 && url.as_bytes()[1] == b':') // C:\path on Windows
}

/// The folder a clone of `url` gets by default: the repository's name.
pub fn repo_folder_name(url: &str) -> String {
    let url = url.trim().trim_end_matches(['/', '\\']);
    let last = url.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let name = last.strip_suffix(".git").unwrap_or(last);
    if name.is_empty() || name.starts_with('.') || name.contains(['@', '?', '#']) { "project".into() } else { name.to_string() }
}

/// Name of Spine's merge driver in git's config and attributes.
const MERGE_DRIVER: &str = "spine-json";

/// This program, to register as git's merge driver. Not in tests: there it
/// is the test runner, which can't merge.
pub fn merge_driver_exe() -> Option<PathBuf> {
    if cfg!(test) { None } else { std::env::current_exe().ok() }
}

/// git's message for a failed pull, with what to do about the common ones.
fn explain_pull_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("untracked working tree files would be overwritten") {
        let files: Vec<&str> = err.lines().filter(|l| l.starts_with('\t')).map(str::trim).collect();
        format!(
            "The remote has files that also exist here without being committed: {}. Commit them, or move them away, then pull again.",
            if files.is_empty() { "see Changes".to_string() } else { files.join(", ") }
        )
    } else if lower.contains("you have unmerged files") || lower.contains("not concluded your merge") {
        "A merge is waiting: fix the files marked with a conflict (!), then commit, then pull again.".into()
    } else {
        explain_clone_error(err)
    }
}

/// git's message for a failed clone, with what to do about the common ones.
fn explain_clone_error(err: &str) -> String {
    let last = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The clone failed.").trim();
    let last = last.strip_prefix("fatal: ").unwrap_or(last);
    let lower = err.to_lowercase();
    if lower.contains("could not read username") || lower.contains("authentication failed") || lower.contains("terminal prompts disabled") {
        "Git couldn't sign in to this repository. Use its SSH address (git@…), or clone it once in a terminal so git saves your sign-in, then try again.".into()
    } else if lower.contains("host key verification failed") {
        "This server isn't trusted yet. Connect to it once in a terminal (for example ssh -T git@github.com) and answer yes, then try again.".into()
    } else if lower.contains("permission denied (publickey)") {
        "The server didn't accept your SSH key. Check that it's added to your account there.".into()
    } else if lower.contains("not found") || lower.contains("does not exist") || lower.contains("does not appear to be a git repository") {
        format!("No repository at that address, or no access to it. ({last})")
    } else if lower.contains("could not resolve host") {
        "Couldn't reach the server. Check the address and your internet connection.".into()
    } else {
        last.to_string()
    }
}

/// "3 minutes ago" style text.
pub fn relative_time(now: u64, then: u64) -> String {
    let d = now.saturating_sub(then);
    let plural = |n: u64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    match d {
        0..=59 => "just now".into(),
        60..=3599 => plural(d / 60, "minute"),
        3600..=86_399 => plural(d / 3600, "hour"),
        86_400..=604_799 => plural(d / 86_400, "day"),
        _ => crate::library::format_date(then),
    }
}

/// Name for the safety branch created before a rollback.
pub fn backup_branch_name(now: u64) -> String {
    let date = crate::library::format_date(now);
    let secs = now % 86_400;
    format!("backup/before-rollback-{date}-{:02}{:02}{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
}

/// The .gitignore lines that un-ignore the papers folder at `parts`
/// (relative to the repository) and the PDFs in it, folders above it
/// included, since git never looks inside an ignored folder.
fn papers_unignore(parts: &[String]) -> String {
    let mut out = String::from("\n# Spine: keep the library's PDFs in git\n");
    for i in 1..=parts.len() {
        out.push_str(&format!("!/{}/\n", parts[..i].join("/")));
    }
    out.push_str(&format!("!/{}/**/*.pdf\n", parts.join("/")));
    out
}

/// Lines of gitignore the app adds when it initialises a repository.
pub const GITIGNORE: &str = "# LaTeX build output\nbuild/\n*.aux\n*.log\n*.out\n*.toc\n*.lof\n*.lot\n*.bbl\n*.blg\n*.bcf\n*.run.xml\n*.fls\n*.fdb_latexmk\n*.synctex.gz\n*.bak\n.DS_Store\n";

/// Written into new repositories (and existing ones without a
/// `.gitattributes`): git stores and checks out LF everywhere, so a thesis
/// edited on both Windows and macOS doesn't show unchanged files as modified.
pub const GITATTRIBUTES: &str = "# Same line endings (LF) on Windows, macOS and Linux, so switching\n# computers does not mark unchanged files as modified.\n* text=auto eol=lf\n*.pdf binary\n*.png binary\n*.jpg binary\n*.jpeg binary\n";

/// Paths in `git diff --numstat -z` output.
fn parse_numstat_paths(out: &str) -> std::collections::HashSet<String> {
    out.split('\0').filter_map(|e| e.splitn(3, '\t').nth(2)).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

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

    /// Clone `url` into `dest`, which must not exist yet or be empty.
    /// Setting `cancel` stops it; a folder the clone created is then
    /// removed, as it is when the clone fails.
    pub fn clone_repo(bin: &Path, url: &str, dest: &Path, cancel: &std::sync::atomic::AtomicBool) -> Result<(), String> {
        let existed = dest.exists();
        log::info!("git clone {} into {}", crate::logging::redact_url(url.trim()), dest.display());
        let parent = dest.parent().ok_or("No folder to clone into")?;
        let mut cmd = Git::new(bin.to_path_buf(), parent.to_path_buf()).command(&["clone", "--", url.trim()]);
        cmd.arg(dest).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("could not run git: {e}"))?;
        // Read errors as they come, so a chatty git never blocks on a full pipe.
        let mut stderr = child.stderr.take();
        let reader = std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(e) = stderr.as_mut() {
                let _ = std::io::Read::read_to_string(e, &mut s);
            }
            s
        });
        let status = loop {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => return Err(e.to_string()),
            }
        };
        let err = reader.join().unwrap_or_default();
        let ok = status.is_some_and(|s| s.success());
        if !ok && !existed {
            let _ = std::fs::remove_dir_all(dest);
        }
        match status {
            None => {
                log::info!("git clone cancelled");
                Err("Cancelled.".into())
            }
            Some(_) if ok => {
                log::info!("git clone finished");
                Ok(())
            }
            Some(s) => {
                log::warn!("git clone failed with {s}: {}", crate::logging::redact_url(err.trim()));
                Err(explain_clone_error(err.trim()))
            }
        }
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
        let dir = crate::fsutil::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let Ok(rel) = dir.strip_prefix(&self.dir) else { return Ok(false) };
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if parts.is_empty() {
            return Ok(false);
        }
        let rel = parts.join("/");
        // Exit 0: ignored. 1: not ignored (or an error), so nothing to do.
        let ignored = |g: &Git| g.run(&["check-ignore", "-q", "--", &format!("{rel}/spine-probe.pdf")]).is_ok();
        if !ignored(self) {
            return Ok(false);
        }
        let path = self.dir.join(".gitignore");
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&papers_unignore(&parts));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        if ignored(self) {
            log::warn!("{rel}: PDFs are still ignored after updating .gitignore");
        } else {
            log::info!("{rel}: .gitignore now keeps the library's PDFs in git");
        }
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

    /// Get the remote's new commits without losing anything here: changes
    /// not committed yet are set aside and put back (`--autostash`), commits
    /// on both sides are merged, and Spine's own files in `.spine/` are
    /// merged by Spine (see `install_merge_driver`). Where both sides changed
    /// the same lines, both versions are left in the file, marked, and the
    /// error says which files: fix them, then commit.
    pub fn pull(&self, driver: Option<&Path>) -> Result<String, String> {
        if let Some(exe) = driver {
            self.install_merge_driver(exe)?;
        }
        self.run(&["fetch", "-q"])?;
        let st = self.status()?;
        if st.upstream.is_none() {
            return Err("This branch isn't linked to a remote branch yet: push it once first.".into());
        }
        if st.behind == 0 {
            return Ok("Already up to date".into());
        }
        let merge = st.ahead > 0;
        let args: &[&str] = if merge { &["pull", "-q", "--no-rebase", "--no-edit", "--autostash"] } else { &["pull", "-q", "--ff-only", "--autostash"] };
        let pulled = self.run(args);
        let after = self.status()?;
        let conflicted: Vec<String> = after.changes.iter().filter(|c| c.is_conflicted()).map(|c| c.path.clone()).collect();
        if conflicted.is_empty() {
            let kept = if st.changes.is_empty() { "" } else { " Your changes that weren't committed are kept." };
            return match pulled {
                Ok(_) if merge => Ok(format!("Pulled {} new commit(s) and combined them with yours.{kept}", st.behind)),
                Ok(_) => Ok(format!("Pulled {} new commit(s).{kept}", st.behind)),
                Err(e) => Err(explain_pull_error(&e)),
            };
        }
        if !self.merge_in_progress() {
            // Putting the uncommitted changes back met the remote's: the files
            // hold both versions now. Make them ordinary changes, and drop the
            // copy git kept aside, which the markers hold too (unless a file
            // couldn't take markers, e.g. a binary one).
            let _ = self.run(&["reset", "-q"]);
            let all_marked = conflicted.iter().all(|p| std::fs::read_to_string(self.dir.join(p)).is_ok_and(|t| t.contains("<<<<<<<")));
            if all_marked {
                let _ = self.run(&["stash", "drop", "-q"]);
            }
        }
        let list = conflicted.join(", ");
        Err(format!(
            "Pulled, but here and on the remote the same lines changed in {list}. Both versions are in the file now, between <<<<<<< and >>>>>>> lines: keep what you want, delete the marker lines, then commit."
        ))
    }

    /// A merge stopped on conflicts, waiting for a commit.
    fn merge_in_progress(&self) -> bool {
        self.run(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok()
    }

    /// Let Spine merge its own files in `.spine/` (git calls
    /// `<exe> merge-json BASE OURS THEIRS`), so they never stop a pull or a
    /// merge. Only in this clone: `.git/info/attributes` and `.git/config`.
    pub fn install_merge_driver(&self, exe: &Path) -> Result<(), String> {
        let attrs = self.run(&["rev-parse", "--git-path", "info/attributes"])?;
        let attrs = self.dir.join(attrs.trim());
        let line = format!("**/.spine/*.json merge={MERGE_DRIVER}");
        let current = std::fs::read_to_string(&attrs).unwrap_or_default();
        if !current.lines().any(|l| l.trim() == line) {
            if let Some(dir) = attrs.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let sep = if current.is_empty() || current.ends_with('\n') { "" } else { "\n" };
            std::fs::write(&attrs, format!("{current}{sep}# Spine merges its library and settings itself.\n{line}\n")).map_err(|e| e.to_string())?;
        }
        // git runs the driver through sh: forward slashes work everywhere.
        let exe = exe.to_string_lossy();
        let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe).replace('\\', "/");
        let command = format!("\"{exe}\" {} %O %A %B", crate::json_merge::DRIVER_ARG);
        let key = format!("merge.{MERGE_DRIVER}.driver");
        if self.run(&["config", "--get", &key]).map(|v| v.trim().to_string()).ok().as_deref() != Some(command.as_str()) {
            self.run(&["config", &key, &command])?;
            self.run(&["config", &format!("merge.{MERGE_DRIVER}.name"), "Spine's library and settings"])?;
        }
        Ok(())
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

/// Results sent back from worker threads.
#[derive(Debug)]
pub enum Event {
    Refreshed { status: Result<RepoStatus, String>, log: Vec<Commit>, remotes: Vec<Remote>, identity: (Option<String>, Option<String>) },
    Diff { key: String, text: Result<String, String> },
    /// A user-triggered operation finished: (description, result message).
    Done { what: String, result: Result<String, String> },
    Initialized(Result<Git, String>),
}

/// The repository state the UI works with, refreshed in the background.
pub struct GitState {
    pub bin: Option<PathBuf>,
    pub workspace: PathBuf,
    pub repo: Option<Git>,
    /// None until the first refresh finished.
    pub status: Option<RepoStatus>,
    pub log: Vec<Commit>,
    pub remotes: Vec<Remote>,
    pub identity: (Option<String>, Option<String>),
    pub last_error: Option<String>,
    /// Operations in flight (push, commit, …), for the spinner.
    pub busy: Vec<String>,
    refreshing: bool,
    last_refresh: Option<Instant>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
}

impl GitState {
    pub fn new(workspace: &Path) -> Self {
        let bin = find_git();
        let repo = bin.clone().and_then(|b| Git::open(b, workspace));
        match (&bin, &repo) {
            (None, _) => log::info!("source control: git not found"),
            (Some(b), None) => log::info!("source control: {} (the project is not a repository)", b.display()),
            (Some(b), Some(r)) => log::info!("source control: {} in {}", b.display(), r.dir.display()),
        }
        // So that git in a terminal merges .spine files too, not only Pull.
        if let Some(g) = repo.clone() {
            std::thread::spawn(move || {
                if let Err(e) = g.ensure_gitattributes() {
                    log::warn!("could not write .gitattributes: {e}");
                }
                if let Some(exe) = merge_driver_exe()
                    && let Err(e) = g.install_merge_driver(&exe)
                {
                    log::warn!("could not install the .spine merge driver: {e}");
                }
            });
        }
        let (tx, rx) = channel();
        GitState {
            bin,
            workspace: workspace.to_path_buf(),
            repo,
            status: None,
            log: Vec::new(),
            remotes: Vec::new(),
            identity: (None, None),
            last_error: None,
            busy: Vec::new(),
            refreshing: false,
            last_refresh: None,
            tx,
            rx,
        }
    }

    pub fn available(&self) -> bool {
        self.bin.is_some()
    }

    pub fn change_count(&self) -> usize {
        self.status.as_ref().map(|s| s.changes.len()).unwrap_or(0)
    }

    /// Refresh when stale: every `every` (or now, when `force`).
    pub fn refresh_if_due(&mut self, ctx: &egui::Context, every: Duration) {
        let due = self.last_refresh.is_none_or(|t| t.elapsed() >= every);
        if due {
            self.refresh(ctx);
        }
    }

    pub fn refresh(&mut self, ctx: &egui::Context) {
        let Some(repo) = self.repo.clone() else { return };
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.last_refresh = Some(Instant::now());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let status = repo.status();
            let log = repo.log(300).unwrap_or_default();
            let remotes = repo.remotes().unwrap_or_default();
            let identity = repo.identity();
            let _ = tx.send(Event::Refreshed { status, log, remotes, identity });
            ctx.request_repaint();
        });
    }

    /// Run `f` on a worker; the result arrives as `Event::Done`.
    pub fn run_op(&mut self, ctx: &egui::Context, what: impl Into<String>, f: impl FnOnce(&Git) -> Result<String, String> + Send + 'static) {
        let Some(repo) = self.repo.clone() else { return };
        let what = what.into();
        self.busy.push(what.clone());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        log::info!("git: {what} started");
        std::thread::spawn(move || {
            let start = Instant::now();
            let result = f(&repo);
            match &result {
                Ok(_) => log::info!("git: {what} finished in {} ms", start.elapsed().as_millis()),
                Err(e) => log::warn!("git: {what} failed after {} ms: {}", start.elapsed().as_millis(), crate::logging::redact_url(e)),
            }
            let _ = tx.send(Event::Done { what, result });
            ctx.request_repaint();
        });
    }

    pub fn load_diff(&mut self, ctx: &egui::Context, key: String, f: impl FnOnce(&Git) -> Result<String, String> + Send + 'static) {
        let Some(repo) = self.repo.clone() else { return };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let text = f(&repo);
            let _ = tx.send(Event::Diff { key, text });
            ctx.request_repaint();
        });
    }

    /// Make the library's PDFs in `papers` tracked, in the background.
    pub fn keep_tracked(&self, papers: PathBuf) {
        let Some(g) = self.repo.clone() else { return };
        std::thread::spawn(move || {
            if let Err(e) = g.ensure_tracked(&papers) {
                log::warn!("could not keep the library's PDFs in git: {e}");
            }
        });
    }

    pub fn init(&mut self, ctx: &egui::Context) {
        let Some(bin) = self.bin.clone() else { return };
        let dir = self.workspace.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.busy.push("Initialize".into());
        log::info!("git: initializing a repository in {}", dir.display());
        std::thread::spawn(move || {
            let r = Git::init(bin, &dir);
            if let Err(e) = &r {
                log::warn!("git: could not initialize the repository: {e}");
            }
            let _ = tx.send(Event::Initialized(r));
            ctx.request_repaint();
        });
    }

    /// Apply finished background work; returns the events for the UI to report.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::Refreshed { status, log, remotes, identity } => {
                    self.refreshing = false;
                    match status {
                        Ok(s) => {
                            self.status = Some(s);
                            self.last_error = None;
                        }
                        Err(e) => {
                            if self.last_error.as_ref() != Some(&e) {
                                log::warn!("git status failed: {}", crate::logging::redact_url(&e));
                            }
                            self.last_error = Some(e);
                        }
                    }
                    self.log = log;
                    self.remotes = remotes;
                    self.identity = identity;
                }
                Event::Done { what, result } => {
                    if let Some(i) = self.busy.iter().position(|b| *b == what) {
                        self.busy.remove(i);
                    }
                    self.last_refresh = None; // refresh right away
                    out.push(Event::Done { what, result });
                }
                Event::Initialized(r) => {
                    self.busy.retain(|b| b != "Initialize");
                    if let Ok(g) = &r {
                        self.repo = Some(g.clone());
                        self.last_refresh = None;
                    }
                    out.push(Event::Initialized(r));
                }
                ev @ Event::Diff { .. } => out.push(ev),
            }
        }
        if self.last_refresh.is_none() && self.repo.is_some() {
            self.refresh(ctx);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn parses_status_with_branch_tracking_and_renames() {
        let out = "## main...origin/main [ahead 2, behind 1]\0 M chapters/intro.tex\0A  new.tex\0R  b.tex\0a.tex\0?? notes/idea.txt\0UU main.tex\0";
        let st = parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert!(!st.unborn);
        assert_eq!(st.changes.len(), 5);
        let r = &st.changes[2];
        assert_eq!((r.path.as_str(), r.from.as_deref()), ("b.tex", Some("a.tex")));
        assert!(st.changes[0].is_unstaged() && !st.changes[0].is_staged());
        assert!(st.changes[1].is_staged() && !st.changes[1].is_unstaged());
        assert!(st.changes[3].is_untracked() && st.changes[3].letter(false) == 'U');
        assert!(st.changes[4].is_conflicted() && !st.changes[4].is_staged());
        assert_eq!(st.staged().count(), 2);
        assert_eq!(st.unstaged().count(), 3);
    }

    #[test]
    fn parses_unusual_branch_headers() {
        let st = parse_status("## No commits yet on main\0?? a.tex\0");
        assert!(st.unborn);
        assert_eq!(st.branch.as_deref(), Some("main"));
        let st = parse_status("## HEAD (no branch)\0");
        assert_eq!(st.branch, None);
        let st = parse_status("## feature/x\0");
        assert_eq!(st.branch.as_deref(), Some("feature/x"));
        assert_eq!(st.upstream, None);
        let st = parse_status("## main...origin/main [gone]\0");
        assert_eq!((st.ahead, st.behind), (0, 0));
    }

    #[test]
    fn parses_log_records_and_refs() {
        let out = "abc123\x1fabc\x1fAda\x1f1700000000\x1fHEAD -> main, tag: v1, origin/main\x1fFirst: with a \x1f in it\x1e\ndef456\x1fdef\x1fBob\x1f1690000000\x1f\x1fSecond\x1e";
        let log = parse_log(out);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].refs, vec!["main", "v1", "origin/main"]);
        assert_eq!(log[0].subject, "First: with a \x1f in it");
        assert_eq!(log[1].time, 1690000000);
        assert!(log[1].refs.is_empty());
    }

    #[test]
    fn parses_remotes_once_per_name() {
        let out = "origin\thttps://example.org/a.git (fetch)\norigin\thttps://example.org/a.git (push)\nusb\t/Volumes/USB/thesis.git (fetch)\n";
        let r = parse_remotes(out);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1], Remote { name: "usb".into(), url: "/Volumes/USB/thesis.git".into() });
    }

    #[test]
    fn validates_remote_names_and_urls() {
        assert!(is_valid_remote_name("origin"));
        assert!(is_valid_remote_name("usb-backup"));
        assert!(!is_valid_remote_name("-x"));
        assert!(!is_valid_remote_name("a b"));
        assert!(!is_valid_remote_name("a..b"));
        for ok in ["https://github.com/me/thesis.git", "git@github.com:me/thesis.git", "ssh://host/repo", "/Volumes/USB/t.git", "../backup.git", "C:\\repos\\t.git"] {
            assert!(is_plausible_remote_url(ok), "{ok}");
        }
        for bad in ["", "--upload-pack=x", "not a url", "thesis"] {
            assert!(!is_plausible_remote_url(bad), "{bad}");
        }
    }

    #[test]
    fn relative_times_and_backup_names() {
        assert_eq!(relative_time(1000, 990), "just now");
        assert_eq!(relative_time(1000, 1000 - 60), "1 minute ago");
        assert_eq!(relative_time(10_000, 10_000 - 7200), "2 hours ago");
        assert_eq!(relative_time(1_000_000, 1_000_000 - 3 * 86_400), "3 days ago");
        assert_eq!(relative_time(1_700_000_000, 1_600_000_000), "2020-09-13");
        assert_eq!(backup_branch_name(1_700_000_000), "backup/before-rollback-2023-11-14-221320");
        assert!(check_hash("abc123").is_ok());
        assert!(check_hash("--hard").is_err());
    }

    #[test]
    fn change_letters() {
        let c = FileChange { path: "a".into(), from: None, index: 'M', worktree: 'M' };
        assert!(c.is_staged() && c.is_unstaged());
        assert_eq!((c.letter(true), c.letter(false)), ('M', 'M'));
        assert_eq!(letter_meaning('D'), "Deleted");
    }

    // --- against a real repository (skipped when git is missing) ---

    fn repo() -> Option<(tempfile::TempDir, Git)> {
        let bin = find_git()?;
        let dir = tempfile::tempdir().unwrap();
        let root = crate::fsutil::canonicalize(dir.path()).unwrap();
        let g = Git::init(bin, &root).unwrap();
        g.set_identity("Test Writer", "test@example.invalid").unwrap();
        g.run(&["config", "commit.gpgsign", "false"]).unwrap();
        // Windows runners convert to CRLF on checkout; the tests compare bytes.
        g.run(&["config", "core.autocrlf", "false"]).unwrap();
        Some((dir, g))
    }

    fn write(g: &Git, rel: &str, text: &str) {
        let p = g.dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn init_status_stage_commit_and_log() {
        let Some((_d, g)) = repo() else { return };
        assert!(g.dir.join(".gitignore").exists());
        write(&g, "main.tex", "hello\n");
        write(&g, "build/main.aux", "ignored\n");
        let st = g.status().unwrap();
        assert!(st.unborn);
        let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec![".gitattributes", ".gitignore", "main.tex"], "build/ is ignored");
        assert_eq!(std::fs::read_to_string(g.dir.join(".gitattributes")).unwrap(), GITATTRIBUTES);

        g.stage(&["main.tex".into()]).unwrap();
        let st = g.status().unwrap();
        assert_eq!(st.staged().count(), 1);
        g.unstage(&["main.tex".into()], true).unwrap();
        assert_eq!(g.status().unwrap().staged().count(), 0);

        assert!(g.commit("   ", true).is_err());
        let short = g.commit("Start the thesis", true).unwrap();
        assert!(!short.is_empty());
        let st = g.status().unwrap();
        assert!(!st.unborn && st.changes.is_empty());
        assert_eq!(st.branch.as_deref(), Some("main"));
        let log = g.log(10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "Start the thesis");
        assert_eq!(log[0].author, "Test Writer");
        assert!(g.show(&log[0].hash).unwrap().contains("+hello"));
    }

    #[test]
    fn diff_and_discard() {
        let Some((_d, g)) = repo() else { return };
        write(&g, "a.tex", "one\n");
        g.commit("one", true).unwrap();
        write(&g, "a.tex", "two\n");
        write(&g, "new.tex", "fresh\n");
        let st = g.status().unwrap();
        let a = st.changes.iter().find(|c| c.path == "a.tex").unwrap().clone();
        let n = st.changes.iter().find(|c| c.path == "new.tex").unwrap().clone();
        let d = g.file_diff(&a, false).unwrap();
        assert!(d.contains("-one") && d.contains("+two"));
        assert!(g.file_diff(&n, false).unwrap().contains("+fresh"));
        g.discard(&a).unwrap();
        g.discard(&n).unwrap();
        assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "one\n");
        assert!(!g.dir.join("new.tex").exists());
        assert!(g.status().unwrap().changes.is_empty());

        // staged work survives discarding the unstaged edits on top of it
        write(&g, "a.tex", "staged\n");
        g.stage(&["a.tex".into()]).unwrap();
        write(&g, "a.tex", "scribble\n");
        let c = g.status().unwrap().changes[0].clone();
        assert_eq!((c.index, c.worktree), ('M', 'M'));
        g.discard(&c).unwrap();
        assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "staged\n");
        assert_eq!(g.status().unwrap().staged().count(), 1);
    }

    #[test]
    fn revert_and_rollback_keep_history_safe() {
        let Some((_d, g)) = repo() else { return };
        write(&g, "a.tex", "v1\n");
        g.commit("v1", true).unwrap();
        write(&g, "a.tex", "v2\n");
        g.commit("v2", true).unwrap();
        write(&g, "a.tex", "v3\n");
        g.commit("v3", true).unwrap();
        let log = g.log(10).unwrap();
        let (v3, v1) = (log[0].hash.clone(), log[2].hash.clone());

        // revert adds a commit undoing v3
        g.revert(&v3).unwrap();
        assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "v2\n");
        assert_eq!(g.log(10).unwrap().len(), 4);

        // rollback with uncommitted work: stashed, backup branch made
        write(&g, "a.tex", "unsaved idea\n");
        let r = g.rollback(&v1).unwrap();
        assert!(r.stashed);
        assert!(r.backup.starts_with("backup/before-rollback-"));
        assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "v1\n");
        assert_eq!(g.log(10).unwrap().len(), 1);
        // the backup branch still has all four commits
        let backup_log = g.run(&["log", "--oneline", &r.backup]).unwrap();
        assert_eq!(backup_log.lines().count(), 4);
        // and the uncommitted edit is in the stash
        assert!(g.run(&["stash", "list"]).unwrap().contains("before rollback"));
        assert!(g.rollback("--hard").is_err());
    }

    #[test]
    fn repo_folder_names() {
        assert_eq!(repo_folder_name("https://github.com/me/my-thesis.git"), "my-thesis");
        assert_eq!(repo_folder_name("git@github.com:me/thesis.git"), "thesis");
        assert_eq!(repo_folder_name("https://gitlab.com/group/sub/phd/"), "phd");
        assert_eq!(repo_folder_name("/Volumes/USB/backup.git"), "backup");
        assert_eq!(repo_folder_name(r"C:\Users\me\thesis.git"), "thesis");
        assert_eq!(repo_folder_name("git@host:repo"), "repo");
        assert_eq!(repo_folder_name("https://x.org/?q=1"), "project");
        assert_eq!(repo_folder_name(""), "project");
    }

    #[test]
    fn clone_errors_say_what_to_do() {
        assert!(explain_clone_error("fatal: could not read Username for 'https://github.com': terminal prompts disabled").contains("SSH address"));
        assert!(explain_clone_error("Host key verification failed.\nfatal: Could not read from remote repository.").contains("trusted"));
        assert!(explain_clone_error("remote: Repository not found.\nfatal: repository 'https://github.com/x/y.git/' not found").starts_with("No repository"));
        assert!(explain_clone_error("fatal: unable to access 'https://nope.invalid/': Could not resolve host: nope.invalid").contains("reach"));
        assert_eq!(explain_clone_error("fatal: something else"), "something else");
    }

    #[test]
    fn clone_a_repository_and_clean_up_after_a_failure() {
        let Some((_d, g)) = repo() else { return };
        write(&g, "main.tex", "\\documentclass{article}\n");
        g.commit("first", true).unwrap();
        let out = tempfile::tempdir().unwrap();
        let out = crate::fsutil::canonicalize(out.path()).unwrap();
        let no = AtomicBool::new(false);

        let dest = out.join("copy");
        Git::clone_repo(&g.bin, &g.dir.to_string_lossy(), &dest, &no).unwrap();
        // (git may check out CRLF line endings on Windows: core.autocrlf.)
        assert_eq!(std::fs::read_to_string(dest.join("main.tex")).unwrap().replace('\r', ""), "\\documentclass{article}\n");
        assert!(Git::open(g.bin.clone(), &dest).is_some(), "a repository, with its history");

        // A bad address: an error, and no half-made folder left behind.
        let missing = out.join("missing");
        let e = Git::clone_repo(&g.bin, &out.join("nothing-here").to_string_lossy(), &missing, &no).unwrap_err();
        assert!(e.starts_with("No repository"), "{e}");
        assert!(!missing.exists());
        // Cancelled: the same.
        let cancelled = out.join("cancelled");
        let yes = AtomicBool::new(true);
        assert_eq!(Git::clone_repo(&g.bin, &g.dir.to_string_lossy(), &cancelled, &yes).unwrap_err(), "Cancelled.");
        assert!(!cancelled.exists());
        // A folder that was already there (empty) is kept on failure.
        let kept = out.join("kept");
        std::fs::create_dir(&kept).unwrap();
        assert!(Git::clone_repo(&g.bin, &out.join("nothing-here").to_string_lossy(), &kept, &no).is_err());
        assert!(kept.is_dir());
    }

    #[test]
    fn remotes_push_and_pull_to_a_local_bare_repository() {
        let Some((_d, g)) = repo() else { return };
        let bare_dir = tempfile::tempdir().unwrap();
        let bare = crate::fsutil::canonicalize(bare_dir.path()).unwrap().join("backup.git");
        g.run(&["init", "-q", "--bare", bare.to_str().unwrap()]).unwrap();

        assert!(g.add_remote("bad name", "x").is_err());
        assert!(g.add_remote("usb", "--upload-pack=evil").is_err());
        g.add_remote("usb", bare.to_str().unwrap()).unwrap();
        assert_eq!(g.remotes().unwrap()[0].name, "usb");

        write(&g, "a.tex", "v1\n");
        g.commit("v1", true).unwrap();
        let st = g.status().unwrap();
        assert!(st.upstream.is_none());
        g.push("usb", &st).unwrap();
        let st = g.status().unwrap();
        assert_eq!(st.upstream.as_deref(), Some("usb/main"));
        assert_eq!(st.ahead, 0);

        write(&g, "a.tex", "v2\n");
        g.commit("v2", true).unwrap();
        assert_eq!(g.status().unwrap().ahead, 1);
        g.push("usb", &g.status().unwrap()).unwrap();
        g.fetch().unwrap();
        assert_eq!(g.pull(None).unwrap(), "Already up to date");
        assert_eq!(g.status().unwrap().ahead, 0);

        g.remove_remote("usb").unwrap();
        assert!(g.remotes().unwrap().is_empty());
    }

    /// The app binary next to the test binary, to act as the merge driver;
    /// None when it isn't built, or is older than the merge code (an old
    /// Spine would open a window instead of merging).
    fn spine_binary() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let name = if cfg!(windows) { "spine.exe" } else { "spine" };
        let bin = exe.ancestors().skip(1).take(3).map(|d| d.join(name)).find(|p| p.is_file())?;
        let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/json_merge.rs");
        (modified(&bin)? >= modified(&source)?).then_some(bin)
    }

    /// A remote, a clone `a` with one commit pushed and a clone `b` of it.
    fn two_clones() -> Option<(tempfile::TempDir, Git, Git)> {
        let bin = find_git()?;
        let dir = tempfile::tempdir().unwrap();
        let base = crate::fsutil::canonicalize(dir.path()).unwrap();
        let remote = base.join("remote.git");
        let setup = |g: &Git| {
            g.set_identity("Test Writer", "test@example.invalid").unwrap();
            g.run(&["config", "commit.gpgsign", "false"]).unwrap();
            g.run(&["config", "core.autocrlf", "false"]).unwrap();
        };
        Git::new(bin.clone(), base.clone()).run(&["init", "-q", "--bare", "-b", "main", remote.to_str().unwrap()]).unwrap();
        std::fs::create_dir(base.join("a")).unwrap();
        let a = Git::init(bin.clone(), &base.join("a")).unwrap();
        setup(&a);
        a.add_remote("origin", remote.to_str().unwrap()).unwrap();
        write(&a, "ch.tex", "line1\nline2\nline3\nline4\nline5\n");
        write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"}\n  ],\n  \"next_id\": 2\n}\n");
        a.commit("base", true).unwrap();
        a.push("origin", &a.status().unwrap()).unwrap();
        let no = AtomicBool::new(false);
        Git::clone_repo(&bin, remote.to_str().unwrap(), &base.join("b"), &no).unwrap();
        let b = Git::open(bin, &base.join("b")).unwrap();
        setup(&b);
        Some((dir, a, b))
    }

    fn read(g: &Git, rel: &str) -> String {
        std::fs::read_to_string(g.dir.join(rel)).unwrap().replace('\r', "")
    }

    fn library(g: &Git) -> serde_json::Value {
        serde_json::from_str(&read(g, ".spine/library.json")).unwrap()
    }

    #[test]
    fn pull_keeps_uncommitted_work_and_merges_spine_files() {
        let Some(spine) = spine_binary() else { return };
        let Some((_d, a, b)) = two_clones() else { return };
        // There: notes on paper 1 and line 1, pushed.
        write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"from a\"}\n  ],\n  \"next_id\": 2\n}\n");
        write(&a, "ch.tex", "line1 a\nline2\nline3\nline4\nline5\n");
        a.commit("a", true).unwrap();
        a.push("origin", &a.status().unwrap()).unwrap();
        // Here, not committed: a new paper and line 5. A plain pull refuses.
        write(&b, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"from b\"}\n  ],\n  \"next_id\": 3\n}\n");
        write(&b, "ch.tex", "line1\nline2\nline3\nline4\nline5 b\n");
        assert!(b.run(&["pull", "-q", "--ff-only"]).unwrap_err().contains("would be overwritten"));

        let msg = b.pull(Some(&spine)).unwrap();
        assert!(msg.starts_with("Pulled 1 new commit") && msg.contains("kept"), "{msg}");
        assert_eq!(read(&b, "ch.tex"), "line1 a\nline2\nline3\nline4\nline5 b\n", "both edits");
        assert_eq!(library(&b), serde_json::json!({"papers": [{"id": 1, "notes": "from a"}, {"id": 2, "notes": "from b"}], "next_id": 3}));
        let st = b.status().unwrap();
        assert_eq!(st.behind, 0);
        assert!(st.changes.iter().all(|c| !c.is_conflicted()) && st.changes.len() == 2, "still uncommitted: {:?}", st.changes);
        assert!(b.run(&["stash", "list"]).unwrap().trim().is_empty(), "nothing left aside");
    }

    #[test]
    fn pull_combines_commits_on_both_sides() {
        let Some(spine) = spine_binary() else { return };
        let Some((_d, a, b)) = two_clones() else { return };
        // Both add a paper (the same id) and edit different lines, and commit.
        write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"a's\"}\n  ],\n  \"next_id\": 3\n}\n");
        write(&a, "ch.tex", "line1 a\nline2\nline3\nline4\nline5\n");
        a.commit("a", true).unwrap();
        a.push("origin", &a.status().unwrap()).unwrap();
        write(&b, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"b's\"}\n  ],\n  \"next_id\": 3\n}\n");
        write(&b, "ch.tex", "line1\nline2\nline3\nline4\nline5 b\n");
        b.commit("b", true).unwrap();

        let msg = b.pull(Some(&spine)).unwrap();
        assert!(msg.contains("combined"), "{msg}");
        assert_eq!(read(&b, "ch.tex"), "line1 a\nline2\nline3\nline4\nline5 b\n");
        let lib = library(&b);
        let notes: Vec<&str> = lib["papers"].as_array().unwrap().iter().map(|p| p["notes"].as_str().unwrap()).collect();
        assert_eq!(notes, ["", "a's", "b's"], "both new papers, each with its own id: {lib}");
        assert_eq!(lib["next_id"], 4);
        let st = b.status().unwrap();
        assert!(st.changes.is_empty() && st.ahead == 2 && st.behind == 0, "a merge commit to push: {st:?}");
    }

    #[test]
    fn pull_marks_lines_changed_on_both_sides() {
        let Some(spine) = spine_binary() else { return };
        let Some((_d, a, b)) = two_clones() else { return };
        write(&a, "ch.tex", "line1\nline2 a\nline3\nline4\nline5\n");
        a.commit("a", true).unwrap();
        a.push("origin", &a.status().unwrap()).unwrap();
        // Not committed here: the same line.
        write(&b, "ch.tex", "line1\nline2 b\nline3\nline4\nline5\n");
        let e = b.pull(Some(&spine)).unwrap_err();
        assert!(e.contains("ch.tex") && e.contains("<<<<<<<"), "{e}");
        let text = read(&b, "ch.tex");
        assert!(text.contains("<<<<<<<") && text.contains("line2 a") && text.contains("line2 b"), "{text}");
        let st = b.status().unwrap();
        assert_eq!(st.behind, 0, "pulled");
        assert!(st.changes.iter().all(|c| !c.is_conflicted()), "an ordinary change now: {:?}", st.changes);
        assert!(b.run(&["stash", "list"]).unwrap().trim().is_empty(), "the markers hold both versions");

        // Committed on both sides: a merge waits for the fix and a commit.
        write(&b, "ch.tex", "line1\nline2 b\nline3\nline4\nline5\n");
        b.commit("b", true).unwrap();
        write(&a, "ch.tex", "line1\nline2 a2\nline3\nline4\nline5\n");
        a.run(&["pull", "-q"]).ok();
        a.commit("a2", true).unwrap();
        a.push("origin", &a.status().unwrap()).unwrap();
        let e = b.pull(Some(&spine)).unwrap_err();
        assert!(e.contains("ch.tex"), "{e}");
        write(&b, "ch.tex", "line1\nline2 both\nline3\nline4\nline5\n");
        b.commit("Combine", true).unwrap();
        let st = b.status().unwrap();
        assert!(st.changes.is_empty() && st.behind == 0, "{st:?}");
    }

    #[test]
    fn merge_driver_is_registered_once() {
        let Some((_d, g)) = repo() else { return };
        let exe = Path::new(r"C:\Program Files\Spine\spine.exe");
        g.install_merge_driver(exe).unwrap();
        g.install_merge_driver(exe).unwrap();
        let attrs = read(&g, ".git/info/attributes");
        assert_eq!(attrs.matches("merge=spine-json").count(), 1, "{attrs}");
        let driver = g.run(&["config", "--get", "merge.spine-json.driver"]).unwrap();
        assert_eq!(driver.trim(), "\"C:/Program Files/Spine/spine.exe\" merge-json %O %A %B");
        let check = g.run(&["check-attr", "merge", "--", ".spine/library.json", "sub/.spine/settings.json", "main.tex"]).unwrap();
        assert!(check.contains(".spine/library.json: merge: spine-json") && check.contains("sub/.spine/settings.json: merge: spine-json"), "{check}");
        assert!(check.contains("main.tex: merge: unspecified"), "{check}");
    }

    #[test]
    fn open_finds_the_repository_root_from_a_subfolder() {
        let Some((_d, g)) = repo() else { return };
        write(&g, "chapters/x.tex", "x");
        let sub = g.dir.join("chapters");
        let found = Git::open(g.bin.clone(), &sub).unwrap();
        assert_eq!(found.dir, g.dir);
        let not_repo = tempfile::tempdir().unwrap();
        assert!(Git::open(g.bin.clone(), not_repo.path()).is_none());
    }

    #[test]
    fn line_ending_only_changes_are_hidden() {
        let Some((_d, g)) = repo() else { return };
        write(&g, "a.tex", "one\ntwo\n");
        write(&g, "b.tex", "one\ntwo\n");
        g.commit("Start", true).unwrap();
        assert!(g.status().unwrap().changes.is_empty());
        // As a Windows checkout or editor would write them.
        write(&g, "a.tex", "one\r\ntwo\r\n");
        write(&g, "b.tex", "one\r\nthree\r\n");
        let st = g.status().unwrap();
        let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["b.tex"], "a.tex only changed its line endings");
        // Staged changes and new files are never hidden.
        write(&g, "c.tex", "new\r\n");
        g.stage(&["a.tex".into()]).unwrap();
        let st = g.status().unwrap();
        let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
        assert!(paths.contains(&"b.tex") && paths.contains(&"c.tex"));
    }

    #[test]
    fn library_pdfs_are_tracked_even_when_pdfs_are_ignored() {
        let Some((_d, g)) = repo() else { return };
        let untracked = |g: &Git| -> Vec<String> { g.status().unwrap().changes.iter().map(|c| c.path.clone()).collect() };
        // Nothing ignores the papers: the .gitignore is left alone.
        write(&g, ".gitignore", "build/\n");
        write(&g, "papers/smith2020.pdf", "%PDF");
        assert!(!g.ensure_tracked(&g.dir.join("papers")).unwrap());
        assert_eq!(read(&g, ".gitignore"), "build/\n");
        // A LaTeX .gitignore that drops every PDF, without a final newline.
        write(&g, ".gitignore", "build/\n*.pdf");
        write(&g, "main.pdf", "%PDF");
        assert!(!untracked(&g).contains(&"papers/smith2020.pdf".to_string()));
        assert!(g.ensure_tracked(&g.dir.join("papers")).unwrap());
        let paths = untracked(&g);
        assert!(paths.contains(&"papers/smith2020.pdf".to_string()), "{paths:?}");
        assert!(!paths.contains(&"main.pdf".to_string()), "the compiled thesis stays ignored: {paths:?}");
        assert!(read(&g, ".gitignore").starts_with("build/\n*.pdf\n\n# Spine"));
        assert!(!g.ensure_tracked(&g.dir.join("papers")).unwrap(), "only once");
        // An ignored folder, deeper down.
        write(&g, ".gitignore", "refs/\n");
        write(&g, "refs/papers/a.pdf", "%PDF");
        write(&g, "refs/other.txt", "x");
        assert!(g.ensure_tracked(&g.dir.join("refs/papers")).unwrap());
        let paths = untracked(&g);
        assert!(paths.contains(&"refs/papers/a.pdf".to_string()), "{paths:?}");
        assert!(!g.ensure_tracked(&std::env::temp_dir()).unwrap(), "outside the repository");
    }

    #[test]
    fn gitattributes_is_written_only_when_missing() {
        let Some((_d, g)) = repo() else { return };
        write(&g, ".gitattributes", "*.tex text\n");
        g.ensure_gitattributes().unwrap();
        assert_eq!(read(&g, ".gitattributes"), "*.tex text\n");
        std::fs::remove_file(g.dir.join(".gitattributes")).unwrap();
        g.ensure_gitattributes().unwrap();
        assert_eq!(read(&g, ".gitattributes"), GITATTRIBUTES);
    }

    #[test]
    fn numstat_paths() {
        let got = parse_numstat_paths("1\t2\ta.tex\0-\t-\tfig.png\x000\t0\tdir/run.sh\0");
        assert_eq!(got.len(), 3);
        assert!(got.contains("a.tex") && got.contains("fig.png") && got.contains("dir/run.sh"));
    }
}
