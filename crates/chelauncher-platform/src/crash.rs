mod diagnose;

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
        &[
            "There is not enough space on the disk",
            "No space left on device",
            "Недостаточно места на диске",
        ],
        "На диске закончилось место. Проверьте свободное место в папке игры и временной папке Windows.",
    ),
    (
        &[
            "unable to create native thread",
            "unable to create new native thread",
            "os::commit_memory",
            "There is insufficient memory for the Java Runtime Environment",
        ],
        "Системе не хватает памяти вне кучи Java. Закройте другие программы и оставьте больше памяти Windows, уменьшив лимит игры.",
    ),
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
    let report = newest_crash_report(&working_directory.join("crash-reports"), started).await;
    let latest = working_directory.join("logs/latest.log");
    let mut logs = Vec::new();
    if let Some(path) = report.as_deref() {
        // Large mod lists and environment information can push the actual exception
        // out of the tail. Keep both ends, but never read a whole oversized report.
        let mut data = read_head_if_large(path).await;
        data.push_str(&read_tail(path).await);
        logs.push((path, data));
    }
    for path in [stderr, stdout] {
        logs.push((path, read_tail(path).await));
    }
    if fresh_log(&latest, started).await.is_some() {
        logs.push((latest.as_path(), read_tail(&latest).await));
    }
    let output = logs
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let diagnosis = diagnose::mod_problem(&output);
    let hint = crash_hint(&output);
    // Open the file that actually contains the evidence when possible.
    let relevant = logs
        .iter()
        .find(|(_, text)| {
            diagnosis
                .as_ref()
                .is_some_and(|d| text.contains(&d.evidence))
        })
        .or_else(|| {
            logs.iter()
                .find(|(_, text)| hint.is_some() && crash_hint(text) == hint)
        })
        .or_else(|| logs.iter().find(|(_, text)| !text.trim().is_empty()));
    let (path, tail) = relevant.map_or((stdout, ""), |(p, t)| (*p, t.as_str()));
    let mut lines: Vec<String> = tail
        .lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(TAIL_LINES)
        .map(|line| line.chars().take(4096).collect())
        .collect();
    lines.reverse();
    ProcessExit {
        diagnosis,
        crash_hint: hint,
        log_file: Some(path.to_path_buf()),
        log_tail: lines,
        ..exit
    }
}

async fn fresh_log(path: &Path, started: SystemTime) -> Option<SystemTime> {
    let info = tokio::fs::symlink_metadata(path).await.ok()?;
    if !info.is_file() || info.is_symlink() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    let modified = info.modified().ok()?;
    (modified >= started).then_some(modified)
}

async fn newest_crash_report(directory: &Path, started: SystemTime) -> Option<PathBuf> {
    let mut entries = tokio::fs::read_dir(directory).await.ok()?;
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().is_none_or(|x| x != "txt" && x != "log") {
            continue;
        }
        if let Some(modified) = fresh_log(&path, started).await
            && newest.as_ref().is_none_or(|(time, _)| modified > *time)
        {
            newest = Some((modified, path));
        }
    }
    newest.map(|(_, path)| path)
}

async fn read_head_if_large(path: &Path) -> String {
    use tokio::io::AsyncReadExt;
    let Ok(file) = tokio::fs::File::open(path).await else {
        return String::new();
    };
    let length = file.metadata().await.map_or(0, |m| m.len());
    let prefix = length.saturating_sub(SCANNED_BYTES).min(96 * 1024);
    if prefix == 0 {
        return String::new();
    }
    let mut buf = Vec::new();
    if file.take(prefix).read_to_end(&mut buf).await.is_err() {
        return String::new();
    }
    if prefix + SCANNED_BYTES < length {
        // Keep only intact log lines at the boundary.
        buf.truncate(buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
    }
    String::from_utf8_lossy(&buf).into_owned()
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
    if file
        .take(SCANNED_BYTES)
        .read_to_end(&mut bytes)
        .await
        .is_err()
    {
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
    async fn fresh_game_log_supplies_evidence_but_old_one_is_ignored() {
        let temp = tempfile::tempdir().unwrap();
        let latest = temp.path().join("logs/latest.log");
        let stdout = temp.path().join("stdout.log");
        let stderr = temp.path().join("stderr.log");
        std::fs::create_dir(latest.parent().unwrap()).unwrap();
        std::fs::write(&stdout, "loading\n").unwrap();
        std::fs::write(&stderr, "unrelated JVM warning\n").unwrap();
        std::fs::write(
            &latest,
            "Mixin apply failed test.mixins.json:Foo from mod fast_map -> foo\n",
        )
        .unwrap();
        let modified = std::fs::metadata(&latest).unwrap().modified().unwrap();
        let failed = || ProcessExit::finished(Some(1), false);
        let fresh = explain_failure(failed(), modified, temp.path(), &stdout, &stderr).await;
        assert_eq!(fresh.diagnosis.unwrap().mod_id, "fast_map");
        assert_eq!(fresh.log_file.as_deref(), Some(latest.as_path()));
        let older = explain_failure(
            failed(),
            modified + std::time::Duration::from_secs(5),
            temp.path(),
            &stdout,
            &stderr,
        )
        .await;
        assert!(older.diagnosis.is_none());
        assert_eq!(older.log_file.as_deref(), Some(stderr.as_path()));
    }

    #[tokio::test]
    async fn huge_mod_list_does_not_hide_crash_report_head() {
        let temp = tempfile::tempdir().unwrap();
        let reports = temp.path().join("crash-reports");
        std::fs::create_dir_all(&reports).unwrap();
        let report = reports.join("crash.txt");
        std::fs::write(
            &report,
            format!(
                "Failure message: Example (example) has failed to load correctly\n{}last\n",
                "a list entry\n".repeat(35_000)
            ),
        )
        .unwrap();
        std::fs::write(reports.join("not-a-report.bin"), "OutOfMemoryError").unwrap();
        let exit = explain_failure(
            ProcessExit::finished(Some(1), false),
            SystemTime::UNIX_EPOCH,
            temp.path(),
            &temp.path().join("stdout.log"),
            &temp.path().join("stderr.log"),
        )
        .await;
        assert_eq!(exit.diagnosis.unwrap().mod_id, "example");
        assert_eq!(exit.log_tail.len(), TAIL_LINES);
        assert_eq!(exit.log_tail.last().unwrap(), "last");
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
