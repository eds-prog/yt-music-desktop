// Embed the icon (resource id 1, which the window also loads) and version info in the exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1")
            .set("FileDescription", "YT Music")
            .set("ProductName", "YT Music");
        if let Err(e) = res.compile() {
            panic!("embedding the icon failed: {e}");
        }
    }
}
