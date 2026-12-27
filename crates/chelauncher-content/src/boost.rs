//! FPS boost: the optimization set from Miha1ych's video "ВАМ ВРАЛИ ОБ ОПТИМИЗАЦИИ МАЙНКРАФТ"
//! (the curated list published with it), installed in one click and checked per loader and version.

use std::collections::HashMap;

use chelauncher_domain::{
    DomainError, Result,
    content::{ContentDependency, ContentFile, DependencyRelation, ReleaseChannel},
    instance::{InstalledMod, InstanceManifest, LoaderType, normalized_project_name},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    ALREADY_INSTALLED, CurseForgeInstaller, ENGINE_CONFLICT, ModRequest, NO_BUILD, check_cancelled,
    installed_record,
    mod_metadata::{InstalledJar, Relation},
};
use crate::{
    planner::project_name_key,
    sources::{ContentSources, FileTarget, fits},
};

/// One position of the set: alternative Modrinth projects, the first one built for the instance wins.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoostMod {
    pub id: &'static str,
    pub name: &'static str,
    /// Also used by the dialog's batch availability lookup.
    pub slugs: &'static [&'static str],
    pub note: &'static str,
    /// Mods its jar needs although its Modrinth versions do not list them.
    #[serde(skip)]
    pub requires: &'static [BoostMod],
    /// The render core whose exact builds its jar accepts: the file must be made for the installed one.
    pub core_build: Option<&'static str>,
    /// Crashes or breaks the picture under `VulkanMod`: its incompatible-mods list and their own
    /// `breaks`, which the sites do not repeat.
    pub vulkan_incompatible: bool,
}

const fn boost(
    id: &'static str,
    name: &'static str,
    slugs: &'static [&'static str],
    note: &'static str,
) -> BoostMod {
    BoostMod {
        id,
        name,
        slugs,
        note,
        requires: &[],
        core_build: None,
        vulkan_incompatible: false,
    }
}

impl BoostMod {
    const fn requiring(self, requires: &'static [BoostMod]) -> Self {
        Self { requires, ..self }
    }

    const fn for_core_build(self, core: &'static str) -> Self {
        Self {
            core_build: Some(core),
            ..self
        }
    }

    const fn incompatible_with_vulkan(self) -> Self {
        Self {
            vulkan_incompatible: true,
            ..self
        }
    }
}

const SODIUM: BoostMod = boost(
    "sodium",
    "Sodium",
    &["sodium"],
    "Ускоряет отрисовку мира. Особенно полезен при большой дальности прорисовки.",
);
const EMBEDDIUM: BoostMod = boost(
    "embeddium",
    "Embeddium",
    &["embeddium"],
    "Ускоряет отрисовку мира на Forge и NeoForge.",
);
const RUBIDIUM: BoostMod = boost(
    "rubidium",
    "Rubidium",
    &["rubidium"],
    "Старый порт Sodium для Forge — если Embeddium под версию нет.",
);
const VULKANMOD: BoostMod = boost(
    "vulkanmod",
    "VulkanMod",
    &["vulkanmod", "vulkanmodneoforge", "vulkanmod-reforged"],
    "Требует поддержки Vulkan 1.2. Несовместим с Sodium и шейдерами Iris.",
);

/// Sodium and its ports are mutually exclusive. Their add-ons are not interchangeable.
const SODIUM_FAMILY: &[&str] = &["Sodium", "Embeddium", "Rubidium"];
/// `VulkanMod` and its `NeoForge` ports, which all count as `VulkanMod`.
const VULKAN_FAMILY: &[&str] = &["VulkanMod", "VulkanModNeoForge", "VulkanMod Reforged"];
/// Modrinth projects of the cores; titles on the site may change, ids do not.
const ENGINE_PROJECTS: &[(&str, &str)] = &[
    ("AANobbMI", "Sodium"),
    ("sk9rgfiA", "Embeddium"),
    ("4ZqxOvjD", "Rubidium"),
    ("JYQhtZtO", "VulkanMod"),
    ("KUUY100B", "VulkanMod"),
    ("4e6muK07", "VulkanMod"),
];
/// The mod id `VulkanMod` has in its jar, as other jars name it in `breaks`.
const VULKANMOD_ID: &str = "vulkanmod";

/// Which render core the player wants; cores are exclusive, two in one instance crash the game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RenderEngine {
    /// Sodium or its port for the loader.
    #[default]
    Auto,
    Vulkan,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoostOptions {
    #[serde(default)]
    pub engine: RenderEngine,
    /// Ids from `BOOST_EXTRAS` the player ticked.
    #[serde(default)]
    pub extras: Vec<String>,
}

/// Render cores tried in order for a loader; only the first one available is installed.
pub fn render_engines(loader: LoaderType, engine: RenderEngine) -> &'static [BoostMod] {
    match (engine, loader) {
        // Neither VulkanMod nor its ports are built for Forge.
        (_, LoaderType::Vanilla) | (RenderEngine::Vulkan, LoaderType::Forge) => &[],
        (RenderEngine::Vulkan, _) => &[VULKANMOD],
        (RenderEngine::Auto, LoaderType::Fabric | LoaderType::Quilt) => &[SODIUM],
        (RenderEngine::Auto, LoaderType::NeoForge) => &[SODIUM, EMBEDDIUM, RUBIDIUM],
        (RenderEngine::Auto, LoaderType::Forge) => &[EMBEDDIUM, RUBIDIUM],
    }
}

/// Recommended mods of the set; ones without a build for the version are simply skipped.
pub const BOOST_MODS: &[BoostMod] = &[
    boost(
        "lithium",
        "Lithium",
        &["lithium"],
        "Ускоряет расчёты мира, в том числе поведение мобов.",
    ),
    boost(
        "ferrite-core",
        "FerriteCore",
        &["ferrite-core"],
        "Снижает потребление оперативной памяти.",
    ),
    boost(
        "entityculling",
        "EntityCulling",
        &["entityculling"],
        "Пропускает отрисовку мобов и блоков с данными за стенами.",
    ),
    boost(
        "immediatelyfast",
        "ImmediatelyFast",
        &["immediatelyfast"],
        "Ускоряет рендер интерфейса, текста и предметов.",
    )
    .incompatible_with_vulkan(),
    boost(
        "modernfix",
        "ModernFix",
        &["modernfix"],
        "Снижает расход памяти и ускоряет загрузку больших сборок.",
    ),
    boost(
        "krypton",
        "Krypton",
        &["krypton"],
        "Уменьшает затраты на обработку сетевых пакетов в мультиплеере.",
    ),
    boost(
        STARLIGHT_ID,
        "Starlight",
        &["starlight", "starlight-forge"],
        "Ускоряет пересчёт освещения в старых версиях Minecraft.",
    ),
    // Its jar needs Cloth Config everywhere, but some versions on Modrinth do not list it.
    boost(
        "moreculling",
        "More Culling",
        &["moreculling"],
        "Пропускает отрисовку скрытых граней блоков и листвы.",
    )
    .requiring(&[CLOTH_CONFIG])
    .incompatible_with_vulkan(),
    boost(
        "asyncparticles",
        "Async Particles",
        &["asyncparticles"],
        "Разгружает основной поток, когда на экране много частиц.",
    ),
];

