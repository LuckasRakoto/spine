//! The `spine` shell command, installed from Settings > Help: like `code`
//! for VS Code, `spine <folder or file>` opens it in Spine.
//!
//! - macOS: a script in `~/.local/bin` (or `~/bin`) if the login shell's
//!   PATH has it, otherwise `/usr/local/bin` (macOS asks for an
//!   administrator password if needed). It starts the app with `open`.
//! - Linux: a script in `~/.local/bin`.
//! - Windows: `spine.cmd` in a `bin` folder next to `spine.exe`, which is
//!   added to the user's PATH.
//!
//! The script turns a relative path into a full one; Spine then opens the
//! thesis the path belongs to (and the file, if it is one).

use std::path::{Path, PathBuf};

/// Every script carries this line, so Spine never replaces or removes a
/// `spine` command it didn't install.
const MARKER: &str = "Installed by Spine";
const USAGE: &str = "usage: spine [folder or file]";

// ---------------------------------------------------------------- opening

/// What to open at start: a thesis folder and maybe a file in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub folder: PathBuf,
    pub file: Option<PathBuf>,
}

/// The thesis that `arg` (a folder or file, absolute or relative to `cwd`)
/// belongs to: the closest folder with a `.spine` folder, else the folder
/// itself (or a file's folder).
pub fn resolve(arg: &Path, cwd: &Path) -> Result<Launch, String> {
    let path = crate::fsutil::normalize(&cwd.join(arg));
    let path = crate::fsutil::canonicalize(&path).map_err(|_| format!("There is no file or folder at {}.", path.display()))?;
    let (start, file) = if path.is_dir() { (path.clone(), None) } else { (path.parent().ok_or("No folder")?.to_path_buf(), Some(path)) };
    Ok(Launch { folder: thesis_root(&start).unwrap_or(start), file })
}

fn thesis_root(from: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir();
    from.ancestors()
        .take_while(|d| d.parent().is_some() && Some(*d) != home.as_deref())
        .find(|d| d.join(crate::workspace::META_DIR).is_dir() || d.join(".thesis").is_dir())
        .map(Path::to_path_buf)
}

/// The path given on the command line, if any. Old macOS versions pass a
/// `-psn_…` process id to apps opened from Finder: not a path.
pub fn arg() -> Option<PathBuf> {
    std::env::args_os().nth(1).filter(|a| !a.to_string_lossy().starts_with("-psn_")).map(PathBuf::from)
}

// ---------------------------------------------------------------- scripts

#[derive(Debug, Clone, Copy, PartialEq)]
enum Os {
    Mac,
    Linux,
    Windows,
}

const OS: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

fn file_name(os: Os) -> &'static str {
    if os == Os::Windows { "spine.cmd" } else { "spine" }
}

