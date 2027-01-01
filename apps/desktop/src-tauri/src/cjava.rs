//! Optional, per-target companion. A normal launch never depends on successful
//! monitoring. No world, client jar or options.txt is patched on disk.
mod analysis;
#[cfg(test)]
mod tests;

use crate::{
    AppState, CommandError,
    library_fs::directory,
    tuning::{Target, conflict, io, read_bounded, write_atomic},
};
use analysis::Recorded;
use chelauncher_domain::{
    Result as CoreResult,
    launch::{LaunchPlan, ProcessExit},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tauri::State;
use tokio_util::sync::CancellationToken;

const AGENT: &[u8] =
    include_bytes!("../../../../crates/chelauncher-minecraft/optimizer/cjava-live.jar");
const LIVE: &[u8] =
    include_bytes!("../../../../crates/chelauncher-minecraft/optimizer/cjava-runtime.jar");
#[cfg(windows)]
const DISPLAY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/CJAVA-Display.exe"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Feature {
    Active,
    AutoTune,
    Adaptive,
    Battery,
    Minimized,
    Warnings,
    Overlay,
    Mods,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Options {
    features: BTreeSet<Feature>,
    goal: u16,
    cpu_limit: u8,
    gpu_limit: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            features: BTreeSet::from([
                Feature::AutoTune,
                Feature::Adaptive,
                Feature::Battery,
                Feature::Minimized,
                Feature::Warnings,
                Feature::Mods,
            ]),
            goal: 60,
            cpu_limit: 95,
            gpu_limit: 88,
        }
    }
}
impl Options {
    fn enabled(&self, option: Feature) -> bool {
        self.features.contains(&option)
    }
    fn validate(&self) -> CoreResult<()> {
        if !matches!(self.goal, 60 | 120 | 144 | 240)
            || !(65..=105).contains(&self.cpu_limit)
            || !(60..=100).contains(&self.gpu_limit)
        {
            return Err(conflict("Проверьте цель по FPS и пороги температуры."));
        }
        Ok(())
    }
}

fn supported(version: &str) -> bool {
    include_str!("../../../../mods/vanilla-optimizer/profiles.txt")
        .lines()
        .filter_map(|row| row.strip_prefix("game "))
        .any(|line| {
            let mut fields = line.split_whitespace();
            fields.next() == Some(version) && matches!(fields.next(), Some("17" | "21" | "25"))
        })
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Profile {
    options: Options,
    history: Vec<Recorded>,
    warning: Option<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    supported: bool,
    configured: bool,
    #[serde(flatten)]
    profile: Profile,
}

fn path(root: &Path, target: &Target, create: bool) -> CoreResult<PathBuf> {
    let home = root.join("cjava");
    directory(root, &home, create)?;
    let key = match target {
        Target::Pack { instance_id } => instance_id.to_string(),
        Target::Quick {
            minecraft_version,
            loader_type,
        } => {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(format!(
                "{loader_type:?}/{minecraft_version}"
            )))
        }
    };
    Ok(home.join(format!("{key}.json")))
}
fn load(file: &Path) -> CoreResult<Profile> {
    if !file.try_exists().map_err(io)? {
        return Ok(Profile::default());
    }
    let mut profile: Profile = serde_json::from_slice(&read_bounded(file, 512 * 1024)?)
        .map_err(|_| conflict("Не удалось прочитать замеры CJAVA."))?;
    profile.options.validate()?;
    profile.history.truncate(8);
    Ok(profile)
}
fn save(file: &Path, profile: &Profile) -> CoreResult<()> {
    write_atomic(file, &serde_json::to_vec(profile).map_err(conflict)?)
}

#[tauri::command]
pub(crate) async fn cjava_profile(
    state: State<'_, AppState>,
    target: Target,
    options: Option<Options>,
    clear: Option<bool>,
) -> Result<View, CommandError> {
    let _guard = state.operations.launch(target.id())?;
    if state.maintenance.busy() {
        return Err(conflict("Дождитесь переноса данных.").into());
    }
    let version = target.version(&state).await?;
    let available = supported(&version);
    let edit = options.is_some() || clear == Some(true);
    let file = path(&state.paths.root, &target, edit)?;
    let mut profile = load(&file)?;
    if let Some(new) = options {
        new.validate()?;
        if !available && new.enabled(Feature::Active) {
            return Err(conflict("Для этой версии модуль пока недоступен.").into());
        }
        profile.options = new;
    }
    if clear == Some(true) {
        profile.history.clear();
        profile.warning = None;
    }
    if edit {
        save(&file, &profile)?;
    }
    Ok(View {
        supported: available,
        configured: file.is_file(),
        profile,
    })
}

pub(super) struct Session {
    scratch: tempfile::TempDir,
    state: Profile,
    file: PathBuf,
    stamp: String,
    stop: CancellationToken,
    monitor: tokio::task::JoinHandle<()>,
}

