fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        const ICON: &str = "../../apps/desktop/src-tauri/icons/serial-icon.ico";
        println!("cargo:rerun-if-changed={ICON}");

        // winresource derives both file and product versions from Cargo.
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("ProductName", "Serial Tool")
            .set("FileDescription", "Serial Tool CLI")
            .set("OriginalFilename", "serial-tool.exe")
            .compile()
            .expect("failed to embed Serial Tool CLI resources");
    }
}
