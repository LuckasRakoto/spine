//! Diagnostic log: a plain-text file that records what the app did, so a
//! bug can be traced after the fact.
//!
//! The file is `logs/spine.log` next to `config.json` (so it follows
//! portable mode). When it grows past [`MAX_BYTES`] it is renamed to
//! `spine.old.log` and a new one is started, so at most two files are kept.
//!
//! Spine's own messages are kept from `info` up (`debug` up in debug
//! builds); other libraries only from `warn` up. `SPINE_LOG=debug` (or
//! `trace`, `warn`, `error`, `off`) changes Spine's level. Debug builds
//! also print every line to stderr.
//!
//! Never log secrets: API keys, passwords, or tokens in remote URLs (see
//! [`redact_url`]).

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE_NAME: &str = "spine.log";
pub const OLD_FILE_NAME: &str = "spine.old.log";
/// Size at which the log is rotated.
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Environment variable that sets Spine's log level.
pub const LEVEL_ENV: &str = "SPINE_LOG";

struct Sink {
    file: Option<File>,
    written: u64,
}

struct Logger {
    path: PathBuf,
    own_level: LevelFilter,
    echo: bool,
    sink: Mutex<Sink>,
}

/// The folder that holds the log files.
pub fn log_dir() -> PathBuf {
    let cfg = crate::config::config_path();
    cfg.parent().map(Path::to_path_buf).unwrap_or_default().join("logs")
}

/// The current log file.
pub fn log_path() -> PathBuf {
    log_dir().join(FILE_NAME)
}

/// Start logging to [`log_path`] and record panics. Call once, first
/// thing in `main`. Failing to open the file is not fatal: the app runs
/// without a log (debug builds still print to stderr).
pub fn init() {
    let own_level = std::env::var(LEVEL_ENV).ok().and_then(|v| parse_level(&v)).unwrap_or(if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
    let path = log_path();
    let (file, written) = match open(&path) {
        Ok((f, n)) => (Some(f), n),
        Err(e) => {
            eprintln!("spine: could not open the log file {}: {e}", path.display());
            (None, 0)
        }
    };
    let logger = Logger { path, own_level, echo: cfg!(debug_assertions), sink: Mutex::new(Sink { file, written }) };
    if log::set_boxed_logger(Box::new(logger)).is_err() {
        return; // already set up
    }
    log::set_max_level(own_level.max(LevelFilter::Warn));
    install_panic_hook();
    log::info!(
        "==== Spine {} starting ({} {}, {} build) ====",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) { "debug" } else { "release" }
    );
    log::info!("preferences: {}", crate::config::config_path().display());
    if let Ok(exe) = std::env::current_exe() {
        log::debug!("executable: {}", exe.display());
    }
}

fn parse_level(s: &str) -> Option<LevelFilter> {
    s.trim().parse().ok()
}

/// Open `path` for appending, rotating it first if it is too big.
fn open(path: &Path) -> std::io::Result<(File, u64)> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.metadata().is_ok_and(|m| m.len() >= MAX_BYTES) {
        rotate(path);
    }
    let f = OpenOptions::new().create(true).append(true).open(path)?;
    let n = f.metadata().map(|m| m.len()).unwrap_or(0);
    Ok((f, n))
}

fn rotate(path: &Path) {
    let old = path.with_file_name(OLD_FILE_NAME);
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::rename(path, &old);
}

impl Logger {
    fn wanted(&self, target: &str, level: Level) -> bool {
        let limit = if is_own(target) { self.own_level } else { LevelFilter::Warn };
        level <= limit
    }
}

fn is_own(target: &str) -> bool {
    target == "spine" || target.starts_with("spine::")
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        self.wanted(m.target(), m.level())
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(SystemTime::now(), record.level(), record.target(), std::thread::current().name(), &record.args().to_string());
        if self.echo {
            eprint!("{line}");
        }
        let Ok(mut sink) = self.sink.lock() else { return };
        if sink.written >= MAX_BYTES {
            sink.file = None;
            rotate(&self.path);
            if let Ok((f, n)) = open(&self.path) {
                sink.file = Some(f);
                sink.written = n;
            }
        }
        if let Some(f) = sink.file.as_mut()
            && f.write_all(line.as_bytes()).is_ok()
        {
            sink.written += line.len() as u64;
        }
    }

    fn flush(&self) {
        if let Ok(mut sink) = self.sink.lock()
            && let Some(f) = sink.file.as_mut()
        {
            let _ = f.flush();
        }
    }
}

