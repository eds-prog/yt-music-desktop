// Embed the icon (resource id 1, which the window also loads), the manifest and version info in the exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1")
            .set("FileDescription", "YT Music")
            .set("ProductName", "YT Music")
            // Common Controls 6, which the close dialog needs
            .set_manifest_file("assets/app.manifest");
        if let Err(e) = res.compile() {
            panic!("embedding the icon failed: {e}");
        }
    }
}
