//! Git in the background: the repository's status kept fresh, and operations
//! run on another thread, reporting back as events.

use super::*;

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

    /// Make the library's PDFs in `papers` and Spine's own `files` (the
    /// whiteboards, the work log, the project's dictionary) tracked, in the
    /// background.
    pub fn keep_tracked(&self, papers: PathBuf, files: [PathBuf; 3]) {
        /// One at a time: both may change the .gitignore.
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let Some(g) = self.repo.clone() else { return };
        std::thread::spawn(move || {
            let _one = LOCK.lock();
            if let Err(e) = g.ensure_tracked(&papers) {
                log::warn!("could not keep the library's PDFs in git: {e}");
            }
            for f in files {
                if let Err(e) = g.ensure_file_tracked(&f) {
                    log::warn!("could not keep {} in git: {e}", f.display());
                }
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