/// `2026-12-19T02:16:04.123Z INFO  [compiler] (main) message`
fn format_line(now: SystemTime, level: Level, target: &str, thread: Option<&str>, msg: &str) -> String {
    let module = target.strip_prefix("spine::").unwrap_or(target);
    let thread = thread.map(|t| format!(" ({t})")).unwrap_or_default();
    let mut line = format!("{} {level:<5} [{module}]{thread} {msg}", timestamp(now));
    if !line.ends_with('\n') {
        line.push('\n');
    }
    line
}

/// UTC time as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn timestamp(t: SystemTime) -> String {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs();
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, day) = civil_from_days(days as i64);
    format!("{y:04}-{m:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, d.subsec_millis())
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Write panics (message, place and backtrace) to the log before the
/// usual handling, so a crash leaves a trace even without a terminal.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        log::error!("PANIC in thread '{thread}' at {place}: {msg}\n{bt}");
        log::logger().flush();
        previous(info);
    }));
}

/// Hide the password or token in a URL such as
/// `https://user:token@github.com/x.git` → `https://user:***@github.com/x.git`.
/// Text that isn't such a URL is returned as is.
pub fn redact_url(s: &str) -> String {
    let Some(scheme_end) = s.find("://") else { return s.to_string() };
    let rest = &s[scheme_end + 3..];
    let host_end = rest.find('/').unwrap_or(rest.len());
    let Some(at) = rest[..host_end].rfind('@') else { return s.to_string() };
    let user = &rest[..at];
    let shown = match user.split_once(':') {
        Some((name, _)) => format!("{name}:***"),
        None => "***".to_string(),
    };
    format!("{}{shown}{}", &s[..scheme_end + 3], &rest[at..])
}

/// Git arguments for the log, with credentials in URLs hidden.
pub fn redact_args(args: &[&str]) -> String {
    args.iter().map(|a| redact_url(a)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_are_utc_iso() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // 2026-12-19T02:16:04.250Z
        let t = UNIX_EPOCH + Duration::from_millis(1_797_646_564_250);
        assert_eq!(timestamp(t), "2026-12-19T02:16:04.250Z");
        // leap day
        let t = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(timestamp(t), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn lines_name_level_module_and_thread() {
        let l = format_line(UNIX_EPOCH, Level::Warn, "spine::compiler", Some("compile"), "oops");
        assert_eq!(l, "1970-01-01T00:00:00.000Z WARN  [compiler] (compile) oops\n");
        let l = format_line(UNIX_EPOCH, Level::Info, "wgpu_core", None, "hi\n");
        assert_eq!(l, "1970-01-01T00:00:00.000Z INFO  [wgpu_core] hi\n");
    }

    #[test]
    fn only_spine_gets_the_chosen_level() {
        let lg = Logger { path: PathBuf::new(), own_level: LevelFilter::Debug, echo: false, sink: Mutex::new(Sink { file: None, written: 0 }) };
        assert!(lg.wanted("spine::git", Level::Debug));
        assert!(!lg.wanted("spine::git", Level::Trace));
        assert!(!lg.wanted("eframe", Level::Info));
        assert!(lg.wanted("eframe", Level::Warn));
        assert!(!lg.wanted("spinelike", Level::Info));
        assert_eq!(parse_level("DEBUG"), Some(LevelFilter::Debug));
        assert_eq!(parse_level("nope"), None);
    }

    #[test]
    fn rotates_big_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("logs").join(FILE_NAME);
        let (mut f, n) = open(&p).unwrap();
        assert_eq!(n, 0);
        f.write_all(&vec![b'x'; MAX_BYTES as usize]).unwrap();
        drop(f);
        let (_, n) = open(&p).unwrap();
        assert_eq!(n, 0);
        assert_eq!(std::fs::metadata(p.with_file_name(OLD_FILE_NAME)).unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn urls_lose_their_secrets() {
        assert_eq!(redact_url("https://me:ghp_secret@github.com/a/b.git"), "https://me:***@github.com/a/b.git");
        assert_eq!(redact_url("https://token@github.com/a/b.git"), "https://***@github.com/a/b.git");
        assert_eq!(redact_url("https://github.com/a/b.git"), "https://github.com/a/b.git");
        assert_eq!(redact_url("git@github.com:a/b.git"), "git@github.com:a/b.git");
        assert_eq!(redact_url("https://github.com/a@b"), "https://github.com/a@b");
        assert_eq!(redact_args(&["push", "https://u:p@h/x"]), "push https://u:***@h/x");
    }
}
