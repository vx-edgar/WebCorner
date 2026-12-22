// Windows: put WebPad's icon inside webpad.exe, so Explorer, the taskbar and the Start menu show it
// (the Mac app takes its icon from icon.icns in the bundle).
fn main() {
    println!("cargo:rerun-if-changed=webpad.rc");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // Only when building on Windows (CI): cross-checks from other systems have no resource compiler.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && cfg!(windows) {
        embed_resource::compile("webpad.rc", embed_resource::NONE).manifest_optional().expect("webpad.rc");
    }
}
