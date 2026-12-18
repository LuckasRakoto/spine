//! A stand-in for Spine in the `spine` command's Windows test: writes its
//! first argument to the file named by SPINE_RECORD_ARGS.

fn main() {
    if let Ok(out) = std::env::var("SPINE_RECORD_ARGS") {
        let _ = std::fs::write(out, std::env::args().nth(1).unwrap_or_default());
    }
}
