//! Updates from the owner's update server. The release workflow uploads
//! each version there with a signed manifest (`latest.json`); Spine checks
//! the signature with the public key built into it, downloads the build for
//! this system, checks its SHA-256, swaps it in place and restarts.
//!
//! Only builds from the release workflow can update: they carry the token
//! the server asks for. Nothing is sent until "Check for updates" is pressed.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The update server; a build can point elsewhere with SPINE_UPDATE_URL.
pub const SERVER: &str = match option_env!("SPINE_UPDATE_URL") {
    Some(url) => url,
    None => "https://spine.luckas.online",
};
/// Set at build time by the release workflow.
const TOKEN: Option<&str> = option_env!("SPINE_UPDATE_TOKEN");
/// Signs every manifest; the secret half lives in the release workflow.
const PUBLIC_KEY: &str = include_str!("../assets/update-key.pub");
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// This build can fetch updates.
pub fn available() -> bool {
    TOKEN.is_some_and(|t| !t.trim().is_empty())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub notes: Option<String>,
    pub assets: BTreeMap<String, Asset>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Asset {
    /// Path on the server, relative to its root.
    pub file: String,
    pub sha256: String,
    pub size: u64,
}

/// A newer version, and its build for this system.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
    pub date: String,
    pub asset: Asset,
}

/// The manifest key of this system's build.
pub fn platform() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos-universal")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else {
        None
    }
}

/// (major, minor, patch, pre-release) of "1.2.3" or "1.2.3-beta.1".
fn parse_version(v: &str) -> Option<(u64, u64, u64, Option<&str>)> {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let (a, b, c) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    Some((a, b, c, pre))
}

/// `candidate` is a later version than `current` (1.0.0 is later than 1.0.0-beta).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(new), Some(cur)) = (parse_version(candidate), parse_version(current)) else { return false };
    match (new.0, new.1, new.2).cmp(&(cur.0, cur.1, cur.2)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (new.3, cur.3) {
            (None, Some(_)) => true,
            (Some(n), Some(c)) => pre_release_cmp(n, c) == std::cmp::Ordering::Greater,
            _ => false,
        },
    }
}

/// Semver order of two pre-release labels: dot-separated parts left to right,
/// numbers as numbers (beta.10 after beta.9), more parts after fewer.
fn pre_release_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let order = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                _ => x.cmp(y),
            },
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// The manifest, if its signature checks out with `public_key`.
fn verified_manifest(json: &[u8], signature: &str, public_key: &str) -> Result<Manifest, String> {
    let pk = minisign_verify::PublicKey::decode(public_key.replace('\r', "").trim()).map_err(|e| format!("bad update key: {e}"))?;
    let sig = minisign_verify::Signature::decode(signature.replace('\r', "").trim()).map_err(|_| "The update's signature is unreadable.".to_string())?;
    pk.verify(json, &sig, false)
        .map_err(|_| "The update's signature doesn't match. It was not made by the release workflow, so it won't be installed.".to_string())?;
    serde_json::from_slice(json).map_err(|e| format!("The update description is unreadable: {e}"))
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(timeout_secs))).build();
    ureq::Agent::new_with_config(config)
}

fn get(path: &str, timeout_secs: u64) -> Result<ureq::Body, String> {
    let token = TOKEN.ok_or("This build can't fetch updates.")?;
    let resp = agent(timeout_secs)
        .get(format!("{SERVER}/{path}"))
        .header("Authorization", format!("Bearer {}", token.trim()))
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => "The update server has no release yet.".to_string(),
            ureq::Error::StatusCode(401) => "The update server didn't accept this build's token.".to_string(),
            e => format!("Couldn't reach the update server. Check the internet connection. ({e})"),
        })
        .inspect_err(|e| log::warn!("update server, GET {path}: {e}"))?;
    Ok(resp.into_body())
}

