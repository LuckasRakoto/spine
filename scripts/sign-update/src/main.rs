//! Signs Spine's update manifest, so the app installs only updates made by
//! the release workflow, whatever server they come from.
//!
//!   sign-update keygen <dir>   make spine-update.key (secret) and spine-update.pub
//!   sign-update sign <file>    write <file>.minisig, with the secret key taken
//!                              from the SPINE_SIGNING_KEY environment variable
//!   sign-update verify <file> <public key file>

use minisign::{KeyPair, PublicKey, PublicKeyBox, SecretKey, SecretKeyBox, SignatureBox};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", dir] => keygen(Path::new(dir)),
        ["sign", file] => sign(Path::new(file)),
        ["verify", file, public] => verify(Path::new(file), Path::new(public)),
        _ => Err("usage: sign-update keygen <dir> | sign <file> | verify <file> <public key file>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sign-update: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(dir: &Path) -> Result<(), String> {
    let secret = dir.join("spine-update.key");
    if secret.exists() {
        return Err(format!("{} already exists; not overwriting it", secret.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Ed25519, which every minisign verifier understands.
    let kp = KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).map_err(|e| e.to_string())?;
    let sk = kp.sk.to_box(Some("Spine update signing key")).map_err(|e| e.to_string())?.into_string();
    let pk = kp.pk.to_box().map_err(|e| e.to_string())?.into_string();
    write_private(&secret, &sk)?;
    std::fs::write(dir.join("spine-update.pub"), pk).map_err(|e| e.to_string())?;
    println!("Wrote {} and spine-update.pub", secret.display());
    Ok(())
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| e.to_string())?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| e.to_string())
}

fn sign(file: &Path) -> Result<(), String> {
    let key = std::env::var("SPINE_SIGNING_KEY").map_err(|_| "SPINE_SIGNING_KEY is not set")?;
    let sk_box = SecretKeyBox::from_string(key.trim()).map_err(|e| format!("bad signing key: {e}"))?;
    let sk = SecretKey::from_unencrypted_box(sk_box).map_err(|e| format!("bad signing key: {e}"))?;
    let data = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let sig = minisign::sign(None, &sk, data, Some(&format!("file:{name}")), None).map_err(|e| e.to_string())?;
    let out = format!("{}.minisig", file.display());
    std::fs::write(&out, sig.into_string()).map_err(|e| e.to_string())?;
    println!("Wrote {out}");
    Ok(())
}

fn verify(file: &Path, public: &Path) -> Result<(), String> {
    let pk_text = std::fs::read_to_string(public).map_err(|e| e.to_string())?;
    let pk = PublicKey::from_box(PublicKeyBox::from_string(&pk_text).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let sig_text = std::fs::read_to_string(format!("{}.minisig", file.display())).map_err(|e| e.to_string())?;
    let sig = SignatureBox::from_string(&sig_text).map_err(|e| e.to_string())?;
    let data = std::fs::File::open(file).map_err(|e| e.to_string())?;
    minisign::verify(&pk, &sig, data, true, false, false).map_err(|e| e.to_string())?;
    println!("Signature OK");
    Ok(())
}
