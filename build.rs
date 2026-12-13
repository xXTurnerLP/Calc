// Windows: embed the icon and version info (from Cargo.toml) in the exe, so Explorer and the
// taskbar show them. Linux has no exe resources; the window icon is set at runtime.
fn main() {
    println!("cargo:rerun-if-changed=assets/calc.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        // Missing only while bootstrapping: `cargo test -- --ignored write_ico` creates it.
        if std::path::Path::new("assets/calc.ico").exists() {
            res.set_icon("assets/calc.ico");
        }
        res.set("FileDescription", "Calc");
        res.set("ProductName", "Calc");
        res.compile()
            .expect("embedding the Windows icon (needs the Windows SDK's rc.exe)");
    }
}
