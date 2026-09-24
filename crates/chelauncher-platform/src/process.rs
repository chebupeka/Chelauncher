use async_trait::async_trait;
use chelauncher_core::ProcessRunner;
use chelauncher_domain::{
    DomainError, Result,
    launch::{LaunchPlan, ProcessExit},
};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Default, Clone, Copy)]
pub struct TokioProcessRunner;

#[async_trait]
impl ProcessRunner for TokioProcessRunner {
    async fn run(&self, plan: &LaunchPlan, cancellation: CancellationToken) -> Result<ProcessExit> {
        plan.validate()?;
        let mut command = Command::new(&plan.java_executable);
        command
            .args(&plan.jvm_args)
            .arg("-cp")
            .arg(plan.classpath_argument())
            .arg(&plan.main_class)
            .args(&plan.game_args)
            .envs(&plan.environment)
            .current_dir(&plan.working_directory)
            .kill_on_drop(true);

        let mut child = command
            .spawn()
            .map_err(|error| DomainError::Io(format!("failed to start Java: {error}")))?;
        let status = tokio::select! {
            () = cancellation.cancelled() => {
                child.kill().await.map_err(|error| DomainError::Io(error.to_string()))?;
                return Err(DomainError::Conflict("launch cancelled".into()));
            }
            status = child.wait() => status.map_err(|error| DomainError::Io(error.to_string()))?,
        };
        Ok(ProcessExit {
            code: status.code(),
            success: status.success(),
        })
    }
}
