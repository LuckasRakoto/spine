//! Parsing git's output and the small helpers around it, kept apart from
//! the code that runs git.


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

pub(super) fn parse_branch_line(head: &str, st: &mut RepoStatus) {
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

pub(super) const LOG_FORMAT: &str = "--pretty=format:%H%x1f%h%x1f%an%x1f%at%x1f%D%x1f%s%x1e";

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


/// git's message for a failed pull, with what to do about the common ones.
pub(super) fn explain_pull_error(err: &str) -> String {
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
pub(super) fn explain_clone_error(err: &str) -> String {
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
pub(super) fn papers_unignore(parts: &[String]) -> String {
    let mut out = String::from("\n# Spine: keep the library's PDFs in git\n");
    for i in 1..=parts.len() {
        out.push_str(&format!("!/{}/\n", parts[..i].join("/")));
    }
    out.push_str(&format!("!/{}/**/*.pdf\n", parts.join("/")));
    out
}

/// The .gitignore lines that un-ignore Spine's file `path` in the folder
/// `dir`. When the whole folder is ignored it has to be let back in first,
/// and then everything else in it ignored again.
pub(super) fn file_unignore(dir: &str, path: &str, dir_ignored: bool) -> String {
    let folder = if dir_ignored { format!("!/{dir}/\n/{dir}/*\n") } else { String::new() };
    format!("\n# Spine: keep the whiteboards in git\n{folder}!/{path}\n")
}

/// Lines of gitignore the app adds when it initialises a repository.
pub const GITIGNORE: &str = "# LaTeX build output\nbuild/\n*.aux\n*.log\n*.out\n*.toc\n*.lof\n*.lot\n*.bbl\n*.blg\n*.bcf\n*.run.xml\n*.fls\n*.fdb_latexmk\n*.synctex.gz\n*.bak\n.DS_Store\n";

/// Written into new repositories (and existing ones without a
/// `.gitattributes`): git stores and checks out LF everywhere, so a thesis
/// edited on both Windows and macOS doesn't show unchanged files as modified.
pub const GITATTRIBUTES: &str = "# Same line endings (LF) on Windows, macOS and Linux, so switching\n# computers does not mark unchanged files as modified.\n* text=auto eol=lf\n*.pdf binary\n*.png binary\n*.jpg binary\n*.jpeg binary\n";

/// Paths in `git diff --numstat -z` output.
pub(super) fn parse_numstat_paths(out: &str) -> std::collections::HashSet<String> {
    out.split('\0').filter_map(|e| e.splitn(3, '\t').nth(2)).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

pub(super) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