/// Ask the server for a version newer than this one.
pub fn check() -> Result<Option<Update>, String> {
    log::info!("checking for updates (this is {CURRENT})");
    let json = get("latest.json", 20)?.with_config().limit(1 << 20).read_to_vec().map_err(|e| e.to_string())?;
    let sig = get("latest.json.minisig", 20)?.read_to_string().map_err(|e| e.to_string())?;
    let m = verified_manifest(&json, &sig, PUBLIC_KEY).inspect_err(|e| log::warn!("update manifest rejected: {e}"))?;
    let r = update_for(m, CURRENT);
    match &r {
        Ok(Some(u)) => log::info!("update available: {}", u.version),
        Ok(None) => log::info!("Spine is up to date"),
        Err(e) => log::warn!("no usable update: {e}"),
    }
    r
}

fn update_for(m: Manifest, current: &str) -> Result<Option<Update>, String> {
    if !is_newer(&m.version, current) {
        return Ok(None);
    }
    let key = platform().ok_or("There are no builds for this system.")?;
    let asset = m.assets.get(key).cloned().ok_or_else(|| format!("Version {} has no build for this system yet.", m.version))?;
    // The file path comes from a signed manifest, but keep it tame anyway.
    if asset.file.contains("..") || asset.file.starts_with('/') {
        return Err("The update description is invalid.".into());
    }
    Ok(Some(Update { version: m.version, date: m.date, asset }))
}

/// What gets replaced: the app bundle on macOS, the executable elsewhere.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    MacApp(PathBuf),
    Exe(PathBuf),
}

impl Target {
    fn path(&self) -> &Path {
        match self {
            Target::MacApp(p) | Target::Exe(p) => p,
        }
    }
}

/// Where this copy of Spine is installed, if it can be updated in place.
pub fn install_target() -> Result<Target, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = crate::fsutil::canonicalize(&exe).unwrap_or(exe);
    target_for(&exe)
}

fn target_for(exe: &Path) -> Result<Target, String> {
    let shown = exe.display();
    if exe.components().any(|c| c.as_os_str() == "target") && exe.parent().and_then(Path::file_name).is_some_and(|n| n == "debug" || n == "release") {
        return Err(format!("This is a development build ({shown}). Install Spine from {SERVER} to get updates."));
    }
    if cfg!(target_os = "macos") {
        let bundle = exe.parent().filter(|p| p.ends_with("Contents/MacOS")).and_then(|p| p.parent()?.parent());
        return match bundle {
            Some(b) if b.extension().is_some_and(|e| e == "app") => Ok(Target::MacApp(b.to_path_buf())),
            _ => Err(format!("Spine isn't running from an app bundle ({shown}), so it can't update itself.")),
        };
    }
    Ok(Target::Exe(exe.to_path_buf()))
}

