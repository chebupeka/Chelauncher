fn main() {
    #[cfg(windows)]
    {
        let icon = "../desktop/src-tauri/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        tauri_winres::WindowsResource::new()
            .set_icon(icon)
            .set("FileDescription", "Chelauncher Downloader")
            .set("OriginalFilename", "Chelauncher-Downloader.exe")
            .set("ProductName", "Chelauncher")
            .compile()
            .expect("Cannot embed the Chelauncher icon and version");
    }
}