const CLOTH_CONFIG: BoostMod = boost("cloth-config", "Cloth Config", &["cloth-config"], "");
const FABRIC_API: BoostMod = boost("fabric-api", "Fabric API", &["fabric-api"], "");
const STARLIGHT_ID: &str = "starlight";
const SCALABLELUX_ID: &str = "scalablelux";
/// The "extras for the render core" option resolves to Sodium Extra or its port for the chosen core.
pub const ENGINE_EXTRA_ID: &str = "engine-extra";

/// Optional mods of the set, installed only when the player ticks them.
pub const BOOST_EXTRAS: &[BoostMod] = &[
    boost(
        "c2me",
        "C2ME",
        &["c2me-fabric"],
        "Задействует несколько ядер процессора при генерации мира. Может увеличить нагрузку на ПК.",
    ),
    boost(
        "dynamic-fps",
        "Dynamic FPS",
        &["dynamic-fps"],
        "Снижает нагрузку, когда окно игры свёрнуто или неактивно.",
    ),
    boost(
        SCALABLELUX_ID,
        "ScalableLux",
        &["scalablelux"],
        "Ускоряет расчёт света при генерации чанков. Выбирается вместо Starlight.",
    ),
    boost(
        "cull-leaves",
        "Cull Leaves",
        &["cull-leaves"],
        "Убирает скрытую листву. Кроны могут выглядеть реже. Частично дублирует More Culling.",
    ),
    boost(
        "badoptimizations",
        "BadOptimizations",
        &["badoptimizations"],
        "Реже повторяет расчёты на клиенте. Эффект зависит от сцены.",
    ),
    boost(
        "memoryleakfix",
        "MemoryLeakFix",
        &["memoryleakfix"],
        "Исправляет известные утечки памяти в старых версиях игры.",
    ),
    boost(
        "lmd",
        "Let Me Despawn",
        &["lmd"],
        "Позволяет мобам с подобранными вещами исчезать. Меняет правила в вашем мире.",
    ),
    boost(
        "exordium",
        "Exordium",
        &["exordium"],
        "Реже обновляет интерфейс. Может помочь с тяжёлым HUD, но движения станут менее плавными.",
    )
    .incompatible_with_vulkan(),
    // A beta that names exact Sodium builds, so it is never part of the default set.
    boost(
        "voxy",
        "Voxy",
        &["voxy"],
        "Показывает дальний ландшафт упрощённо. Требует OpenGL 4.6 и подходящей версии Sodium.",
    )
    .for_core_build("Sodium"),
    boost(
        ENGINE_EXTRA_ID,
        "Sodium Extra",
        &[],
        "Добавляет настройки графики и статистику. Прирост FPS зависит от выбранных настроек.",
    ),
];

/// Extra settings for the installed core; the Sodium ports share one Rubidium Extra port.
fn engine_extra(engine: &str) -> Option<BoostMod> {
    match engine {
        "Sodium" => Some(boost(
            ENGINE_EXTRA_ID,
            "Sodium Extra",
            &["sodium-extra"],
            "",
        )),
        "Embeddium" | "Rubidium" => Some(boost(
            ENGINE_EXTRA_ID,
            "Rubidium Extra",
            &["rubidium-extra"],
            "",
        )),
        // 0.2.0-beta7 requires Fabric API in fabric.mod.json, but only lists VulkanMod online.
        "VulkanMod" => Some(
            boost(ENGINE_EXTRA_ID, "VulkanMod Extra", &["vulkanmod-extra"], "")
                .requiring(&[FABRIC_API]),
        ),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoostReport {
    pub instance: InstanceManifest,
    /// The render core now in the instance, if any was available.
    pub engine: Option<String>,
    pub installed: Vec<String>,
    pub already_present: Vec<String>,
    /// Mods of the set that have no build for this Minecraft version and loader.
    pub unavailable: Vec<String>,
    /// Mods left out, each with its own reason: the render core, another mod of the instance
    /// or the loader refusing the jar.
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
}

enum Outcome {
    /// With the id of the record added for the mod itself.
    Installed(Option<Uuid>),
    Present,
    Unavailable,
    Skipped(String),
    Failed(String),
}

#[derive(Default)]
struct Tally {
    installed: Vec<String>,
    already_present: Vec<String>,
    unavailable: Vec<String>,
    skipped: Vec<String>,
    failed: Vec<String>,
}

impl Tally {
    fn record(&mut self, name: &str, outcome: Outcome) {
        match outcome {
            Outcome::Installed(_) => self.installed.push(name.to_owned()),
            Outcome::Present => self.already_present.push(name.to_owned()),
            Outcome::Unavailable => self.unavailable.push(name.to_owned()),
            Outcome::Skipped(reason) => self.skipped.push(format!("{name} ({reason})")),
            Outcome::Failed(reason) => self.failed.push(format!("{name}: {reason}")),
        }
    }
}

pub(super) fn project_engine(id: &str) -> Option<&'static str> {
    ENGINE_PROJECTS
        .iter()
        .find_map(|&(project, engine)| (id == project).then_some(engine))
}

/// The render core a record is, by its Modrinth project or else by its project name.
fn engine_of(item: &InstalledMod) -> Option<&'static str> {
    if let Some(engine) = item.modrinth_project_id.as_deref().and_then(project_engine) {
        return Some(engine);
    }
    let name = project_name_key(item.project_name.as_deref()?);
    if VULKAN_FAMILY
        .iter()
        .any(|engine| normalized_project_name(engine) == name)
    {
        return Some("VulkanMod");
    }
    SODIUM_FAMILY
        .iter()
        .find(|engine| normalized_project_name(engine) == name)
        .copied()
}

/// The render core already in the instance and its record.
fn installed_engine(instance: &InstanceManifest) -> Option<(&'static str, &InstalledMod)> {
    instance
        .managed_mods
        .iter()
        .filter(|item| item.enabled)
        .find_map(|item| engine_of(item).map(|engine| (engine, item)))
}

/// Snapshot before installing. Only top-level IDs count: Sodium can provide Indium
/// and `ScalableLux` can provide Starlight without either being a separate installed mod.
#[derive(Default)]
struct Inventory<'a> {
    enabled: HashMap<String, bool>,
    jars: &'a [InstalledJar],
}

