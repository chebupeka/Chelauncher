use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use chelauncher_domain::launch::ProcessExit;

/// How much of each log end is scanned; crashes are reported at the end of the output.
const SCANNED_BYTES: u64 = 256 * 1024;
const TAIL_LINES: usize = 40;

/// Known failure signatures mapped to advice a player can act on, checked in order.
const HINTS: &[(&[&str], &str)] = &[
    (
        &["java.lang.OutOfMemoryError"],
        "Игре не хватило памяти. Увеличьте объём памяти в настройках.",
    ),
    (
        &[
            "Could not reserve enough space",
            "Invalid maximum heap size",
            "Initial heap size set to a larger value",
        ],
        "Java не смогла выделить столько памяти. Уменьшите объём памяти в настройках.",
    ),
    (
        &[
            "UnsupportedClassVersionError",
            "compiled by a more recent version of the Java Runtime",
        ],
        "Игре или моду нужна более новая версия Java.",
    ),
    (
        // modlauncher 8.0.x (Forge 1.16.3–1.16.5) on Java 8u321+, printed by Java 8, and
        // securejarhandler before 0.9.54 (Forge 1.17.1 before 37.0.75) on Java 17, printed by 11+.
        &[
            "NoSuchMethodError: sun.security.util.ManifestEntryVerifier",
            "NoSuchMethodError: 'void sun.security.util.ManifestEntryVerifier",
        ],
        "Эта версия Forge несовместима с этой версией Java. Обновите Forge.",
    ),
    (
        &[
            "Found duplicate mods",
            "Duplicate mod",
            "DuplicateModsFoundException",
        ],
        "В сборке есть два одинаковых мода. Удалите лишний.",
    ),
    (
        &[
            "Incompatible mods found",
            "Incompatible mod set",
            "ModResolutionException",
            "requires any version of",
            "requires version",
        ],
        "Моды несовместимы: какому-то моду нужна другая версия игры или другой мод.",
    ),
    (
        &[
            "Mixin apply failed",
            "MixinApplyError",
            "InvalidInjectionException",
            "MixinTransformerError",
        ],
        "Конфликт модов: один мод не смог встроиться в игру. Отключите недавно добавленные моды.",
    ),
    (
        &[
            "Pixel format not accelerated",
            "GLFW error 65542",
            "WGL: The driver does not appear to support OpenGL",
            "No OpenGL context",
        ],
        "Видеодрайвер не поддерживает OpenGL. Обновите драйвер видеокарты.",
    ),
    (
        &["EXCEPTION_ACCESS_VIOLATION"],
        "Сбой в драйвере видеокарты или в моде рендеринга. Обновите драйвер или отключите шейдеры.",
    ),
];

pub fn crash_hint(output: &str) -> Option<String> {
    HINTS
        .iter()
        .find(|(signatures, _)| {
            signatures
                .iter()
                .any(|signature| output.contains(signature))
        })
        .map(|(_, hint)| (*hint).to_owned())
}

/// Adds the cause, the log location and its last lines to a failed exit.
pub async fn explain_failure(
    exit: ProcessExit,
    started: SystemTime,
    working_directory: &Path,
    stdout: &Path,
    stderr: &Path,
) -> ProcessExit {
    if exit.success {
        return exit;
    }
    let crash_report = newest_crash_report(&working_directory.join("crash-reports"), started).await;
    let mut output = String::new();
    for path in crash_report
        .iter()
        .map(PathBuf::as_path)
        .chain([stderr, stdout])
    {
        output.push_str(&read_tail(path).await);
        output.push('\n');
    }
    // A crash report is the most precise explanation; otherwise show what Java printed.
    let tail_source = if let Some(report) = &crash_report {
        read_tail(report).await
    } else {
        let errors = read_tail(stderr).await;
        if errors.trim().is_empty() {
            read_tail(stdout).await
        } else {
            errors
        }
    };
    let lines: Vec<String> = tail_source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect();
    ProcessExit {
        crash_hint: crash_hint(&output),
        log_file: Some(crash_report.unwrap_or_else(|| stdout.to_path_buf())),
        log_tail: lines[lines.len().saturating_sub(TAIL_LINES)..].to_vec(),
        ..exit
    }
}