pub(super) async fn begin(
    app: &AppState,
    target: &Target,
    plan: &mut LaunchPlan,
) -> Option<Session> {
    let file = path(&app.paths.root, target, false).ok()?;
    let mut profile = load(&file).ok()?;
    if !profile.options.enabled(Feature::Active) {
        return None;
    }
    let (version, loader) = match target {
        Target::Pack { instance_id } => {
            let pack = app.instances.get(*instance_id).await.ok()?;
            (pack.minecraft_version, pack.loader)
        }
        Target::Quick {
            minecraft_version,
            loader_type,
        } => (
            minecraft_version.clone(),
            chelauncher_domain::instance::LoaderSpec {
                loader_type: *loader_type,
                version: None,
            },
        ),
    };
    if !supported(&version) {
        return None;
    }
    let prepared = prepare(app, plan, &version, &format!("{loader:?}"), &profile);
    let Ok((scratch, stamp)) = prepared else {
        profile.warning =
            Some("Не удалось подключить измерения. Игра продолжит работу без них.".into());
        let _ = save(&file, &profile);
        return None;
    };
    let stop = CancellationToken::new();
    let monitor = tokio::spawn(watch(
        app.game_pid.clone(),
        scratch.path().to_owned(),
        profile.options.clone(),
        stop.clone(),
    ));
    Some(Session {
        scratch,
        state: profile,
        file,
        stamp,
        stop,
        monitor,
    })
}

fn prepare(
    app: &AppState,
    plan: &mut LaunchPlan,
    version: &str,
    loader: &str,
    profile: &Profile,
) -> CoreResult<(tempfile::TempDir, String)> {
    let (stamp, limit, vsync) = analysis::context(plan, version, loader)?;
    let options = &profile.options;
    let start = analysis::initial(&profile.history, &stamp, options);
    directory(&app.paths.root, &app.paths.temp, true)?;
    let scratch = tempfile::Builder::new()
        .prefix("cjava-")
        .tempdir_in(&app.paths.temp)
        .map_err(io)?;
    let dir = scratch.path();
    let jar = dir.join("cjava-live.jar");
    write_atomic(&jar, AGENT)?;
    write_atomic(&dir.join("cjava-runtime.jar"), LIVE)?;
    #[cfg(windows)]
    write_atomic(&dir.join("CJAVA-Display.exe"), DISPLAY)?;
    let agent =
        chelauncher_minecraft::java_agent_path(&jar, &plan.working_directory).map_err(io)?;
    let flag = |name| u16::from(options.enabled(name));
    let settings = [
        options.goal,
        limit,
        start,
        flag(Feature::Adaptive),
        flag(Feature::Battery),
        flag(Feature::Minimized),
        u16::from(vsync),
    ];
    let settings = settings
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    plan.environment.insert(
        "CHELAUNCHER_CJAVA_DIR".into(),
        dir.to_string_lossy().to_string(),
    );
    plan.environment
        .insert("CHELAUNCHER_CJAVA_OPTIONS".into(), settings);
    plan.environment.insert(
        "CHELAUNCHER_CJAVA_MODS".into(),
        flag(Feature::Mods).to_string(),
    );
    plan.jvm_args
        .push(format!("-javaagent:{}={version}", agent.display()));
    Ok((scratch, stamp))
}

#[cfg(windows)]
async fn watch(pid: Arc<AtomicU32>, dir: PathBuf, options: Options, stop: CancellationToken) {
    use std::process::Stdio;
    let game = loop {
        let value = pid.load(Ordering::Acquire);
        if value > 0 {
            break value;
        }
        tokio::select! {()=stop.cancelled()=>return,()=tokio::time::sleep(Duration::from_millis(100))=>{}}
    };
    let mode = 4
        | u32::from(options.enabled(Feature::Overlay))
        | u32::from(options.enabled(Feature::Warnings)) << 1;
    let Ok(mut child) = tokio::process::Command::new(dir.join("CJAVA-Display.exe"))
        .env("CHELAUNCHER_CJAVA_DIR", &dir)
        .current_dir(&dir)
        .args(
            [
                game,
                std::process::id(),
                mode,
                u32::from(options.cpu_limit),
                u32::from(options.gpu_limit),
            ]
            .map(|n| n.to_string()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .kill_on_drop(true)
        .spawn()
    else {
        return;
    };
    tokio::select! {
       _=child.wait()=>{},
       ()=stop.cancelled()=>{
           if tokio::time::timeout(Duration::from_millis(900),child.wait()).await.is_err(){let _=child.kill().await;}
       }
    }
}
#[cfg(not(windows))]
async fn watch(_: Arc<AtomicU32>, _: PathBuf, _: Options, _: CancellationToken) {}

impl Session {
    pub(super) async fn finish(mut self, exit: Option<&mut ProcessExit>) {
        self.stop.cancel();
        let _ = self.monitor.await;
        let profile = &mut self.state;
        match analysis::report(
            self.scratch.path(),
            &profile.history,
            &profile.options,
            self.stamp,
            exit.as_ref().is_some_and(|e| e.success),
        ) {
            Ok(report) => {
                if let Some(out) = exit
                    && out.success
                    && out.frame_stats.is_none()
                {
                    out.frame_stats = report.metrics.stats();
                }
                profile.warning = None;
                profile.history.insert(0, report);
                profile.history.truncate(8);
            }
            Err(_) => profile.warning = Some("В этот раз не удалось получить полный замер.".into()),
        }
        let _ = save(&self.file, profile);
    }
}
