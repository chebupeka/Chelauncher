//! Fixed-length tests in disposable game directories. No user JAR or save is
//! disabled, renamed, loaded in place, or written back by the test.
use super::{
    AppState, CommandError,
    tuning::{Target, conflict, io, read_bounded, regular, write_atomic},
};
use chelauncher_core::LaunchIntent;
use chelauncher_domain::{
    Result as DomainResult,
    launch::{FrameStats, LaunchPlan},
    settings::VanillaMode,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const AGENT: &[u8] =
    include_bytes!("../../../../crates/chelauncher-minecraft/optimizer/benchmark.jar");
const CLOCK: &[u8] = include_bytes!("../../../../crates/chelauncher-minecraft/optimizer/clock.jar");

#[derive(Default)]
pub struct Session(Mutex<Option<PathBuf>>);
impl Session {
    fn dir(&self) -> Option<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn set(&self, value: Option<PathBuf>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = value;
    }
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub stats: FrameStats,
    pub java_major: u16,
    pub heap_mib: u64,
    pub startup_ms: Option<u64>,
    pub fingerprint: String,
    pub composition: String,
    pub video: super::tuning::Options,
    pub omitted: Vec<String>,
    pub render_agent: bool,
}

fn is_supported(version: &str) -> bool {
    let mut parts = version.split('.');
    matches!(
        (parts.next(), parts.next()),
        (Some("1"), Some("20" | "21")) | (Some("26"), Some(_))
    ) && version
        .split('.')
        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}
fn worlds(dir: &Path) -> DomainResult<Vec<String>> {
    let saves = dir.join("saves");
    if !saves.is_dir() {
        return Ok(vec![]);
    }
    if !regular(&fs::symlink_metadata(&saves).map_err(io)?) {
        return Err(conflict("Тест не открывает ссылки на миры."));
    }
    let mut worlds = Vec::new();
    for entry in fs::read_dir(saves).map_err(io)? {
        let e = entry.map_err(io)?;
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !regular(&fs::symlink_metadata(e.path()).map_err(io)?)
            || !e.path().join("level.dat").is_file()
        {
            continue;
        }
        worlds.push(name.to_string());
    }
    worlds.sort();
    Ok(worlds)
}

#[tauri::command]
pub async fn benchmark_worlds(
    state: State<'_, AppState>,
    target: Target,
) -> Result<Vec<String>, CommandError> {
    let _library = state.operations.access()?;
    let dir = target.directory(&state).await?;
    Ok(tokio::task::spawn_blocking(move || worlds(&dir))
        .await
        .map_err(conflict)??)
}
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub fn benchmark_status(state: State<'_, AppState>) -> &'static str {
    if let Some(dir) = state.benchmark.dir() {
        if dir.join("result.json").is_file() {
            "done"
        } else if dir.join("ready").is_file() {
            "armed"
        } else {
            "waiting"
        }
    } else {
        "preparing"
    }
}
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub fn arm_benchmark(state: State<'_, AppState>) -> Result<(), CommandError> {
    let dir = state
        .benchmark
        .dir()
        .ok_or_else(|| conflict("Дождитесь открытия окна игры."))?;
    if dir.is_dir() {
        fs::write(dir.join("ready"), b"manual").map_err(io)?;
    }
    Ok(())
}

#[derive(Default)]
struct CopyBudget {
    bytes: u64,
    count: u64,
    buffer: Vec<u8>,
}

/// Hash while copying. Excluded JARs remain part of the input fingerprint, but
/// never reach the test client. Lengths and node kinds delimit names and data.
fn copy(
    src: &Path,
    dst: Option<&Path>,
    except: &BTreeSet<String>,
    token: &CancellationToken,
    budget: &mut CopyBudget,
    depth: u32,
    hash: &mut Sha256,
) -> DomainResult<()> {
    use std::io::{Read, Write};
    if token.is_cancelled() {
        return Err(conflict("Тест отменён."));
    }
    if depth > 40 || budget.count >= 100_000 {
        return Err(conflict("Слишком много вложенных файлов для копии."));
    }
    let info = fs::symlink_metadata(src).map_err(io)?;
    if !regular(&info) || !(info.is_dir() || info.is_file()) {
        return Err(conflict(
            "Для теста нужны обычные файлы и каталоги без ссылок.",
        ));
    }
    budget.count += 1;
    let filename = src.file_name().unwrap_or_default().to_string_lossy();
    hash.update([u8::from(info.is_dir())]);
    hash.update((filename.len() as u64).to_le_bytes());
    hash.update(filename.as_bytes());
    if info.is_dir() {
        let dst = dst.ok_or_else(|| conflict("Не удалось исключить каталог вместо JAR."))?;
        fs::create_dir_all(dst).map_err(io)?;
        let mut files = fs::read_dir(src)
            .map_err(io)?
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(io)?;
        files.sort_by_key(std::fs::DirEntry::file_name);
        if depth == 0 && !except.is_empty() {
            let present = files
                .iter()
                .filter_map(|file| file.file_name().into_string().ok())
                .collect::<BTreeSet<_>>();
            if !except.is_subset(&present) {
                return Err(conflict(
                    "Часть исключённых модов уже отсутствует. Обновите список перед замером.",
                ));
            }
        }
        for f in files {
            let name = f.file_name();
            if name == "session.lock" {
                continue;
            }
            let omit = depth == 0 && except.contains(name.to_string_lossy().as_ref());
            let to = dst.join(name);
            copy(
                &f.path(),
                (!omit).then_some(to.as_path()),
                except,
                token,
                budget,
                depth + 1,
                hash,
            )?;
        }
        hash.update([2]);
    } else {
        budget.bytes = budget.bytes.saturating_add(info.len());
        if budget.bytes > 12 * 1024 * 1024 * 1024 {
            return Err(conflict(
                "Для тестовой копии нужно не более 12 ГБ. Выберите мир меньшего размера.",
            ));
        }
        hash.update(info.len().to_le_bytes());
        let mut reader = fs::File::open(src).map_err(io)?;
        let mut writer = dst.map(fs::File::create).transpose().map_err(io)?;
        if budget.buffer.is_empty() {
            budget.buffer.resize(128 * 1024, 0);
        }
        let mut written = 0;
        loop {
            if token.is_cancelled() {
                return Err(conflict("Тест отменён."));
            }
            let n = reader.read(&mut budget.buffer).map_err(io)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > info.len() {
                return Err(conflict("Файл изменился во время подготовки теста."));
            }
            hash.update(&budget.buffer[..n]);
            if let Some(output) = writer.as_mut() {
                output.write_all(&budget.buffer[..n]).map_err(io)?;
            }
        }
        if written != info.len() {
            return Err(conflict("Файл изменился во время подготовки теста."));
        }
    }
    Ok(())
}

fn prepare_copy(
    source: &Path,
    dir: &Path,
    world: Option<&str>,
    omitted: &BTreeSet<String>,
    token: &CancellationToken,
) -> DomainResult<(String, String)> {
    fs::create_dir_all(dir).map_err(io)?;
    let mut budget = CopyBudget::default();
    let mut hash = Sha256::new();
    let mut composition = Sha256::new();
    let mut options = Sha256::new();
    let none = BTreeSet::new();
    if !omitted.is_empty() && !source.join("mods").is_dir() {
        return Err(conflict("В сборке нет папки модов для сравнения."));
    }
    for name in [
        "options.txt",
        "optionsof.txt",
        "config",
        "defaultconfigs",
        "mods",
        "shaderpacks",
        "resourcepacks",
        "kubejs",
        "scripts",
    ] {
        let src = source.join(name);
        if src.try_exists().map_err(io)? {
            copy(
                &src,
                Some(&dir.join(name)),
                if name == "mods" { omitted } else { &none },
                token,
                &mut budget,
                0,
                if name == "options.txt" {
                    &mut options
                } else {
                    &mut composition
                },
            )?;
        }
    }
    if let Some(world) = world {
        if !worlds(source)?.iter().any(|w| w == world) {
            return Err(conflict("Мир не найден в выбранной сборке."));
        }
        let src = source.join("saves").join(world);
        copy(
            &src,
            Some(&dir.join("saves/Benchmark")),
            &none,
            token,
            &mut budget,
            0,
            &mut hash,
        )?;
    } else {
        hash.update(b"panorama-v1");
    }
    // Prevent onboarding screens in a fresh benchmark profile without mutating the source.
    let opt = dir.join("options.txt");
    if !opt.exists() {
        fs::write(opt, b"onboardAccessibility:false\n").map_err(io)?;
    }
    Ok((
        hex::encode(hash.finalize()),
        hex::encode(composition.finalize()),
    ))
}

fn isolate(plan: &mut LaunchPlan, root: &Path, world: bool, modern: bool) -> DomainResult<()> {
    let game = root.join("game");
    let keys = plan
        .game_args
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--gameDir")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if keys.len() != 1
        || plan
            .game_args
            .iter()
            .any(|s| s.starts_with("--quickPlay") || s.starts_with("--gameDir=") || s == "--server")
    {
        return Err(conflict("Нельзя изолировать папку этой версии для теста."));
    }
    let dir = plan
        .game_args
        .get_mut(keys[0] + 1)
        .ok_or_else(|| conflict("У игры нет папки данных."))?;
    if Path::new(&dir) != plan.working_directory {
        return Err(conflict("Неизвестный каталог запуска."));
    }
    *dir = game.to_string_lossy().into_owned();
    for arg in &mut plan.jvm_args {
        if arg.starts_with("-javaagent:")
            && !Path::new(arg[11..].split('=').next().unwrap_or("")).is_absolute()
        {
            return Err(conflict(
                "Тест недоступен с относительным путём Java-агента.",
            ));
        }
    }
    if world {
        plan.game_args
            .extend(["--quickPlaySingleplayer".into(), "Benchmark".into()]);
    }
    plan.working_directory = game;
    plan.environment.insert(
        "CHELAUNCHER_BENCH_SCENE".into(),
        if world { "world" } else { "menu" }.into(),
    );
    plan.environment.insert(
        "CHELAUNCHER_BENCH_DIR".into(),
        root.to_string_lossy().to_string(),
    );
    let jar = root.join("benchmark.jar");
    write_atomic(&jar, AGENT)?;
    write_atomic(&root.join("clock.jar"), CLOCK)?;
    let path = chelauncher_minecraft::java_agent_path(&jar, &plan.working_directory).map_err(io)?;
    plan.jvm_args.push(format!(
        "-javaagent:{}={}",
        path.display(),
        if modern { "modern" } else { "legacy" }
    ));
    Ok(())
}

#[tauri::command]
pub async fn run_benchmark(
    state: State<'_, AppState>,
    target: Target,
    profile_id: Uuid,
    world: Option<String>,
    omit: Vec<Uuid>,
    mode: VanillaMode,
) -> Result<Report, CommandError> {
    let _guard = state.operations.launch(target.id())?;
    let token = state.launch_status.begin();
    let result = run(&state, target, profile_id, world, omit, mode, &token).await;
    state.benchmark.set(None);
    state.launch_status.finish();
    result.map_err(Into::into)
}

async fn run(
    state: &AppState,
    target: Target,
    profile_id: Uuid,
    world: Option<String>,
    omit: Vec<Uuid>,
    mode: VanillaMode,
    token: &CancellationToken,
) -> DomainResult<Report> {
    let version = target.version(state).await?;
    if !is_supported(&version) {
        return Err(conflict(
            "Для теста выберите релиз 1.20.x, 1.21.x или 26.x.",
        ));
    }
    let mut excluded = BTreeSet::new();
    if let Some(id) = target.id() {
        let pack = state.instances.get(id).await?;
        for key in &omit {
            let item = pack
                .managed_mods
                .iter()
                .find(|m| m.enabled && m.id == *key)
                .ok_or_else(|| conflict("Список модов изменился."))?;
            if pack.managed_mods.iter().any(|m| {
                m.enabled && !omit.contains(&m.id) && m.required_dependencies.contains(key)
            }) {
                return Err(conflict(format!(
                    "В тесте остались моды, которым нужен {}.",
                    item.display_name
                )));
            }
            excluded.insert(item.filename.clone());
        }
    } else if !omit.is_empty() {
        return Err(conflict("Для сравнения модов выберите сборку."));
    }
    let intent = LaunchIntent::Benchmark(mode);
    let mut plan = match target {
        Target::Pack { instance_id } => {
            state
                .launch
                .prepare(instance_id, profile_id, intent, token.clone())
                .await?
        }
        Target::Quick {
            minecraft_version,
            loader_type,
        } => {
            state
                .launch
                .prepare_version(
                    minecraft_version,
                    loader_type,
                    profile_id,
                    intent,
                    token.clone(),
                )
                .await?
        }
    };
    let temp = tempfile::Builder::new()
        .prefix("benchmark-")
        .tempdir_in(&state.paths.temp)
        .map_err(io)?;
    let root = temp.path().to_path_buf();
    let src = plan.working_directory.clone();
    let dest = root.join("game");
    let cancel = token.clone();
    let scene = world.clone();
    let omitted = excluded.iter().cloned().collect();
    let (fingerprint, composition) = tokio::task::spawn_blocking(move || {
        prepare_copy(&src, &dest, scene.as_deref(), &excluded, &cancel)
    })
    .await
    .map_err(conflict)??;
    let options = read_bounded(&root.join("game/options.txt"), 1024 * 1024)?;
    let video = super::tuning::parse_video(&String::from_utf8_lossy(&options));
    isolate(
        &mut plan,
        &root,
        world.is_some(),
        version.starts_with("26."),
    )?;
    state.benchmark.set(Some(root.clone()));
    let (result, automatic) = measure_game(state, &plan, &root, world.is_some(), token).await?;
    let Measurement {
        java_major,
        heap_mib,
        startup_ms,
        stats,
    } = result;
    Ok(Report {
        stats,
        java_major,
        heap_mib,
        startup_ms: automatic.then_some(startup_ms),
        fingerprint,
        composition,
        video,
        omitted,
        render_agent: plan.vanilla.render_agent,
    })
}

async fn measure_game(
    state: &AppState,
    plan: &LaunchPlan,
    root: &Path,
    world: bool,
    token: &CancellationToken,
) -> DomainResult<(Measurement, bool)> {
    let execution = state.launch.run_plan(plan, token.clone());
    tokio::pin!(execution);
    let mut ticks = tokio::time::interval(Duration::from_secs(1));
    let log = root.join("game/logs/latest.log");
    let flag = root.join("ready");
    let mut automatic = false;
    let exit = loop {
        tokio::select! {
            result=&mut execution=>break result?,
            _=ticks.tick(),if world && !automatic=>{
                if !flag.exists() && let Ok(text)=read_log(&log).await && text.lines().any(|l|l.contains("Server thread/INFO") && (l.contains(" joined the game") || l.contains("logged in with entity id"))) {
                    automatic=fs::write(&flag,b"world").is_ok();
                }
            },
        }
    };
    if !exit.success {
        return Err(conflict(
            exit.diagnosis
                .map(|d| d.recommendation)
                .or(exit.crash_hint)
                .unwrap_or_else(|| {
                    "Игра завершилась с ошибкой. Проверьте зависимости группы модов.".into()
                }),
        ));
    }
    let bytes=read_bounded(&root.join("result.json"),2048).map_err(|_| {
        conflict("Замер не завершён. Оставьте окно игры активным 75 секунд после начала. Для 1.20–1.21 нужен OpenGL.")
    })?;
    Ok((measurement(&bytes)?, automatic))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Measurement {
    java_major: u16,
    heap_mib: u64,
    startup_ms: u64,
    #[serde(flatten)]
    stats: FrameStats,
}
fn measurement(bytes: &[u8]) -> DomainResult<Measurement> {
    let report: Measurement = serde_json::from_slice(bytes).map_err(conflict)?;
    let stats = &report.stats;
    if report.java_major < 17
        || report.heap_mib == 0
        || !(60_000..=65_000).contains(&stats.duration_ms)
        || stats.frame_count < 30
        || stats.p95_ms <= 0.0
        || stats.p99_ms < stats.p95_ms
        || stats.p99_ms > 1_000.0
        || stats.over50_ms > stats.frame_count
        || stats.over100_ms > stats.over50_ms
        || stats.average_fps <= 0.0
    {
        return Err(conflict("Некорректный результат теста."));
    }
    // The agent rounds FPS to hundredths and truncates elapsed milliseconds.
    let exact = |n| {
        u32::try_from(n)
            .map(f64::from)
            .map_err(|_| conflict("Показатель замера выходит за допустимые пределы."))
    };
    let rate = exact(stats.frame_count)? * 1000.0 / exact(stats.duration_ms)?;
    if (rate - stats.average_fps).abs() > 0.01 + rate / 60000.0 {
        return Err(conflict(
            "Частота кадров не соответствует длительности замера.",
        ));
    }
    Ok(report)
}

async fn read_log(path: &Path) -> std::io::Result<String> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let mut file = tokio::fs::File::open(path).await?;
    let len = file.metadata().await?.len();
    file.seek(std::io::SeekFrom::Start(len.saturating_sub(65536)))
        .await?;
    let mut data = Vec::new();
    file.take(65536).read_to_end(&mut data).await?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_consistent_measurements_are_accepted() {
        let data = serde_json::json!({
            "javaMajor": 21,"heapMib":3584,"startupMs":14490,
            "frameCount":3600,"durationMs":60000,"averageFps":60.0,"p95Ms":18.0,
            "p99Ms":25.0,"over50Ms":9,"over100Ms":4
        });
        let saved = measurement(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(
            (saved.java_major, saved.heap_mib, saved.stats.frame_count),
            (21, 3584, 3600)
        );
        for (k, v) in [
            ("durationMs", 15000),
            ("averageFps", 77),
            ("over100Ms", 12),
            ("heapMib", 0),
            ("p95Ms", 30),
        ] {
            let mut bad = data.clone();
            bad[k] = v.into();
            assert!(measurement(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
    }
    #[test]
    fn no_original_mutations() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("game");
        fs::create_dir_all(src.join("saves/A")).unwrap();
        fs::create_dir_all(src.join("mods")).unwrap();
        fs::write(src.join("saves/A/level.dat"), b"original").unwrap();
        fs::write(src.join("mods/one.jar"), b"one").unwrap();
        let copy = t.path().join("copy");
        let token = CancellationToken::new();
        let hash = prepare_copy(
            &src,
            &copy,
            Some("A"),
            &BTreeSet::from(["one.jar".into()]),
            &token,
        )
        .unwrap();
        assert!(
            prepare_copy(
                &src,
                &t.path().join("missing"),
                Some("A"),
                &BTreeSet::from(["old-name.jar".into()]),
                &token
            )
            .is_err()
        );
        assert!(!copy.join("mods/one.jar").exists());
        assert!(src.join("mods/one.jar").exists());
        fs::write(copy.join("saves/Benchmark/level.dat"), b"changed").unwrap();
        assert_eq!(
            fs::read(src.join("saves/A/level.dat")).unwrap(),
            b"original"
        );
        assert_eq!(
            hash,
            prepare_copy(
                &src,
                &t.path().join("again"),
                Some("A"),
                &BTreeSet::new(),
                &token
            )
            .unwrap()
        );
        fs::write(src.join("mods/one.jar"), b"two").unwrap();
        let other = prepare_copy(
            &src,
            &t.path().join("different"),
            Some("A"),
            &BTreeSet::new(),
            &token,
        )
        .unwrap();
        assert_eq!(other.0, hash.0);
        assert_ne!(other.1, hash.1);
        assert!(prepare_copy(&src, &copy, Some("../game"), &BTreeSet::new(), &token).is_err());
    }
}
