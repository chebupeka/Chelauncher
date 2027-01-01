#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

mod installer;
#[cfg(windows)]
mod window;

#[derive(Debug, PartialEq)]
enum Action {
    Install,
    Check,
    Version,
    Download(PathBuf),
}

fn action(args: &[OsString]) -> Option<Action> {
    match args {
        [] => Some(Action::Install),
        [arg] if arg == "--self-check" => Some(Action::Check),
        [arg] if arg == "--version" => Some(Action::Version),
        [arg, file] if arg == "--download-only" && !file.is_empty() => {
            Some(Action::Download(file.into()))
        }
        _ => None,
    }
}

#[cfg(windows)]
async fn run(check: bool) -> Result<(), String> {
    match window::run(check) {
        Ok(()) => Ok(()),
        Err(error) if check => Err(error.to_string()),
        // A fresh Windows installation may need the WebView2 runtime that
        // the full setup installs. Keep the same verified transfer available.
        Err(_) => window::native_fallback().await,
    }
}

#[cfg(not(windows))]
async fn run(check: bool) -> Result<(), String> {
    if check {
        return Ok(());
    }
    Err(format!(
        "Установщик предназначен для Windows. {}",
        installer::releases_url()
    ))
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> ExitCode {
    let result = match action(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Some(Action::Install) => run(false).await,
        Some(Action::Check) => run(true).await,
        Some(Action::Version) => {
            println!("Chelauncher Downloader {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(Action::Download(path)) => installer::download(|_| {})
            .await
            .and_then(|setup| setup.save(&path))
            .map_err(|error| error.to_string()),
        None => Err(
            "Chelauncher-Downloader.exe [--version | --self-check | --download-only FILE]"
                .to_owned(),
        ),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_invocation_can_install() {
        assert_eq!(action(&[]), Some(Action::Install));
        assert_eq!(action(&["--self-check".into()]), Some(Action::Check));
        assert_eq!(
            action(&["--download-only".into(), "путь к файлу.exe".into()]),
            Some(Action::Download("путь к файлу.exe".into()))
        );
        assert_eq!(action(&["--download-only".into()]), None);
        assert_eq!(action(&["--unknown".into()]), None);
        assert_eq!(action(&["--self-check".into(), "anything".into()]), None);
    }
}
