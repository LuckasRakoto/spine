use super::*;

// A throwaway key pair, made with scripts/sign-update for these tests.
const TEST_KEY: &str = include_str!("../../assets/test/update-test-key.pub");
const TEST_MANIFEST: &[u8] = include_bytes!("../../assets/test/latest.json");
const TEST_SIG: &str = include_str!("../../assets/test/latest.json.minisig");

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