impl<'a> Inventory<'a> {
    fn new(instance: &InstanceManifest, jars: &'a [InstalledJar]) -> Self {
        let mut inventory = Self {
            enabled: HashMap::new(),
            jars,
        };
        let mut add = |name: &str, enabled: bool| {
            *inventory.enabled.entry(project_name_key(name)).or_default() |= enabled;
        };
        let mut disk = HashMap::new();
        for jar in jars {
            *disk
                .entry(jar.filename.to_ascii_lowercase())
                .or_insert(false) |= jar.enabled;
            for info in &jar.metadata.mods {
                add(&info.id, jar.enabled);
            }
        }
        for record in &instance.managed_mods {
            if let Some(name) = engine_of(record).or(record.project_name.as_deref()) {
                let enabled = disk
                    .get(&record.filename.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(record.enabled);
                add(name, enabled);
            }
        }
        inventory
    }

    fn active(&self, name: &str) -> bool {
        !self.enabled.is_empty() && self.enabled.get(&project_name_key(name)) == Some(&true)
    }

    fn state(&self, item: &BoostMod) -> Option<bool> {
        if self.enabled.is_empty() {
            return None;
        }
        std::iter::once(item.name)
            .chain(std::iter::once(item.id))
            .chain(item.slugs.iter().copied())
            .filter_map(|name| self.enabled.get(&project_name_key(name)).copied())
            .max()
    }

    fn engine(&self) -> Result<Option<&'static str>> {
        let mut active = [SODIUM, EMBEDDIUM, RUBIDIUM, VULKANMOD]
            .into_iter()
            .filter(|engine| self.state(engine) == Some(true))
            .map(|engine| engine.name);
        let first = active.next();
        if let (Some(a), Some(b)) = (first, active.next()) {
            return Err(DomainError::Conflict(format!(
                "В сборке включены два ядра рендера, {a} и {b}. Оставьте одно."
            )));
        }
        Ok(first)
    }
}

/// Cores that must not join the chosen one.
fn forbidden_cores(vulkan: bool) -> &'static [&'static str] {
    if vulkan { SODIUM_FAMILY } else { VULKAN_FAMILY }
}

/// What an install request means for the report; `None` when the project has no build for the instance.
fn settle(result: Result<InstanceManifest>) -> Option<Outcome> {
    match result {
        // The requested mod is recorded after the dependencies it brought.
        Ok(instance) => Some(Outcome::Installed(
            instance.managed_mods.last().map(|item| item.id),
        )),
        Err(DomainError::Conflict(reason)) if reason == ALREADY_INSTALLED => Some(Outcome::Present),
        Err(DomainError::Conflict(reason)) if reason.starts_with(ENGINE_CONFLICT) => {
            let needed = reason
                .trim_start_matches(ENGINE_CONFLICT)
                .trim_start_matches(": ");
            Some(Outcome::Skipped(needed.trim_end_matches('.').to_owned()))
        }
        Err(DomainError::Incompatible(_) | DomainError::NotFound { .. }) => None,
        Err(error) => Some(Outcome::Failed(error.to_string())),
    }
}

/// Why the loader would refuse the project's file, when that is the reason rather than a missing build.
fn refusal(result: &Result<InstanceManifest>) -> Option<String> {
    match result {
        Err(DomainError::Incompatible(reason)) if !reason.contains(NO_BUILD) => {
            Some(reason.trim_end_matches('.').to_owned())
        }
        _ => None,
    }
}

/// The file names the installed core build among the ones it requires.
fn built_for(file: &ContentFile, core: &InstalledMod) -> bool {
    file.dependencies.iter().any(|dependency| {
        dependency.relation == DependencyRelation::Required
            && core.modrinth_project_id.as_deref() == Some(dependency.project_id.as_str())
            && dependency.version_id.is_some()
            && dependency.version_id == core.modrinth_version_id
    })
}

/// Releases first, then betas and alphas.
fn channel_rank(channel: ReleaseChannel) -> u8 {
    match channel {
        ReleaseChannel::Release => 0,
        ReleaseChannel::Beta => 1,
        ReleaseChannel::Alpha => 2,
    }
}

/// The exact build of `core` the file names among the ones it requires.
fn pinned_core<'a>(file: &'a ContentFile, core: &BoostMod) -> Option<&'a ContentDependency> {
    file.dependencies.iter().find(|dependency| {
        dependency.relation == DependencyRelation::Required
            && dependency.version_id.is_some()
            && ENGINE_PROJECTS
                .iter()
                .any(|(project, engine)| *project == dependency.project_id && *engine == core.name)
    })
}

/// Whether Modrinth has a file of `item` for the instance; a lookup that fails counts as yes.
async fn has_build(
    sources: &ContentSources,
    instance: &InstanceManifest,
    item: &BoostMod,
    cancellation: &CancellationToken,
) -> bool {
    !matches!(
        modrinth_files(sources, instance, item.slugs, cancellation).await,
        Ok(files) if files.is_empty()
    )
}

/// Whether the jar is the set mod: jar mod ids follow the set's ids, with `-` on Fabric and
/// `_` on Forge, as in `cloth-config` and `cloth_config`.
fn jar_is(jar: &InstalledJar, item: &BoostMod) -> bool {
    jar.metadata.mods.iter().any(|info| {
        let id = normalized_project_name(&info.id);
        id == normalized_project_name(item.id)
            || item
                .slugs
                .iter()
                .any(|slug| normalized_project_name(slug) == id)
    })
}

/// Requirements already installed by the ordinary dependency planner need no
/// second catalog request. A temporary outage must not undo their dependant.
fn known_requirement<'a>(
    instance: &'a InstanceManifest,
    item: &BoostMod,
) -> Option<&'a InstalledMod> {
    let (project, name) = match item.id {
        "cloth-config" => ("modrinth:9s6osm5g", "Cloth Config API"),
        "fabric-api" => ("modrinth:P7dR8mSH", "Fabric API"),
        _ => return None,
    };
    installed_record(instance, project, name)
}

/// The mods the dialog always rules out for `VulkanMod`.
#[cfg(test)]
fn vulkan_incompatible() -> impl Iterator<Item = &'static BoostMod> {
    BOOST_MODS
        .iter()
        .chain(BOOST_EXTRAS)
        .filter(|item| item.vulkan_incompatible)
}

