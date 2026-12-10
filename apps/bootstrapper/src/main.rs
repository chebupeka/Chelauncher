use std::{io, process::ExitCode};

mod installer;

#[tokio::main]
async fn main() -> ExitCode {
    println!("Chelauncher — установка для Windows\n");
    if let Err(error) = installer::run().await {
        eprintln!("\nНе удалось установить Chelauncher. {error}");
        eprintln!(
            "Установщик можно скачать вручную: {}",
            installer::releases_url()
        );
        eprintln!("Нажмите Enter, чтобы закрыть окно.");
        let _ = io::stdin().read_line(&mut String::new());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
