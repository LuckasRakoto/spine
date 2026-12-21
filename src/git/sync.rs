//! Sharing a repository: cloning, pulling (with Spine's merge driver for
//! .spine files) and installing that driver.

use super::*;

/// Name of Spine's merge driver in git's config and attributes.
pub(super) const MERGE_DRIVER: &str = "spine-json";

/// This program, to register as git's merge driver. Not in tests: there it
/// is the test runner, which can't merge.
pub fn merge_driver_exe() -> Option<PathBuf> {
    if cfg!(test) { None } else { std::env::current_exe().ok() }
}

impl Git {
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
}
