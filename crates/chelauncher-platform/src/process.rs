use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use async_trait::async_trait;
use chelauncher_core::ProcessRunner;
use chelauncher_domain::{
    DomainError, Result,
    launch::{FrameStats, LaunchPlan, ProcessExit},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
};
use tokio_util::sync::CancellationToken;

mod boot;
pub use boot::{ClientBoot, ClientPhase};

const MAX_LOG_BYTES: u64 = 32 * 1024 * 1024;
const RETAINED_LOGS: u8 = 4;
const TRUNCATION_MARKER: &[u8] = b"\n[Chelauncher: log size limit reached]\n";

#[derive(Debug, Clone)]
pub struct TokioProcessRunner {
    logs_root: PathBuf,
    process_id: Arc<AtomicU32>,
    boot: Arc<ClientBoot>,
}

impl TokioProcessRunner {
    pub fn new(logs_root: PathBuf) -> Self {
        Self {
            logs_root,
            process_id: Arc::default(),
            boot: Arc::default(),
        }
    }

    pub fn process_id(&self) -> Arc<AtomicU32> {
        self.process_id.clone()
    }

    pub fn client_boot(&self) -> Arc<ClientBoot> {
        self.boot.clone()
    }

    async fn prepare_logs(&self, plan: &LaunchPlan) -> Result<(PathBuf, PathBuf)> {
        let instance_name = plan
            .working_directory
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_else(|| std::ffi::OsStr::new("unknown-instance"));
        let directory = self.logs_root.join("minecraft").join(instance_name);
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(io_error)?;
        let stdout = directory.join("stdout.log");
        let stderr = directory.join("stderr.log");
        rotate(&stdout).await?;
        rotate(&stderr).await?;
        Ok((stdout, stderr))
    }
}

struct RunningGame<'a>(&'a AtomicU32);
impl Drop for RunningGame<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}