async fn newest_crash_report(directory: &Path, started: SystemTime) -> Option<PathBuf> {
    let mut entries = tokio::fs::read_dir(directory).await.ok()?;
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Ok(modified) = entry
            .metadata()
            .await
            .and_then(|metadata| metadata.modified())
        else {
            continue;
        };
        if modified >= started && newest.as_ref().is_none_or(|(time, _)| modified > *time) {
            newest = Some((modified, entry.path()));
        }
    }
    newest.map(|(_, path)| path)
}

async fn read_tail(path: &Path) -> String {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return String::new();
    };
    let length = file.metadata().await.map_or(0, |metadata| metadata.len());
    if file
        .seek(std::io::SeekFrom::Start(
            length.saturating_sub(SCANNED_BYTES),
        ))
        .await
        .is_err()
    {
        return String::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).await.is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_crashes() {
        assert!(
            crash_hint("Exception in thread \"main\" java.lang.OutOfMemoryError: Java heap space")
                .unwrap()
                .contains("памяти")
        );
        assert!(
            crash_hint("net.fabricmc.loader.impl.FormattedException: Incompatible mods found!")
                .unwrap()
                .contains("несовместимы")
        );
        assert!(crash_hint("Game crashed for an unknown reason").is_none());
    }

    #[test]
    fn recognizes_old_forge_on_new_java() {
        let java8 = "Exception in thread \"main\" java.lang.NoSuchMethodError: \
            sun.security.util.ManifestEntryVerifier.<init>(Ljava/util/jar/Manifest;)V\n\
            \tat cpw.mods.modlauncher.SecureJarHandler.getSigners(SecureJarHandler.java:42)";
        assert!(crash_hint(java8).unwrap().contains("Обновите Forge"));
        let java17 = "Exception in thread \"main\" java.lang.NoSuchMethodError: \
            'void sun.security.util.ManifestEntryVerifier.<init>(java.util.jar.Manifest)'\n\
            \tat cpw.mods.jarhandling.impl.Jar.verifyAndGetSigners(Jar.java:110)";
        assert!(crash_hint(java17).unwrap().contains("Обновите Forge"));
    }

    #[tokio::test]
    async fn failed_exit_points_to_new_crash_report() {
        let temp = tempfile::tempdir().unwrap();
        let started = SystemTime::now() - std::time::Duration::from_secs(5);
        let reports = temp.path().join("crash-reports");
        tokio::fs::create_dir_all(&reports).await.unwrap();
        let report = reports.join("crash-2026-10-25.txt");
        tokio::fs::write(
            &report,
            "---- Minecraft Crash Report ----\nMixin apply failed\n",
        )
        .await
        .unwrap();
        let stdout = temp.path().join("stdout.log");
        let stderr = temp.path().join("stderr.log");
        tokio::fs::write(&stdout, "loading\n").await.unwrap();
        let exit = explain_failure(
            ProcessExit::finished(Some(-1), false),
            started,
            temp.path(),
            &stdout,
            &stderr,
        )
        .await;
        assert_eq!(exit.log_file.as_deref(), Some(report.as_path()));
        assert!(exit.crash_hint.unwrap().contains("Конфликт модов"));
        assert_eq!(exit.log_tail.last().unwrap(), "Mixin apply failed");
    }

    #[tokio::test]
    async fn successful_exit_is_left_alone() {
        let temp = tempfile::tempdir().unwrap();
        let exit = explain_failure(
            ProcessExit::finished(Some(0), true),
            SystemTime::now(),
            temp.path(),
            &temp.path().join("stdout.log"),
            &temp.path().join("stderr.log"),
        )
        .await;
        assert_eq!(exit, ProcessExit::finished(Some(0), true));
    }
}