/// Download, check and swap in the update. Returns what to launch.
pub fn install(update: &Update, target: &Target, progress: &std::sync::atomic::AtomicU64) -> Result<Target, String> {
    let dir = target.path().parent().ok_or("Spine's folder is unknown.")?;
    // Next to the app, so the swap is a rename on the same disk.
    let staging = dir.join(format!(".spine-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("Can't write next to Spine in {}: {e}", dir.display()))?;
    let result = (|| {
        let archive = staging.join("download");
        download(&update.asset, &archive, progress)?;
        let unpacked = staging.join("x");
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        unpack(&archive, &unpacked)?;
        swap(target, &unpacked.join("Spine"))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result.map(|()| target.clone())
}

fn download(asset: &Asset, to: &Path, progress: &std::sync::atomic::AtomicU64) -> Result<(), String> {
    save_checked(get(&asset.file, 600)?.into_reader(), asset, to, progress)
}

/// Write `reader` to `to`, failing unless its size and SHA-256 match `asset`.
fn save_checked(mut reader: impl Read, asset: &Asset, to: &Path, progress: &std::sync::atomic::AtomicU64) -> Result<(), String> {
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > asset.size {
            return Err("The download is larger than announced.".into());
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        progress.store(total, std::sync::atomic::Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if total != asset.size || !got.eq_ignore_ascii_case(asset.sha256.trim()) {
        return Err("The download is damaged (its checksum doesn't match). Try again.".into());
    }
    Ok(())
}

fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        // ditto keeps the bundle's permissions and structure.
        let mut c = std::process::Command::new("ditto");
        c.arg("-x").arg("-k").arg(archive).arg(into);
        c
    } else if cfg!(target_os = "windows") {
        // tar.exe ships with Windows 10 and later and reads zip files.
        let mut c = std::process::Command::new("tar");
        c.arg("-xf").arg(archive).arg("-C").arg(into);
        c
    } else {
        let mut c = std::process::Command::new("tar");
        c.arg("-xzf").arg(archive).arg("-C").arg(into);
        c
    };
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("Couldn't unpack the update: {e}"))?;
    if !out.status.success() {
        return Err(format!("Couldn't unpack the update: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn hide_console(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}

#[cfg(not(windows))]
pub(crate) fn hide_console(_: &mut std::process::Command) {}

/// The previous version, kept until the next start in case the swap fails.
fn backup_of(target: &Target) -> PathBuf {
    match target {
        Target::MacApp(p) => p.with_file_name(format!(".{}.old", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())),
        Target::Exe(p) => p.with_file_name(format!("{}.old", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())),
    }
}

fn swap(target: &Target, unpacked: &Path) -> Result<(), String> {
    let new = match target {
        Target::MacApp(_) => unpacked.join("Spine.app"),
        Target::Exe(p) => unpacked.join(p.file_name().ok_or("bad path")?),
    };
    if !new.exists() {
        return Err("The update doesn't contain Spine. It won't be installed.".into());
    }
    let current = target.path();
    let backup = backup_of(target);
    remove_any(&backup);
    // A running program can be renamed (Windows can't overwrite it).
    std::fs::rename(current, &backup).map_err(|e| format!("Couldn't move the current version aside: {e}"))?;
    if let Err(e) = std::fs::rename(&new, current) {
        let _ = std::fs::rename(&backup, current);
        return Err(format!("Couldn't put the new version in place: {e}"));
    }
    Ok(())
}

fn remove_any(p: &Path) {
    if p.is_dir() {
        let _ = std::fs::remove_dir_all(p);
    } else {
        let _ = std::fs::remove_file(p);
    }
}

/// Start the newly installed version.
pub fn relaunch(target: &Target) -> Result<(), String> {
    let mut cmd = match target {
        Target::MacApp(p) => {
            let mut c = std::process::Command::new("open");
            c.arg("-n").arg(p);
            c
        }
        Target::Exe(p) => std::process::Command::new(p),
    };
    log::info!("starting the new version: {target:?}");
    cmd.spawn().map(|_| ()).map_err(|e| {
        log::error!("could not start the new version: {e}");
        format!("Couldn't start the new version: {e}")
    })
}

/// Remove what an update left behind (the previous version). Called at start.
pub fn clean_up() {
    if let Ok(target) = install_target() {
        remove_any(&backup_of(&target));
        if let Some(dir) = target.path().parent()
            && let Ok(rd) = std::fs::read_dir(dir)
        {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with(".spine-update-") {
                    remove_any(&e.path());
                }
            }
        }
    }
}

// ---------------------------------------------------------------- UI state

#[derive(Default)]
pub struct UpdateUi {
    pub checking: Option<crate::job::Job<Option<Update>>>,
    pub found: Option<Result<Option<Update>, String>>,
    pub installing: Option<crate::job::Job<Target>>,
    pub progress: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub install_error: Option<String>,
    /// Installed: the app should save, start the new version and quit.
    pub ready: Option<Target>,
}

impl UpdateUi {
    pub fn check(&mut self, ctx: &egui::Context) {
        if self.checking.is_none() {
            self.found = None;
            self.install_error = None;
            self.checking = Some(crate::job::Job::spawn(ctx, check));
        }
    }

    pub fn install(&mut self, ctx: &egui::Context, update: Update) {
        if self.installing.is_some() {
            return;
        }
        let target = match install_target() {
            Ok(t) => t,
            Err(e) => {
                self.install_error = Some(e);
                return;
            }
        };
        self.install_error = None;
        self.progress.store(0, std::sync::atomic::Ordering::Relaxed);
        let progress = self.progress.clone();
        let ctx2 = ctx.clone();
        self.installing = Some(crate::job::Job::spawn(ctx, move || {
            // Repaint now and then so the progress shows.
            let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let d2 = done.clone();
            std::thread::spawn(move || {
                while !d2.load(std::sync::atomic::Ordering::Relaxed) {
                    ctx2.request_repaint();
                    std::thread::sleep(Duration::from_millis(250));
                }
            });
            log::info!("installing update {} into {:?}", update.version, target);
            let r = install(&update, &target, &progress);
            match &r {
                Ok(_) => log::info!("update {} installed", update.version),
                Err(e) => log::error!("update {} failed: {e}", update.version),
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            r
        }));
    }

    pub fn poll(&mut self) {
        if let Some(r) = self.checking.as_ref().and_then(crate::job::Job::poll) {
            self.found = Some(r);
            self.checking = None;
        }
        if let Some(r) = self.installing.as_ref().and_then(crate::job::Job::poll) {
            self.installing = None;
            match r {
                Ok(t) => self.ready = Some(t),
                Err(e) => self.install_error = Some(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A throwaway key pair, made with scripts/sign-update for these tests.
    const TEST_KEY: &str = include_str!("../assets/test/update-test-key.pub");
    const TEST_MANIFEST: &[u8] = include_bytes!("../assets/test/latest.json");
    const TEST_SIG: &str = include_str!("../assets/test/latest.json.minisig");

    #[test]
    fn versions_compare() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"), "numbers, not text");
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(is_newer("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.0.0-beta", "1.0.0"));
        assert!(is_newer("1.0.0-beta.10", "1.0.0-beta.9"), "pre-release numbers, not text");
        assert!(!is_newer("1.0.0-beta.9", "1.0.0-beta.10"));
        assert!(is_newer("1.0.0-beta.1", "1.0.0-beta"));
        assert!(is_newer("1.0.0-rc.1", "1.0.0-beta.12"));
        assert!(!is_newer("garbage", "1.0.0"));
        assert!(!is_newer("1.0", "0.1.0"));
    }

    #[test]
    fn signed_manifest_is_accepted_and_tampering_is_not() {
        let m = verified_manifest(TEST_MANIFEST, TEST_SIG, TEST_KEY).unwrap();
        assert_eq!(m.version, "9.9.9");
        assert_eq!(m.assets["windows-x64"].file, "9.9.9/Spine-9.9.9-windows-x64.zip");
        let mut tampered = TEST_MANIFEST.to_vec();
        let i = tampered.iter().position(|&b| b == b'9').unwrap();
        tampered[i] = b'8';
        assert!(verified_manifest(&tampered, TEST_SIG, TEST_KEY).unwrap_err().contains("doesn't match"));
        // Signed with the test key: the real key rejects it.
        assert!(verified_manifest(TEST_MANIFEST, TEST_SIG, PUBLIC_KEY).is_err());
        // The real key is a valid minisign key.
        assert!(minisign_verify::PublicKey::decode(PUBLIC_KEY.trim()).is_ok());
        // Keys and signatures with Windows line endings still work.
        let crlf = |s: &str| s.replace('\n', "\r\n");
        assert!(verified_manifest(TEST_MANIFEST, &crlf(TEST_SIG), &crlf(TEST_KEY)).is_ok());
    }

    #[test]
    fn picks_this_systems_build_when_newer() {
        let m: Manifest = serde_json::from_slice(TEST_MANIFEST).unwrap();
        let u = update_for(m.clone(), "0.1.0").unwrap().unwrap();
        assert_eq!(u.version, "9.9.9");
        assert_eq!(u.asset, m.assets[platform().unwrap()]);
        assert_eq!(update_for(m.clone(), "9.9.9").unwrap(), None, "same version: nothing to do");
        let mut bad = m;
        bad.assets.get_mut(platform().unwrap()).unwrap().file = "../../etc/passwd".into();
        assert!(update_for(bad, "0.1.0").is_err());
    }

    #[test]
    fn install_targets() {
        let dev = Path::new("/Users/me/spine/target/release/spine");
        assert!(target_for(dev).unwrap_err().contains("development build"));
        if cfg!(target_os = "macos") {
            assert_eq!(target_for(Path::new("/Applications/Spine.app/Contents/MacOS/spine")).unwrap(), Target::MacApp("/Applications/Spine.app".into()));
            assert!(target_for(Path::new("/usr/local/bin/spine")).is_err());
            assert_eq!(backup_of(&Target::MacApp("/Applications/Spine.app".into())), PathBuf::from("/Applications/.Spine.app.old"));
        } else {
            let exe = std::env::temp_dir().join("Spine").join("spine.exe");
            assert_eq!(target_for(&exe).unwrap(), Target::Exe(exe.clone()));
            assert_eq!(backup_of(&Target::Exe(exe.clone())), exe.with_file_name("spine.exe.old"));
        }
    }

    #[test]
    fn swap_replaces_and_keeps_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("spine.exe");
        std::fs::write(&exe, "old").unwrap();
        let unpacked = dir.path().join("x/Spine");
        std::fs::create_dir_all(&unpacked).unwrap();
        std::fs::write(unpacked.join("spine.exe"), "new").unwrap();
        let t = Target::Exe(exe.clone());
        swap(&t, &unpacked).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(backup_of(&t)).unwrap(), "old");
        // An archive without Spine changes nothing.
        let empty = dir.path().join("y/Spine");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(swap(&t, &empty).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
    }

    #[test]
    fn downloads_must_match_size_and_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("download");
        let data = b"pretend this is Spine".to_vec();
        let sha: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let asset = Asset { file: "x".into(), sha256: sha.clone(), size: data.len() as u64 };
        let progress = std::sync::atomic::AtomicU64::new(0);

        save_checked(std::io::Cursor::new(&data), &asset, &to, &progress).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), data);
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), data.len() as u64);

        let mut damaged = data.clone();
        damaged[0] ^= 1;
        assert!(save_checked(std::io::Cursor::new(&damaged), &asset, &to, &progress).unwrap_err().contains("damaged"));
        let short = Asset { size: 3, ..asset.clone() };
        assert!(save_checked(std::io::Cursor::new(&data), &short, &to, &progress).unwrap_err().contains("larger"));
        let longer = Asset { size: data.len() as u64 + 5, ..asset };
        assert!(save_checked(std::io::Cursor::new(&data), &longer, &to, &progress).unwrap_err().contains("damaged"));
    }
}

/// A real update, end to end, against a local copy of the update server.
/// Run by hand: see scripts/update-server/README.md.
#[cfg(test)]
#[test]
#[ignore = "needs a local update server; set SPINE_E2E_APP to an installed copy to update"]
fn end_to_end_update_from_a_local_server() {
    let app = PathBuf::from(std::env::var("SPINE_E2E_APP").expect("SPINE_E2E_APP"));
    assert!(available(), "build with SPINE_UPDATE_TOKEN and SPINE_UPDATE_URL set");
    let u = check().unwrap().expect("the server offers a newer version");
    let target = if cfg!(target_os = "macos") { Target::MacApp(app.clone()) } else { Target::Exe(app.clone()) };
    let progress = std::sync::atomic::AtomicU64::new(0);
    install(&u, &target, &progress).unwrap();
    assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), u.asset.size);
    assert!(app.exists(), "new version in place");
    assert!(backup_of(&target).exists(), "previous version kept until the next start");
}
