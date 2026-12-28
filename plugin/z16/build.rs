//! Name and version in the properties of the Windows file: a code signing service checks them.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "SY.CORE Z-16")
        .set("FileDescription", "SY.CORE Z-16 instrument (VST3 / CLAP)")
        .set("CompanyName", "SY.CORE Audio Instruments")
        .set("LegalCopyright", "Copyright (C) 2026 Antonio Nardone - GNU GPL v3 or later");
    res.compile().expect("version resource");
}