/// Files of the first of `slugs` that Modrinth has for the instance, newest first.
async fn modrinth_files(
    sources: &ContentSources,
    instance: &InstanceManifest,
    slugs: &[&str],
    cancellation: &CancellationToken,
) -> Result<Vec<ContentFile>> {
    let target = FileTarget {
        minecraft_version: &instance.minecraft_version,
        loader: Some(instance.loader.loader_type),
    };
    let source = sources.get("modrinth")?;
    for slug in slugs {
        let found = async {
            let project = source.project(slug, cancellation.clone()).await?;
            source
                .files(
                    &project.project_id,
                    Some(target.minecraft_version),
                    target.loader,
                    cancellation.clone(),
                )
                .await
        }
        .await;
        match found {
            Ok(found) => {
                let files = found
                    .into_iter()
                    .filter(|file| file.download_url.is_some() && fits(file, target))
                    .collect::<Vec<_>>();
                if !files.is_empty() {
                    return Ok(files);
                }
            }
            Err(DomainError::NotFound { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Vec::new())
}

/// The render core the boost ended up with.
struct CoreChoice {
    engine: Option<String>,
    /// An existing renderer or incompatible mod must be dealt with by the user first.
    blocked: bool,
    /// The player chose `VulkanMod`: the mods it does not work with stay out even while
    /// another core is still in the instance.
    vulkan_chosen: bool,
    /// Mods of the instance that keep `VulkanMod` out, named in its refusal.
    blockers: Vec<String>,
}

impl CoreChoice {
    fn check_existing(
        &mut self,
        existing: &str,
        wants_vulkan: bool,
        has_vulkan: bool,
        tally: &mut Tally,
    ) {
        self.blocked = wants_vulkan != has_vulkan || (has_vulkan && !self.blockers.is_empty());
        if wants_vulkan && !has_vulkan {
            let others = if self.blockers.is_empty() {
                String::new()
            } else {
                format!(" и {}", self.blockers.join(", "))
            };
            tally.record(
                VULKANMOD.name,
                Outcome::Failed(format!(
                    "в сборке уже стоит {existing}, два ядра рендера несовместимы — удалите его{others}, чтобы поставить VulkanMod"
                )),
            );
        } else if has_vulkan && !wants_vulkan {
            tally.record(
                "Sodium",
                Outcome::Failed(
                    "в сборке включён VulkanMod. Выберите его или отключите перед сменой ядра"
                        .into(),
                ),
            );
        } else if self.blocked {
            tally.record(
                VULKANMOD.name,
                Outcome::Failed(format!(
                    "сначала отключите несовместимые моды — {}",
                    self.blockers.join(", ")
                )),
            );
        }
        tally.record(existing, Outcome::Present);
    }
}

fn incompatible_with_vulkan(item: &BoostMod, loader: LoaderType) -> bool {
    // AsyncParticles added support for upstream VulkanMod, excluding the NeoForge ports.
    item.vulkan_incompatible || (item.id == "asyncparticles" && loader == LoaderType::NeoForge)
}

fn selection(
    loader: LoaderType,
    options: &BoostOptions,
    core: &CoreChoice,
    inventory: &Inventory<'_>,
    tally: &mut Tally,
) -> Vec<BoostMod> {
    let wants = |id: &str| options.extras.iter().any(|extra| extra == id);
    let mut selected = Vec::new();
    for mut item in BOOST_MODS
        .iter()
        .chain(BOOST_EXTRAS.iter().filter(|item| wants(item.id)))
        .copied()
    {
        if item.id == STARLIGHT_ID && wants(SCALABLELUX_ID) {
            continue;
        }
        if core.vulkan_chosen && incompatible_with_vulkan(&item, loader) {
            if !core.blockers.iter().any(|name| name == item.name) {
                tally.record(
                    item.name,
                    Outcome::Skipped("несовместим с VulkanMod".into()),
                );
            }
            continue;
        }
        if item.id == ENGINE_EXTRA_ID {
            let Some(extra) = core
                .engine
                .as_deref()
                .filter(|_| !core.blocked)
                .and_then(engine_extra)
            else {
                tally.record(
                    "Настройки рендера",
                    Outcome::Skipped("нужно выбранное ядро".into()),
                );
                continue;
            };
            item = extra;
        }
        if let Some(required) = item.core_build
            && (core.vulkan_chosen || core.engine.as_deref() != Some(required))
        {
            tally.record(item.name, Outcome::Skipped(format!("нужен «{required}»")));
            continue;
        }
        if matches!(item.id, "voxy" | "c2me")
            && !matches!(loader, LoaderType::Fabric | LoaderType::Quilt)
        {
            tally.record(item.name, Outcome::Unavailable);
            continue;
        }
        if matches!(item.id, STARLIGHT_ID | SCALABLELUX_ID)
            && let Some(other) = ["Starlight", "ScalableLux", "Phosphor"]
                .into_iter()
                .find(|&name| name != item.name && inventory.active(name))
        {
            tally.record(item.name, Outcome::Skipped(format!("уже включён {other}")));
            continue;
        }
        // Avoid all network requests for known copies, except when an older boost
        // may need to repair an unrecorded requirement.
        match inventory.state(&item) {
            Some(false) => tally.record(item.name, Outcome::Skipped("выключен в сборке".into())),
            Some(true) if item.requires.is_empty() => tally.record(item.name, Outcome::Present),
            _ if !core.blocked => selected.push(item),
            _ => {}
        }
    }
    selected
}

impl CurseForgeInstaller {
    /// Installs the render core, the recommended set and the ticked extras,
    /// then enables the smooth-frame JVM profile.
    pub async fn install_fps_boost(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        options: &BoostOptions,
        cancellation: CancellationToken,
    ) -> Result<BoostReport> {
        check_cancelled(&cancellation)?;
        // Older modpacks recorded mods without names; the render-core check below needs them.
        self.backfill_project_names(sources, instance_id, &cancellation)
            .await?;
        let instance = self.managed_instance(instance_id).await?;
        let jars = self.installed_jars(&instance).await?;
        let inventory = Inventory::new(&instance, &jars);
        check_cancelled(&cancellation)?;
        let mut tally = Tally::default();
        let core = self
            .choose_engine(
                sources,
                &instance,
                options,
                &inventory,
                &mut tally,
                &cancellation,
            )
            .await?;
        check_cancelled(&cancellation)?;
        let selection = selection(
            instance.loader.loader_type,
            options,
            &core,
            &inventory,
            &mut tally,
        );
        // After choosing a renderer no dependency may install a different one,
        // including a second port of the same family.
        let forbidden = SODIUM_FAMILY
            .iter()
            .chain(VULKAN_FAMILY)
            .copied()
            .filter(|name| Some(*name) != core.engine.as_deref())
            .collect::<Vec<_>>();
        let outcomes = futures_util::future::join_all(selection.iter().map(|item| {
            self.install_boost_mod(sources, instance_id, item, &forbidden, &cancellation)
        }))
        .await;
        for (item, outcome) in selection.iter().zip(outcomes) {
            tally.record(item.name, outcome);
        }

        let _commit = self.lock_manifest(instance_id).await;
        let mut instance = self.managed_instance(instance_id).await?;
        check_cancelled(&cancellation)?;
        if !core.blocked
            && !instance.overrides.performance_flags
            && (!tally.installed.is_empty() || !tally.already_present.is_empty())
        {
            instance.overrides.performance_flags = true;
            instance.updated_at = Utc::now();
            self.repository.save_manifest(&instance).await?;
        }
        Ok(BoostReport {
            instance,
            engine: core.engine,
            installed: tally.installed,
            already_present: tally.already_present,
            unavailable: tally.unavailable,
            skipped: tally.skipped,
            failed: tally.failed,
        })
    }

    /// Settles the render core. An existing one is kept: replacing it would leave two cores in
    /// the instance.
    async fn choose_engine(
        &self,
        sources: &ContentSources,
        instance: &InstanceManifest,
        options: &BoostOptions,
        inventory: &Inventory<'_>,
        tally: &mut Tally,
        cancellation: &CancellationToken,
    ) -> Result<CoreChoice> {
        let existing = inventory.engine()?;
        let loader = instance.loader.loader_type;
        // A choice saved for another loader: where VulkanMod is not offered, the usual core is meant.
        let wants_vulkan = options.engine == RenderEngine::Vulkan
            && !render_engines(instance.loader.loader_type, RenderEngine::Vulkan).is_empty();
        let has_vulkan = existing.is_some_and(|engine| VULKAN_FAMILY.contains(&engine));
        let blockers = if wants_vulkan || has_vulkan {
            Self::vulkan_blockers(inventory, loader)
        } else {
            Vec::new()
        };
        let mut choice = CoreChoice {
            engine: existing.map(str::to_owned),
            blocked: false,
            vulkan_chosen: wants_vulkan || has_vulkan,
            blockers,
        };
        if let Some(existing) = existing {
            choice.check_existing(existing, wants_vulkan, has_vulkan, tally);
            return Ok(choice);
        }

        // A missing Vulkan build can fall back to the standard renderer. Recheck
        // the fallback too: it may be a deliberately disabled JAR.
        loop {
            let engine = if choice.vulkan_chosen {
                RenderEngine::Vulkan
            } else {
                RenderEngine::Auto
            };
            let candidates = render_engines(loader, engine);
            if let Some(disabled) = candidates
                .iter()
                .find(|item| inventory.state(item) == Some(false))
            {
                choice.blocked = true;
                tally.record(disabled.name, Outcome::Skipped("выключен в сборке".into()));
                break;
            }
            if choice.vulkan_chosen && !choice.blockers.is_empty() {
                if has_build(sources, instance, &VULKANMOD, cancellation).await {
                    choice.blocked = true;
                    tally.record(
                        VULKANMOD.name,
                        Outcome::Failed(format!("сначала удалите: {}", choice.blockers.join(", "))),
                    );
                    break;
                }
            } else {
                let pinning = BOOST_EXTRAS.iter().find(|item| {
                    matches!(loader, LoaderType::Fabric | LoaderType::Quilt)
                        && item.core_build.is_some()
                        && options.extras.iter().any(|extra| extra == item.id)
                        && inventory.state(item) != Some(false)
                });
                if let Some((candidate, outcome)) = self
                    .install_engine(
                        sources,
                        instance,
                        choice.vulkan_chosen,
                        pinning,
                        cancellation,
                    )
                    .await
                {
                    let outcome = match outcome {
                        Outcome::Skipped(reason) if choice.vulkan_chosen => Outcome::Failed(reason),
                        outcome => outcome,
                    };
                    if matches!(outcome, Outcome::Installed(_) | Outcome::Present) {
                        choice.engine = Some(candidate.name.to_owned());
                    }
                    tally.record(candidate.name, outcome);
                    break;
                }
            }
            let names = candidates.iter().map(|item| item.name).collect::<Vec<_>>();
            tally.record(&names.join(" / "), Outcome::Unavailable);
            if !choice.vulkan_chosen {
                break;
            }
            choice.vulkan_chosen = false;
        }
        Ok(choice)
    }

    /// Enabled mods of the instance that keep `VulkanMod` from working: the set's mods it does
    /// not work with, and jars that declare they break every `VulkanMod` build.
    fn vulkan_blockers(inventory: &Inventory<'_>, loader: LoaderType) -> Vec<String> {
        let mut blockers: Vec<String> = Vec::new();
        let mut add = |name: &str| {
            let key = normalized_project_name(name);
            if !blockers
                .iter()
                .any(|known| normalized_project_name(known) == key)
            {
                blockers.push(name.to_owned());
            }
        };
        for item in BOOST_MODS.iter().chain(BOOST_EXTRAS) {
            if (incompatible_with_vulkan(item, loader) || item.core_build.is_some())
                && inventory.state(item) == Some(true)
            {
                add(item.name);
            }
        }
        if inventory.active("Iris") || inventory.active("Iris Shaders") {
            add("Iris");
        }
        for name in ["Indium", "Sodium Extra", "Distant Horizons"] {
            if inventory.active(name) {
                add(name);
            }
        }
        // Jars put there by hand or recorded under another title count as well.
        for jar in inventory.jars.iter().filter(|jar| jar.enabled) {
            if jar.metadata.requirements.iter().any(|requirement| {
                requirement.relation == Relation::Breaks
                    && requirement.id == VULKANMOD_ID
                    && requirement.constraint.describe().is_empty()
            }) {
                let info = jar.metadata.mods.first();
                add(info.map_or(&jar.filename, |info| info.name.as_ref().unwrap_or(&info.id)));
            }
        }
        blockers
    }

    /// The first render core built for the instance and how installing it went; `None` when none is.
    /// A mod in `pinning` tied to exact core builds gets the build it names when that installs.
    async fn install_engine(
        &self,
        sources: &ContentSources,
        instance: &InstanceManifest,
        vulkan: bool,
        pinning: Option<&BoostMod>,
        cancellation: &CancellationToken,
    ) -> Option<(&'static BoostMod, Outcome)> {
        let engine = if vulkan {
            RenderEngine::Vulkan
        } else {
            RenderEngine::Auto
        };
        let mut refused = None;
        for candidate in render_engines(instance.loader.loader_type, engine) {
            if let Some(item) = pinning.filter(|item| item.core_build == Some(candidate.name))
                && let Some(outcome) = self
                    .install_pinned_core(sources, instance, candidate, item, cancellation)
                    .await
            {
                return Some((candidate, outcome));
            }
            match self
                .install_boost_mod(
                    sources,
                    instance.id,
                    candidate,
                    forbidden_cores(vulkan),
                    cancellation,
                )
                .await
            {
                Outcome::Unavailable => {}
                // Another core may still fit where the loader refuses this one's JAR.
                outcome @ Outcome::Skipped(_) => {
                    refused.get_or_insert((candidate, outcome));
                }
                outcome => return Some((candidate, outcome)),
            }
        }
        refused
    }

    /// Installs the build of `core` that the file of `item` it would pick names, so that `item`
    /// fits the new core; `None` when there is no such build or it does not install, and the
    /// newest core goes in instead.
    async fn install_pinned_core(
        &self,
        sources: &ContentSources,
        instance: &InstanceManifest,
        core: &BoostMod,
        item: &BoostMod,
        cancellation: &CancellationToken,
    ) -> Option<Outcome> {
        let files = modrinth_files(sources, instance, item.slugs, cancellation)
            .await
            .ok()?;
        // Releases first, then the newest, as `install_core_build` picks the file afterwards.
        let dependency = files
            .iter()
            .filter_map(|file| pinned_core(file, core).map(|dependency| (file, dependency)))
            .min_by_key(|(file, _)| channel_rank(file.channel))
            .map(|(_, dependency)| dependency)?;
        let result = self
            .install_mod_guarded(
                sources,
                instance.id,
                ModRequest {
                    provider: "modrinth",
                    project_id: &dependency.project_id,
                    file_id: dependency.version_id.as_deref(),
                    forbidden_projects: forbidden_cores(false),
                },
                cancellation.clone(),
            )
            .await;
        if let Some(outcome @ (Outcome::Installed(_) | Outcome::Present)) = settle(result) {
            return Some(outcome);
        }
        tracing::debug!(
            core = core.name,
            "the core build a boost mod names did not install"
        );
        None
    }

    async fn install_boost_mod(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        item: &BoostMod,
        forbidden: &[&str],
        cancellation: &CancellationToken,
    ) -> Outcome {
        let outcome = match item.core_build {
            Some(core) => {
                self.install_core_build(sources, instance_id, item, core, forbidden, cancellation)
                    .await
            }
            None => {
                self.install_first_built(sources, instance_id, item.slugs, forbidden, cancellation)
                    .await
            }
        };
        if item.requires.is_empty() || !matches!(outcome, Outcome::Installed(_) | Outcome::Present)
        {
            return outcome;
        }
        self.install_requirements(sources, instance_id, item, outcome, forbidden, cancellation)
            .await
    }

    /// Tries the alternative projects in order; the first one built for the instance decides.
    async fn install_first_built(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        slugs: &[&str],
        forbidden: &[&str],
        cancellation: &CancellationToken,
    ) -> Outcome {
        let mut refused = None;
        for slug in slugs {
            let result = self
                .install_mod_guarded(
                    sources,
                    instance_id,
                    ModRequest {
                        provider: "modrinth",
                        project_id: slug,
                        file_id: None,
                        forbidden_projects: forbidden,
                    },
                    cancellation.clone(),
                )
                .await;
            // A refused JAR is reported unless another alternative fits.
            if let Some(reason) = refusal(&result) {
                refused.get_or_insert(reason);
                continue;
            }
            // No build for this version or loader: try the next alternative.
            if let Some(outcome) = settle(result) {
                return outcome;
            }
        }
        refused.map_or(Outcome::Unavailable, Outcome::Skipped)
    }

    /// Installs the file of `item` made for the exact `core` build in the instance:
    /// its jar refuses any other build.
    async fn install_core_build(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        item: &BoostMod,
        core: &str,
        forbidden: &[&str],
        cancellation: &CancellationToken,
    ) -> Outcome {
        let instance = match self.managed_instance(instance_id).await {
            Ok(instance) => instance,
            Err(error) => return Outcome::Failed(error.to_string()),
        };
        let files = match modrinth_files(sources, &instance, item.slugs, cancellation).await {
            Ok(files) => files,
            Err(error) => return Outcome::Failed(error.to_string()),
        };
        if files.is_empty() {
            return Outcome::Unavailable;
        }
        let Some((_, installed)) =
            installed_engine(&instance).filter(|(engine, _)| *engine == core)
        else {
            return Outcome::Skipped(format!("нужен «{core}»"));
        };
        // Releases first, then the newest: Modrinth lists newest first.
        let Some(file) = files
            .iter()
            .filter(|file| built_for(file, installed))
            .min_by_key(|file| channel_rank(file.channel))
        else {
            return Outcome::Skipped(format!("нужна другая версия {core}"));
        };
        let result = self
            .install_mod_guarded(
                sources,
                instance_id,
                ModRequest {
                    provider: "modrinth",
                    project_id: &file.project_id,
                    file_id: Some(&file.file_id),
                    forbidden_projects: forbidden,
                },
                cancellation.clone(),
            )
            .await;
        if let Some(reason) = refusal(&result) {
            return Outcome::Skipped(reason);
        }
        settle(result).unwrap_or(Outcome::Unavailable)
    }

    /// Installs what the jar of `item` needs although the site does not list it.
    /// A mod added just now is taken back when that fails: alone it keeps the game from starting.
    async fn install_requirements(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        item: &BoostMod,
        outcome: Outcome,
        forbidden: &[&str],
        cancellation: &CancellationToken,
    ) -> Outcome {
        let added = match &outcome {
            Outcome::Installed(record) => *record,
            _ => None,
        };
        // A mod set up by an earlier boost still gets the link it may lack.
        let dependant = match added {
            Some(record) => Some(record),
            None => match self
                .existing_record(sources, instance_id, item, cancellation)
                .await
            {
                Ok(record) => record,
                Err(reason) => return Outcome::Skipped(reason),
            },
        };
        for requirement in item.requires {
            let result = match self.managed_instance(instance_id).await {
                Err(error) => Outcome::Failed(error.to_string()),
                Ok(instance) => match known_requirement(&instance, requirement) {
                    Some(record) if !record.enabled => {
                        Outcome::Failed("выключен — включите его".into())
                    }
                    Some(record) => {
                        if let Some(dependant) = dependant {
                            self.link_requirement(instance_id, dependant, record.id, false)
                                .await;
                        }
                        continue;
                    }
                    None => {
                        self.install_first_built(
                            sources,
                            instance_id,
                            requirement.slugs,
                            forbidden,
                            cancellation,
                        )
                        .await
                    }
                },
            };
            let problem = match result {
                Outcome::Installed(record) => {
                    if let (Some(dependant), Some(record)) = (dependant, record) {
                        self.link_requirement(instance_id, dependant, record, true)
                            .await;
                    }
                    continue;
                }
                // Brought earlier by another mod, maybe: linked, removing that mod keeps it.
                Outcome::Present => match self
                    .existing_record(sources, instance_id, requirement, cancellation)
                    .await
                {
                    Ok(record) => {
                        if let (Some(dependant), Some(record)) = (dependant, record) {
                            self.link_requirement(instance_id, dependant, record, false)
                                .await;
                        }
                        continue;
                    }
                    Err(problem) => problem,
                },
                Outcome::Unavailable => "нет под эту версию".to_owned(),
                Outcome::Skipped(reason) | Outcome::Failed(reason) => reason,
            };
            if let Some(record) = added
                && let Err(error) = self.remove_mod(instance_id, record).await
            {
                return Outcome::Failed(format!(
                    "нужен {} ({problem}), а убрать мод не удалось: {error}",
                    requirement.name
                ));
            }
            return Outcome::Failed(format!("нужен {} ({problem})", requirement.name));
        }
        outcome
    }

    /// The record of a set mod the instance already has, found by its project as installing it
    /// does or else by its jar; `Ok(None)` for a jar the manifest does not track. `Err` with the
    /// problem when it is switched off: the loader does not see it then.
    async fn existing_record(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        item: &BoostMod,
        cancellation: &CancellationToken,
    ) -> std::result::Result<Option<Uuid>, String> {
        let instance = self
            .managed_instance(instance_id)
            .await
            .map_err(|error| error.to_string())?;
        let mut record = known_requirement(&instance, item);
        if record.is_none()
            && let Ok(source) = sources.get("modrinth")
        {
            for slug in item.slugs {
                if let Ok(project) = source.project(slug, cancellation.clone()).await
                    && let Some(found) = installed_record(
                        &instance,
                        &format!("modrinth:{}", project.project_id),
                        &project.name,
                    )
                {
                    record = Some(found);
                    break;
                }
            }
        }
        if record.is_none() {
            let jars = self
                .installed_jars(&instance)
                .await
                .map_err(|error| error.to_string())?;
            let copies = jars
                .iter()
                .filter(|jar| jar_is(jar, item))
                .collect::<Vec<_>>();
            record = copies.iter().find_map(|jar| {
                instance
                    .managed_mods
                    .iter()
                    .find(|record| record.filename.eq_ignore_ascii_case(&jar.filename))
            });
            if record.is_none() && !copies.is_empty() && copies.iter().all(|jar| !jar.enabled) {
                return Err("выключен — включите его".into());
            }
        }
        match record {
            Some(record) if !record.enabled => Err("выключен — включите его".into()),
            record => Ok(record.map(|record| record.id)),
        }
    }

    /// Records the requirement as the mod's dependency, as if the site listed it. `adopt` is for
    /// a requirement added just now: removing the mod then removes it too. One that was already
    /// there keeps how it came. Only the link is lost on failure: both mods are in place.
    async fn link_requirement(
        &self,
        instance_id: Uuid,
        dependant: Uuid,
        requirement: Uuid,
        adopt: bool,
    ) {
        let result = async {
            let _commit = self.lock_manifest(instance_id).await;
            let mut instance = self.managed_instance(instance_id).await?;
            let Some(index) = instance
                .managed_mods
                .iter()
                .position(|item| item.id == dependant)
            else {
                return Ok(());
            };
            let dependencies = &mut instance.managed_mods[index].required_dependencies;
            if dependencies.contains(&requirement) && !adopt {
                return Ok(());
            }
            if !dependencies.contains(&requirement) {
                dependencies.push(requirement);
            }
            if adopt
                && let Some(record) = instance
                    .managed_mods
                    .iter_mut()
                    .find(|item| item.id == requirement)
            {
                record.manually_installed = false;
            }
            instance.updated_at = Utc::now();
            self.repository.save_manifest(&instance).await
        }
        .await;
        if let Err(error) = result {
            tracing::warn!(%error, "boost requirement was not recorded as a dependency");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_modded_loader_gets_a_render_core() {
        for loader in [
            LoaderType::Fabric,
            LoaderType::Quilt,
            LoaderType::Forge,
            LoaderType::NeoForge,
        ] {
            assert_ne!(render_engines(loader, RenderEngine::Auto).len(), 0);
        }
        for loader in [LoaderType::Fabric, LoaderType::Quilt, LoaderType::NeoForge] {
            assert_eq!(
                render_engines(loader, RenderEngine::Vulkan)[0].name,
                "VulkanMod"
            );
        }
        // No VulkanMod build or port exists for Forge, so the choice is not offered there.
        assert_eq!(
            render_engines(LoaderType::Forge, RenderEngine::Vulkan).len(),
            0
        );
        assert_eq!(
            render_engines(LoaderType::Vanilla, RenderEngine::Vulkan).len(),
            0
        );
        // Sodium is not built for Forge; offering it there would only waste a lookup.
        assert!(
            render_engines(LoaderType::Forge, RenderEngine::Auto)
                .iter()
                .all(|engine| engine.name != "Sodium")
        );
    }

    #[test]
    fn every_extra_subset_respects_loader_renderer_and_lighting_rules() {
        for loader in [
            LoaderType::Fabric,
            LoaderType::Quilt,
            LoaderType::NeoForge,
            LoaderType::Forge,
        ] {
            for engine in [RenderEngine::Auto, RenderEngine::Vulkan] {
                let engines = render_engines(loader, engine);
                if engines.is_empty() {
                    continue;
                }
                let vulkan = engine == RenderEngine::Vulkan;
                let fabric = matches!(loader, LoaderType::Fabric | LoaderType::Quilt);
                // Every possible resolved renderer, including an unavailable renderer.
                for renderer in engines.iter().map(|item| Some(item.name)).chain([None]) {
                    let core = CoreChoice {
                        engine: renderer.map(str::to_owned),
                        blocked: false,
                        vulkan_chosen: vulkan,
                        blockers: Vec::new(),
                    };
                    for mask in 0..(1usize << BOOST_EXTRAS.len()) {
                        let extras = BOOST_EXTRAS
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| mask & (1 << index) != 0)
                            .map(|(_, item)| item.id.to_owned())
                            .collect();
                        let options = BoostOptions { engine, extras };
                        let mut tally = Tally::default();
                        let items =
                            selection(loader, &options, &core, &Inventory::default(), &mut tally);
                        let has = |id: &str| items.iter().any(|item| item.id == id);
                        let wants = |id: &str| options.extras.iter().any(|item| item == id);
                        assert_eq!(has(STARLIGHT_ID), !wants(SCALABLELUX_ID));
                        assert_eq!(has("immediatelyfast"), !vulkan);
                        assert_eq!(has("moreculling"), !vulkan);
                        assert_eq!(
                            has("asyncparticles"),
                            !(vulkan && loader == LoaderType::NeoForge)
                        );
                        for item in BOOST_EXTRAS {
                            let allowed = match item.id {
                                ENGINE_EXTRA_ID => renderer.is_some(),
                                "exordium" => !vulkan,
                                "voxy" => fabric && renderer == Some("Sodium"),
                                "c2me" => fabric,
                                _ => true,
                            };
                            assert_eq!(
                                has(item.id),
                                allowed && wants(item.id),
                                "{loader:?} {renderer:?} {mask} {}",
                                item.id
                            );
                        }
                        if let Some(extra) = items.iter().find(|item| item.id == ENGINE_EXTRA_ID) {
                            assert_eq!(extra.name, engine_extra(renderer.unwrap()).unwrap().name);
                        }
                        assert_eq!(
                            items.len() + tally.skipped.len() + tally.unavailable.len(),
                            BOOST_MODS.len() + options.extras.len()
                                - usize::from(wants(SCALABLELUX_ID))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn stale_settings_do_not_duplicate_mods_or_install_unknown_projects() {
        let core = CoreChoice {
            engine: Some("Sodium".into()),
            blocked: false,
            vulkan_chosen: false,
            blockers: Vec::new(),
        };
        let options = BoostOptions {
            engine: RenderEngine::Auto,
            extras: vec!["dynamic-fps".into(), "dynamic-fps".into(), "bogus".into()],
        };
        let items = selection(
            LoaderType::Fabric,
            &options,
            &core,
            &Inventory::default(),
            &mut Tally::default(),
        );
        assert_eq!(items.len(), BOOST_MODS.len() + 1);
        assert_eq!(items.last().unwrap().id, "dynamic-fps");
    }

    #[test]
    fn engine_extras_follow_the_installed_core() {
        assert_eq!(engine_extra("Sodium").unwrap().slugs, ["sodium-extra"]);
        assert_eq!(engine_extra("Embeddium").unwrap().slugs, ["rubidium-extra"]);
        assert_eq!(
            engine_extra("VulkanMod").unwrap().slugs,
            ["vulkanmod-extra"]
        );
        let ids = BOOST_EXTRAS.iter().map(|item| item.id).collect::<Vec<_>>();
        for id in [
            "c2me",
            "dynamic-fps",
            "scalablelux",
            "cull-leaves",
            "badoptimizations",
            "memoryleakfix",
            "lmd",
            "exordium",
            "voxy",
            ENGINE_EXTRA_ID,
        ] {
            assert!(ids.contains(&id), "{id} is missing");
        }
    }

    #[test]
    fn default_set_never_pins_the_core_and_lists_hidden_requirements() {
        // A mod tied to exact core builds would break the game next to the newest core.
        assert!(BOOST_MODS.iter().all(|item| item.core_build.is_none()));
        let voxy = BOOST_EXTRAS.iter().find(|item| item.id == "voxy").unwrap();
        assert_eq!(voxy.core_build, Some("Sodium"));
        let culling = BOOST_MODS
            .iter()
            .find(|item| item.id == "moreculling")
            .unwrap();
        assert_eq!(culling.requires[0].slugs, ["cloth-config"]);
    }

    #[test]
    fn the_dialog_learns_which_mods_vulkanmod_rules_out() {
        let ids = vulkan_incompatible()
            .map(|item| item.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["immediatelyfast", "moreculling", "exordium"]);
        let voxy = BOOST_EXTRAS.iter().find(|item| item.id == "voxy").unwrap();
        let json = serde_json::to_value(voxy).unwrap();
        assert_eq!(json["coreBuild"], "Sodium");
        assert_eq!(json["vulkanIncompatible"], false);
        assert_eq!(json["slugs"], serde_json::json!(["voxy"]));
        assert!(json.get("requires").is_none());
        let exordium = BOOST_EXTRAS
            .iter()
            .find(|item| item.id == "exordium")
            .unwrap();
        assert_eq!(
            serde_json::to_value(exordium).unwrap()["vulkanIncompatible"],
            true
        );
    }

    #[test]
    fn jars_are_recognized_by_mod_id_on_every_loader() {
        use super::super::mod_metadata::{JarMetadata, ModInfo};
        let jar = |id: &str| InstalledJar {
            filename: format!("{id}.jar"),
            enabled: true,
            metadata: std::sync::Arc::new(JarMetadata {
                mods: vec![ModInfo {
                    id: id.into(),
                    name: None,
                    version: None,
                }],
                ..JarMetadata::default()
            }),
        };
        // Cloth Config is `cloth-config` on Fabric and `cloth_config` on Forge and NeoForge.
        for id in ["cloth-config", "cloth_config"] {
            assert!(jar_is(&jar(id), &CLOTH_CONFIG), "{id}");
        }
        assert!(!jar_is(&jar("cloth-config-extra"), &CLOTH_CONFIG));
        let fast = vulkan_incompatible().next().unwrap();
        assert!(jar_is(&jar("immediatelyfast"), fast));
    }

    #[test]
    fn a_file_names_the_exact_core_build_it_needs() {
        let dependency = |project: &str, version: Option<&str>| ContentDependency {
            project_id: project.into(),
            relation: DependencyRelation::Required,
            version_id: version.map(str::to_owned),
        };
        let mut file = ContentFile {
            provider: "modrinth".into(),
            project_id: "fxxUqruK".into(),
            file_id: "voxy".into(),
            display_name: "Voxy".into(),
            filename: "voxy.jar".into(),
            channel: ReleaseChannel::Beta,
            minecraft_versions: vec!["26.1.2".into()],
            loaders: vec![LoaderType::Fabric],
            dependencies: vec![
                dependency("P7dR8mSH", Some("fabric-api")),
                dependency("AANobbMI", None),
            ],
            length: 1,
            download_url: None,
            sha1: None,
        };
        assert!(pinned_core(&file, &SODIUM).is_none());
        file.dependencies
            .push(dependency("AANobbMI", Some("vf7UgZpC")));
        assert_eq!(
            pinned_core(&file, &SODIUM).and_then(|item| item.version_id.as_deref()),
            Some("vf7UgZpC")
        );
        assert!(pinned_core(&file, &VULKANMOD).is_none());
    }

    fn record(modrinth_project: Option<&str>, name: &str) -> InstalledMod {
        InstalledMod {
            id: Uuid::new_v4(),
            project_id: None,
            file_id: None,
            modrinth_project_id: modrinth_project.map(str::to_owned),
            modrinth_version_id: modrinth_project.map(|_| "version".to_owned()),
            project_name: Some(name.into()),
            display_name: name.into(),
            filename: format!("{name}.jar"),
            version: None,
            source: chelauncher_domain::instance::ModSource::Modrinth,
            required_dependencies: Vec::new(),
            manually_installed: true,
            enabled: true,
            sha256: None,
        }
    }

    #[test]
    fn vulkanmod_ports_count_as_vulkanmod() {
        for name in ["VulkanModNeoForge", "VulkanMod Reforged", "VulkanMod"] {
            assert_eq!(engine_of(&record(None, name)), Some("VulkanMod"), "{name}");
        }
        // A renamed project is still recognized by its Modrinth id.
        assert_eq!(
            engine_of(&record(Some("4e6muK07"), "Vulkan")),
            Some("VulkanMod")
        );
        assert_eq!(
            engine_of(&record(Some("AANobbMI"), "Sodium")),
            Some("Sodium")
        );
        assert_eq!(engine_of(&record(None, "Sodium Extra")), None);
        // Choosing Sodium keeps every port of VulkanMod out, and the other way round.
        assert!(forbidden_cores(false).contains(&"VulkanMod Reforged"));
        assert!(forbidden_cores(true).contains(&"Embeddium"));
    }
}