/// `s` as one word for sh.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The command's text. `app` is the bundle (macOS) or the executable.
fn script(os: Os, app: &Path) -> String {
    let app_s = app.to_string_lossy();
    match os {
        Os::Mac => format!(
            r#"#!/bin/sh
# {MARKER} (Settings > Help > Command line). Opens a folder or file in Spine.
app={app}
if [ -d "$app" ]; then how=-a; where="$app"; else how=-b; where=local.spine; fi
case "$1" in -h|--help) echo "{USAGE}"; exit 0 ;; esac
if [ $# -eq 0 ]; then exec open "$how" "$where"; fi
case "$1" in /*) p="$1" ;; *) p="$PWD/$1" ;; esac
if [ ! -e "$p" ]; then echo "spine: no such file or folder: $1" >&2; exit 1; fi
exec open -n "$how" "$where" --args "$p"
"#,
            app = sh_quote(&app_s)
        ),
        Os::Linux => format!(
            r#"#!/bin/sh
# {MARKER} (Settings > Help > Command line). Opens a folder or file in Spine.
exe={exe}
case "$1" in -h|--help) echo "{USAGE}"; exit 0 ;; esac
if [ $# -eq 0 ]; then nohup "$exe" >/dev/null 2>&1 & exit 0; fi
case "$1" in /*) p="$1" ;; *) p="$PWD/$1" ;; esac
if [ ! -e "$p" ]; then echo "spine: no such file or folder: $1" >&2; exit 1; fi
nohup "$exe" "$p" >/dev/null 2>&1 &
"#,
            exe = sh_quote(&app_s)
        ),
        // Labels rather than ( ) blocks: paths may contain parentheses.
        Os::Windows => [
            "@echo off".to_string(),
            format!("rem {MARKER} (Settings > Help > Command line). Opens a folder or file in Spine."),
            "setlocal".into(),
            format!("set \"exe={}\"", app_s.replace('%', "%%")),
            "if \"%~1\"==\"\" goto bare".into(),
            "if /i \"%~1\"==\"--help\" goto help".into(),
            "if /i \"%~1\"==\"-h\" goto help".into(),
            "if not exist \"%~f1\" goto missing".into(),
            "start \"\" \"%exe%\" \"%~f1\"".into(),
            "exit /b 0".into(),
            ":bare".into(),
            "start \"\" \"%exe%\"".into(),
            "exit /b 0".into(),
            ":help".into(),
            format!("echo {USAGE}"),
            "exit /b 0".into(),
            ":missing".into(),
            "echo spine: no such file or folder: %1 1>&2".into(),
            "exit /b 1".into(),
            String::new(),
        ]
        .join("\r\n"),
    }
}

// ---------------------------------------------------------------- where

/// What Spine starts: the bundle on macOS, the executable elsewhere.
fn app_path() -> Result<PathBuf, String> {
    Ok(match crate::update::install_target()? {
        crate::update::Target::MacApp(p) | crate::update::Target::Exe(p) => p,
    })
}

/// Folders a command may be in, most preferred first.
fn search_dirs(os: Os, app: &Path) -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    match os {
        Os::Mac => vec![home.join(".local/bin"), home.join("bin"), PathBuf::from("/usr/local/bin")],
        Os::Linux => vec![home.join(".local/bin")],
        Os::Windows => vec![app.parent().map(|d| d.join("bin")).unwrap_or_default()],
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    NotInstalled,
    /// Ours, at this path, up to date.
    Installed(PathBuf),
    /// Ours, but for a Spine elsewhere or an older script.
    Outdated(PathBuf),
    /// Someone else's `spine` is in the way.
    Foreign(PathBuf),
}

/// Ours: carries the marker, or (Linux) is the installer's link to Spine.
fn is_ours(path: &Path) -> bool {
    if let Ok(target) = std::fs::read_link(path)
        && target.file_name().is_some_and(|n| n == "spine")
    {
        return true;
    }
    std::fs::read_to_string(path).is_ok_and(|s| s.contains(MARKER))
}

fn status_in(dirs: &[PathBuf], os: Os, app: &Path) -> Status {
    let want = script(os, app);
    let mut foreign = None;
    for dir in dirs {
        let p = dir.join(file_name(os));
        if p.symlink_metadata().is_err() {
            continue;
        }
        if !is_ours(&p) {
            foreign.get_or_insert(p);
            continue;
        }
        return if std::fs::read_to_string(&p).is_ok_and(|s| s == want) { Status::Installed(p) } else { Status::Outdated(p) };
    }
    foreign.map_or(Status::NotInstalled, Status::Foreign)
}

pub fn status() -> Result<Status, String> {
    let app = app_path()?;
    Ok(status_in(&search_dirs(OS, &app), OS, &app))
}

/// The PATH of the user's login shell: a Finder-started app's own PATH
/// leaves out what shell profiles add, such as ~/.local/bin.
fn login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut child = std::process::Command::new(shell)
        .args(["-ilc", r#"printf '\n__SPINE_PATH__%s__SPINE_PATH__\n' "$PATH""#])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    Some(out.split("__SPINE_PATH__").nth(1)?.to_string())
}

fn in_path(path_var: &str, dir: &Path) -> bool {
    std::env::split_paths(path_var).any(|p| p == dir)
}

/// Where to install: macOS prefers a folder of the user's own that the
/// shell already looks in, so no password is needed.
fn install_dir(os: Os, app: &Path) -> PathBuf {
    let dirs = search_dirs(os, app);
    if os == Os::Mac {
        let path = login_shell_path().unwrap_or_default();
        return dirs.iter().find(|d| !d.starts_with("/usr") && in_path(&path, d)).cloned().unwrap_or_else(|| dirs[dirs.len() - 1].clone());
    }
    dirs[0].clone()
}

// ---------------------------------------------------------------- install

/// Put `text` at `dir/name` by renaming a finished file over it, so a link
/// there is replaced, never written through.
fn write_script(dir: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.spine-tmp-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    let dest = dir.join(name);
    std::fs::rename(&tmp, &dest).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(dest)
}

/// Install (or update) the command. Returns a sentence for the user.
pub fn install() -> Result<String, String> {
    let app = app_path()?;
    let dirs = search_dirs(OS, &app);
    // Update in place where it already is.
    let dir = match status_in(&dirs, OS, &app) {
        Status::Installed(p) | Status::Outdated(p) => p.parent().map(Path::to_path_buf).unwrap_or_default(),
        _ => install_dir(OS, &app),
    };
    let dest = dir.join(file_name(OS));
    if dest.symlink_metadata().is_ok() && !is_ours(&dest) {
        return Err(format!("There is already a different spine command at {}. Spine won't replace it.", dest.display()));
    }
    let text = script(OS, &app);
    match write_script(&dir, file_name(OS), &text) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && OS == Os::Mac => as_admin_install(&dir, &text)?,
        Err(e) => return Err(format!("Couldn't write {}: {e}", dest.display())),
    }
    match OS {
        Os::Windows => {
            windows_path(&dir, true, "Path")?;
            Ok("Installed. Open a new terminal, then type spine followed by a folder or file.".into())
        }
        Os::Linux if !std::env::var("PATH").is_ok_and(|p| in_path(&p, &dir)) => {
            Ok(format!("Installed in {}, which isn't in your PATH yet: add it in your shell profile.", dir.display()))
        }
        _ => Ok(format!("Installed in {}. In a terminal, type spine followed by a folder or file.", dir.display())),
    }
}

/// Remove the command, if it is ours.
pub fn uninstall() -> Result<String, String> {
    let app = app_path()?;
    let p = match status_in(&search_dirs(OS, &app), OS, &app) {
        Status::Installed(p) | Status::Outdated(p) => p,
        _ => return Ok("The spine command isn't installed.".into()),
    };
    match std::fs::remove_file(&p) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && OS == Os::Mac => as_admin(&format!("rm -f {}", sh_quote(&p.to_string_lossy())), "remove the spine command")?,
        Err(e) => return Err(format!("Couldn't remove {}: {e}", p.display())),
    }
    if OS == Os::Windows
        && let Some(dir) = p.parent()
    {
        windows_path(dir, false, "Path")?;
        let _ = std::fs::remove_dir(dir);
    }
    Ok("Removed the spine command.".into())
}

/// macOS: write into a folder that needs an administrator's password.
fn as_admin_install(dir: &Path, text: &str) -> Result<(), String> {
    let tmp = std::env::temp_dir().join(format!("spine-command-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    let d = dir.to_string_lossy();
    let staged = sh_quote(&format!("{d}/.spine.spine-tmp"));
    let cmd = format!(
        "mkdir -p {dq} && cp -f {tq} {staged} && chmod 755 {staged} && mv -f {staged} {dest}",
        dq = sh_quote(&d),
        tq = sh_quote(&tmp.to_string_lossy()),
        dest = sh_quote(&format!("{d}/spine")),
    );
    let r = as_admin(&cmd, &format!("install the spine command in {d}"));
    let _ = std::fs::remove_file(&tmp);
    r
}

/// Run `sh_cmd` as an administrator: macOS asks for the password itself.
fn as_admin(sh_cmd: &str, what: &str) -> Result<(), String> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("do shell script \"{}\" with prompt \"Spine wants to {}.\" with administrator privileges", esc(sh_cmd), esc(what));
    let out = std::process::Command::new("osascript").arg("-e").arg(script).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(if err.contains("-128") { "Cancelled.".into() } else { format!("Couldn't {what}: {}", err.trim()) })
}

/// Windows: add `dir` to (or remove it from) the user's `var` (normally
/// Path), keeping entries such as %USERPROFILE% unexpanded, and tell open
/// programs that it changed.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_path(dir: &Path, add: bool, var: &str) -> Result<(), String> {
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let change = if add {
        "if ($parts -notcontains $d) { $parts += $d }"
    } else {
        "$parts = @($parts | Where-Object { $_ -ne $d })"
    };
    let ps = format!(
        "$ErrorActionPreference = 'Stop'; $name = {name}; $d = {dir}; \
         $k = Get-Item 'HKCU:\\Environment'; \
         $parts = @(($k.GetValue($name, '', 'DoNotExpandEnvironmentNames')) -split ';' | Where-Object {{ $_ -ne '' }}); \
         {change}; \
         if ($parts.Count -gt 0) {{ Set-ItemProperty -Path 'HKCU:\\Environment' -Name $name -Value ($parts -join ';') -Type ExpandString }} \
         else {{ Remove-ItemProperty -Path 'HKCU:\\Environment' -Name $name -ErrorAction SilentlyContinue }}; \
         [Environment]::SetEnvironmentVariable('SPINE_REFRESH', '1', 'User'); \
         [Environment]::SetEnvironmentVariable('SPINE_REFRESH', $null, 'User')",
        name = q(var),
        dir = q(&dir.to_string_lossy()),
    );
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
    crate::update::hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("Couldn't update PATH: {e}"))?;
    if !out.status.success() {
        return Err(format!("Couldn't update PATH: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

// ---------------------------------------------------------------- UI state

#[derive(Default)]
pub struct CliUi {
    /// Checked when Settings > Help first shows, and after each change.
    pub status: Option<Result<Status, String>>,
    pub job: Option<crate::job::Job<String>>,
    pub message: Option<Result<String, String>>,
}

impl CliUi {
    pub fn run(&mut self, ctx: &egui::Context, install_it: bool) {
        if self.job.is_none() {
            self.message = None;
            self.job = Some(crate::job::Job::spawn(ctx, move || if install_it { install() } else { uninstall() }));
        }
    }

    pub fn poll(&mut self) {
        if let Some(r) = self.job.as_ref().and_then(crate::job::Job::poll) {
            self.job = None;
            self.message = Some(r);
            self.status = None;
        }
        if self.status.is_none() && self.job.is_none() {
            self.status = Some(status());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thesis() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::fsutil::canonicalize(dir.path()).unwrap().join("my thesis");
        std::fs::create_dir_all(root.join(".spine")).unwrap();
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::write(root.join("chapters/intro.tex"), "").unwrap();
        (dir, root)
    }

    #[test]
    fn resolves_folders_and_files_to_their_thesis() {
        let (dir, root) = thesis();
        let base = root.parent().unwrap();
        assert_eq!(resolve(Path::new("my thesis"), base).unwrap(), Launch { folder: root.clone(), file: None });
        assert_eq!(resolve(Path::new("."), &root).unwrap().folder, root);
        // A folder or file inside a thesis opens the thesis.
        assert_eq!(resolve(Path::new("chapters"), &root).unwrap().folder, root);
        let l = resolve(Path::new("../chapters/intro.tex"), &root.join("chapters")).unwrap();
        assert_eq!(l, Launch { folder: root.clone(), file: Some(root.join("chapters/intro.tex")) });
        // Absolute paths ignore the current folder.
        assert_eq!(resolve(&root.join("chapters/intro.tex"), Path::new("/")).unwrap().folder, root);
        // Outside any thesis: the folder itself, or the file's folder.
        let plain = base.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("a.tex"), "").unwrap();
        assert_eq!(resolve(Path::new("plain"), base).unwrap().folder, plain);
        assert_eq!(resolve(Path::new("plain/a.tex"), base).unwrap().folder, plain);
        assert!(resolve(Path::new("nope"), base).unwrap_err().contains("no file or folder"));
        drop(dir);
    }

    #[test]
    fn scripts_quote_paths() {
        assert_eq!(sh_quote("/A/it's here"), r"'/A/it'\''s here'");
        let mac = script(Os::Mac, Path::new("/Applications/Spine's.app"));
        assert!(mac.contains(MARKER) && mac.contains(r"app='/Applications/Spine'\''s.app'"));
        let win = script(Os::Windows, Path::new(r"C:\Users\me (x)\100%\spine.exe"));
        assert!(win.contains(r#"set "exe=C:\Users\me (x)\100%%\spine.exe""#), "{win}");
        assert!(win.contains("\r\n") && win.contains(MARKER));
    }

    /// Run a generated script with a stand-in for `open` (macOS) or for
    /// Spine itself (Linux) that records its arguments.
    #[cfg(unix)]
    fn run_script(os: Os, args: &[&str], cwd: &Path) -> (std::process::ExitStatus, String) {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("log");
        let fake = format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > {}\n", sh_quote(&log.to_string_lossy()));
        let bin = tmp.path().join("bin");
        let fake_path = write_script(&bin, if os == Os::Mac { "open" } else { "spine-app" }, &fake).unwrap();
        let app = if os == Os::Mac { tmp.path().join("Spine.app") } else { fake_path };
        std::fs::create_dir_all(tmp.path().join("Spine.app")).unwrap();
        let cmd = write_script(&tmp.path().join("cmd"), "spine", &script(os, &app)).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let status = std::process::Command::new(&cmd).args(args).current_dir(cwd).env("PATH", path).status().unwrap();
        // Linux starts Spine in the background.
        for _ in 0..100 {
            if log.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let got = std::fs::read_to_string(&log).unwrap_or_default().replace(&tmp.path().to_string_lossy().to_string(), "<tmp>");
        (status, got)
    }

    #[cfg(unix)]
    #[test]
    fn mac_script_opens_a_new_window_with_the_full_path() {
        let (_d, root) = thesis();
        let (st, got) = run_script(Os::Mac, &["chapters/intro.tex"], &root);
        assert!(st.success());
        assert_eq!(got, format!("-n\n-a\n<tmp>/Spine.app\n--args\n{}/chapters/intro.tex\n", root.display()));
        let (st, got) = run_script(Os::Mac, &[], &root);
        assert!(st.success());
        assert_eq!(got, "-a\n<tmp>/Spine.app\n");
        let (st, got) = run_script(Os::Mac, &["missing"], &root);
        assert!(!st.success() && got.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn linux_script_starts_spine_with_the_full_path() {
        let (_d, root) = thesis();
        let (st, got) = run_script(Os::Linux, &["."], &root.join("chapters"));
        assert!(st.success());
        assert_eq!(got, format!("{}/chapters/.\n", root.display()));
        let (st, got) = run_script(Os::Linux, &["--help"], &root);
        assert!(st.success() && got.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn status_and_never_touching_someone_elses_command() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        let dirs = vec![a.clone(), b.clone()];
        let app = Path::new("/Applications/Spine.app");
        assert_eq!(status_in(&dirs, Os::Mac, app), Status::NotInstalled);
        // Someone else's spine.
        write_script(&a, "spine", "#!/bin/sh\necho other\n").unwrap();
        assert_eq!(status_in(&dirs, Os::Mac, app), Status::Foreign(a.join("spine")));
        // Ours elsewhere wins over the foreign one.
        write_script(&b, "spine", &script(Os::Mac, app)).unwrap();
        assert_eq!(status_in(&dirs, Os::Mac, app), Status::Installed(b.join("spine")));
        assert_eq!(status_in(&dirs, Os::Mac, Path::new("/Elsewhere/Spine.app")), Status::Outdated(b.join("spine")));
        // The Linux installer's link to Spine counts as ours, and writing
        // replaces the link rather than the program it points to.
        let exe = tmp.path().join("opt/spine");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "program").unwrap();
        let c = tmp.path().join("c");
        std::fs::create_dir_all(&c).unwrap();
        std::os::unix::fs::symlink(&exe, c.join("spine")).unwrap();
        assert!(is_ours(&c.join("spine")));
        write_script(&c, "spine", &script(Os::Linux, &exe)).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "program");
        assert_eq!(status_in(std::slice::from_ref(&c), Os::Linux, &exe), Status::Installed(c.join("spine")));
    }

    #[test]
    fn path_lists() {
        let dir = Path::new(if cfg!(windows) { r"C:\x\bin" } else { "/x/bin" });
        let joined = std::env::join_paths([Path::new("/usr/bin"), dir]).unwrap();
        assert!(in_path(&joined.to_string_lossy(), dir));
        assert!(!in_path("", dir));
    }

    #[cfg(windows)]
    #[test]
    fn windows_script_starts_spine_with_the_full_path() {
        let (_d, root) = thesis();
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("log.txt");
        // A stand-in for spine.exe, a real program like it (a batch file
        // would be re-parsed by cmd): examples/record_args.rs, which cargo
        // builds before the tests run. Copied to a path with a space.
        // Where cargo puts examples depends on its build layout: look up
        // from the test program.
        let exe = std::env::current_exe().unwrap();
        let built = exe.ancestors().map(|a| a.join("examples").join("record_args.exe")).find(|p| p.is_file()).unwrap_or_default();
        let fake = tmp.path().join("fake spine.exe");
        std::fs::copy(&built, &fake).unwrap_or_else(|e| panic!("{}: {e}", built.display()));
        let cmd = write_script(&tmp.path().join("bin"), "spine.cmd", &script(Os::Windows, &fake)).unwrap();
        let st = std::process::Command::new("cmd")
            .arg("/c")
            .arg(&cmd)
            .arg(r"chapters\intro.tex")
            .current_dir(&root)
            .env("SPINE_RECORD_ARGS", &log)
            .status()
            .unwrap();
        assert!(st.success());
        for _ in 0..200 {
            if std::fs::read_to_string(&log).is_ok_and(|s| !s.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let got = std::fs::read_to_string(&log).unwrap_or_else(|e| panic!("Spine wasn't started ({e}); the command was:\n{}", script(Os::Windows, &fake)));
        assert_eq!(got, root.join(r"chapters\intro.tex").to_string_lossy());
        let st = std::process::Command::new("cmd").arg("/c").arg(&cmd).arg("missing").current_dir(&root).status().unwrap();
        assert!(!st.success());
    }

    #[cfg(windows)]
    #[test]
    fn windows_path_edits_keep_one_entry() {
        let var = format!("SPINE_TEST_PATH_{}", std::process::id());
        let dir = Path::new(r"C:\Spine test\bin");
        let read = || {
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &format!("(Get-Item 'HKCU:\\Environment').GetValue('{var}', '', 'DoNotExpandEnvironmentNames')")])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        windows_path(dir, true, &var).unwrap();
        windows_path(dir, true, &var).unwrap();
        assert_eq!(read(), r"C:\Spine test\bin");
        windows_path(dir, false, &var).unwrap();
        assert_eq!(read(), "");
    }
}

/// Writes this system's command for a given Spine to a folder, to try it
/// for real: SPINE_E2E_APP (Spine.app or spine.exe), SPINE_E2E_DIR.
#[cfg(test)]
#[test]
#[ignore = "writes a spine command for a manual end-to-end check"]
fn write_command_for_manual_check() {
    let app = PathBuf::from(std::env::var("SPINE_E2E_APP").expect("SPINE_E2E_APP"));
    let dir = PathBuf::from(std::env::var("SPINE_E2E_DIR").expect("SPINE_E2E_DIR"));
    let p = write_script(&dir, file_name(OS), &script(OS, &app)).unwrap();
    assert_eq!(status_in(&[dir], OS, &app), Status::Installed(p));
}
