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