#[async_trait]
impl ProcessRunner for TokioProcessRunner {
    async fn run(&self, plan: &LaunchPlan, cancellation: CancellationToken) -> Result<ProcessExit> {
        plan.validate()?;
        let (stdout_path, stderr_path) = self.prepare_logs(plan).await?;
        let started = std::time::SystemTime::now();
        let mut command = Command::new(&plan.java_executable);
        command.args(&plan.jvm_args);
        let sample = plan.vanilla.measure_frames().then(|| {
            let path = stdout_path.with_file_name(format!("frames-{}.json", uuid::Uuid::new_v4()));
            // An environment value also preserves non-ANSI Windows profile names.
            command
                .arg("-Dchelauncher.frames=true")
                .env("CHELAUNCHER_FRAME_FILE", &path);
            path
        });
        command
            .arg("-cp")
            .arg(plan.classpath_argument())
            .arg(&plan.main_class)
            .args(&plan.game_args)
            .envs(&plan.environment)
            .current_dir(&plan.working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = command
            .spawn()
            .map_err(|error| DomainError::Io(format!("failed to start Java: {error}")))?;
        self.boot.reset();
        self.process_id
            .store(child.id().unwrap_or(0), Ordering::Release);
        let _running = RunningGame(&self.process_id);
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DomainError::Internal("Minecraft stdout pipe is missing".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| DomainError::Internal("Minecraft stderr pipe is missing".into()))?;
        let stdout_task = tokio::spawn(capture_output(
            stdout,
            stdout_path.clone(),
            MAX_LOG_BYTES,
            self.boot.clone(),
        ));
        let stderr_task = tokio::spawn(capture_output(
            stderr,
            stderr_path.clone(),
            MAX_LOG_BYTES,
            self.boot.clone(),
        ));

        let outcome = tokio::select! {
            () = cancellation.cancelled() => {
                child.kill().await.map_err(io_error)?;
                None
            }
            status = child.wait() => Some(status.map_err(io_error)?),
        };
        join_capture(stdout_task).await?;
        join_capture(stderr_task).await?;

        let frame_stats = if let Some(path) = sample {
            let stats = read_frame_stats(&path).await;
            let _ = tokio::fs::remove_file(path).await;
            stats
        } else {
            None
        };
        let Some(status) = outcome else {
            return Err(DomainError::Conflict("launch cancelled".into()));
        };
        Ok(crate::crash::explain_failure(
            ProcessExit {
                vanilla: plan.vanilla,
                frame_stats,
                ..ProcessExit::finished(status.code(), status.success())
            },
            started,
            &plan.working_directory,
            &stdout_path,
            &stderr_path,
        )
        .await)
    }
}

// A failed, cancelled or too-short session must never reuse an earlier result.
async fn read_frame_stats(path: &Path) -> Option<FrameStats> {
    let metadata = tokio::fs::symlink_metadata(path).await.ok()?;
    if !metadata.is_file() || metadata.len() > 2048 {
        return None;
    }
    let file = tokio::fs::File::open(path).await.ok()?;
    let mut bytes = Vec::new();
    file.take(2049).read_to_end(&mut bytes).await.ok()?;
    if bytes.len() > 2048 {
        return None;
    }
    let stats: FrameStats = serde_json::from_slice(&bytes).ok()?;
    (stats.frame_count >= 30
        && stats.duration_ms >= 5000
        && (0.0..=1_000_000.0).contains(&stats.average_fps)
        && (0.0..=1000.0).contains(&stats.p95_ms)
        && (stats.p95_ms..=1000.0).contains(&stats.p99_ms)
        && stats.over100_ms <= stats.over50_ms
        && stats.over50_ms <= stats.frame_count)
        .then_some(stats)
}

async fn join_capture(task: tokio::task::JoinHandle<Result<()>>) -> Result<()> {
    task.await
        .map_err(|error| DomainError::Internal(format!("log capture task failed: {error}")))?
}

async fn capture_output<R>(
    mut source: R,
    destination: PathBuf,
    limit: u64,
    boot: Arc<ClientBoot>,
) -> Result<()>
where
    R: AsyncRead + Unpin,
{
    let mut file = tokio::fs::File::create(&destination)
        .await
        .map_err(io_error)?;
    let data_limit = limit.saturating_sub(TRUNCATION_MARKER.len() as u64);
    let mut written = 0_u64;
    let mut truncated = false;
    let mut buffer = vec![0_u8; 16 * 1024];
    let mut observer = boot::Observer::default();
    loop {
        let read = source.read(&mut buffer).await.map_err(io_error)?;
        if read == 0 {
            break;
        }
        observer.observe(&boot, &buffer[..read]);
        if written < data_limit {
            let writable = usize::try_from((data_limit - written).min(read as u64))
                .map_err(|error| DomainError::Internal(error.to_string()))?;
            file.write_all(&buffer[..writable])
                .await
                .map_err(io_error)?;
            written += writable as u64;
            truncated |= writable < read;
        } else {
            truncated = true;
        }
    }
    if truncated {
        file.write_all(TRUNCATION_MARKER).await.map_err(io_error)?;
    }
    file.flush().await.map_err(io_error)
}

async fn rotate(base: &Path) -> Result<()> {
    for index in (1..=RETAINED_LOGS).rev() {
        let source = if index == 1 {
            base.to_path_buf()
        } else {
            numbered_log(base, index - 1)
        };
        let destination = numbered_log(base, index);
        if tokio::fs::try_exists(&destination)
            .await
            .map_err(io_error)?
        {
            tokio::fs::remove_file(&destination)
                .await
                .map_err(io_error)?;
        }
        if tokio::fs::try_exists(&source).await.map_err(io_error)? {
            tokio::fs::rename(source, destination)
                .await
                .map_err(io_error)?;
        }
    }
    Ok(())
}

fn numbered_log(base: &Path, index: u8) -> PathBuf {
    let name = base.file_name().unwrap_or_default().to_string_lossy();
    base.with_file_name(format!("{name}.{index}"))
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use tokio::io::AsyncWriteExt;

    use super::*;

    #[tokio::test]
    async fn frame_stats_are_optional_bounded_and_validate_the_sample() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("stats.json");
        assert!(read_frame_stats(&path).await.is_none());
        let valid = r#"{"frameCount":1200,"durationMs":10000,"averageFps":120.0,
            "p95Ms":9.2,"p99Ms":15.5,"over50Ms":4,"over100Ms":1}"#;
        tokio::fs::write(&path, valid).await.unwrap();
        assert_eq!(read_frame_stats(&path).await.unwrap().over100_ms, 1);
        for invalid in [
            valid.replace("15.5", "1.5"),
            valid.replace("10000", "100"),
            valid.replace("1200", "12"),
            valid.replace("Ms\":4", "Ms\":0"),
            format!("{valid}{}", " ".repeat(2048)),
            "incomplete".into(),
        ] {
            tokio::fs::write(&path, invalid).await.unwrap();
            assert!(read_frame_stats(&path).await.is_none());
        }
    }

    #[tokio::test]
    async fn captured_output_is_bounded_and_marked() {
        let temp = TempDir::new().unwrap();
        let destination = temp.path().join("stdout.log");
        let (mut writer, reader) = tokio::io::duplex(128);
        let write = tokio::spawn(async move {
            writer.write_all(&[b'x'; 100]).await.unwrap();
        });
        capture_output(reader, destination.clone(), 64, Arc::default())
            .await
            .unwrap();
        write.await.unwrap();

        let content = tokio::fs::read(destination).await.unwrap();
        assert_eq!(content.len(), 64);
        assert!(content.ends_with(TRUNCATION_MARKER));
    }

    #[tokio::test]
    async fn rotation_retains_previous_launch() {
        let temp = TempDir::new().unwrap();
        let base = temp.path().join("stdout.log");
        tokio::fs::write(&base, b"previous").await.unwrap();
        rotate(&base).await.unwrap();

        assert!(!tokio::fs::try_exists(&base).await.unwrap());
        assert_eq!(
            tokio::fs::read(numbered_log(&base, 1)).await.unwrap(),
            b"previous"
        );
    }
}
