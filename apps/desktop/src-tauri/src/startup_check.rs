//! Opt-in end-to-end startup test for the packaged desktop binary.
//! Only the temporary database and browser profile are opened. The timeout
//! is deliberately longer than a cold `WebView2` launch on a busy machine.
use std::path::Path;
use std::time::Duration;
use tauri::WebviewWindowBuilder;

pub fn enabled() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--self-check")
}

pub fn setup(app: &mut tauri::App, root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .ok_or("Missing launcher window configuration")?;
    WebviewWindowBuilder::from_config(app, config)?
        .data_directory(root.join("webview"))
        .visible(false)
        // A release signer must be able to distinguish the public target from
        // a developer build even when the file has been renamed.
        .initialization_script(concat!(
            "/*Chelauncher.Build.v1.",
            env!("CHELAUNCHER_CHANNEL"),
            "@",
            env!("CARGO_PKG_VERSION"),
            "*/",
            "Object.defineProperty(window,'__CHELAUNCHER_CHECK__',{value:true})"
        ))
        .build()?;
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        handle.exit(2);
    });
    Ok(())
}
