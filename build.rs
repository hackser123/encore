//! Puts the logo and the name into the exe, for Explorer and pinned shortcuts.
fn main() {
    println!("cargo:rerun-if-changed=assets/encore.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/encore.ico")
            .set("ProductName", "Encore")
            .set("FileDescription", "Encore")
            .compile()
            .expect("the icon could not be added");
    }
}
