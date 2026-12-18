//! Embeds the app icon in the Windows executable (Explorer, taskbar, Start
//! menu). Other systems take the icon from the app bundle or the window.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/spine.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/spine.ico");
        res.compile().expect("embedding the Windows icon");
    }
}
