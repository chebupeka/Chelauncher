# Chelauncher architecture baseline

Status: accepted and implemented through the Vanilla launch pipeline, 2026-09-25.

## 1. Requirements analysis

The product has three independent kinds of state and they must not be mixed:

1. **Replaceable application state**: bootstrapper, desktop application and signed launcher runtime components.
2. **Shared immutable/downloadable state**: Minecraft metadata, assets, libraries, Java runtimes and provider caches.
3. **User-owned state**: profiles, isolated instances and quick-launch version directories, including saves, screenshots, configs, resource packs and user-added mods. `minecraft/play/` contains user data even though its neighboring `assets/`, `libraries/` and `versions/` directories contain shared downloadable files.

Updates may replace the first category, may repair the second category by hash, and must never rewrite or delete the third category. Install and update workflows use staging directories followed by an atomic rename on the same volume.

The name used by code and storage is **Chelauncher**. “BlockNest” in the initial examples is treated as an earlier placeholder. Product naming is isolated in application configuration so it can be changed later without changing core types.

## 2. Technology stack

| Area | Choice | Reason |
|---|---|---|
| Desktop shell | Tauri 2.11 | Small native executable, WebView2 on Windows, strict command/capability boundary, signed updater support. MIT/Apache-2.0. |
| Core | Rust 2024, Tokio | Strong types, explicit error handling, safe concurrent I/O and good process/filesystem control. |
| UI | React 19 + TypeScript 7 + Vite 8 | Thin typed presentation layer with no domain or download logic. |
| HTTP | reqwest 0.13 with rustls | Async streaming, system proxy support, TLS verification on by default. MIT/Apache-2.0. |
| State | SQLite via rusqlite | Small local database, explicit migrations and transactions. The `bundled` feature makes deployment deterministic. MIT. |
| Serialization | serde / serde_json | Typed manifests and provider DTOs. MIT/Apache-2.0. |
| Logging | tracing | Structured spans with a redaction layer at infrastructure boundaries. MIT. |
| Archives | zip 8 with only deflate | Narrow feature set; extraction is implemented through a checked destination-path API. MIT. |
| Managed Java | Eclipse Temurin through Adoptium API v3 | Current TCK-tested JRE 8/17/21/25 packages with published size and SHA-256. GPLv2+Classpath Exception. Hidden behind `JavaRuntimeManager`. |
| Updates | Dedicated bootstrapper + signed Tauri artifacts | Bootstrapper owns staged replacement/rollback; Tauri signing provides an additional authenticity check. |

No third-party “Minecraft launcher library” is a dependency of the domain. Official metadata and loader installers are integrated behind ports. If such a library is evaluated later, it will only appear inside an adapter crate.

## 3. Repository structure

```text
apps/
  bootstrapper/             # integrity, staged update, rollback, app startup only
  desktop/                  # React UI and Tauri composition root
crates/
  chelauncher-domain/       # entities, value objects, typed errors
  chelauncher-core/         # use cases and provider/repository ports
  chelauncher-platform/     # downloads, hashes, safe archives, processes, paths
  chelauncher-minecraft/    # Mojang metadata, launch rules, loaders and Java selection
  chelauncher-content/      # CurseForge adapter and dependency graph
  chelauncher-storage/      # SQLite repositories and migrations
docs/                       # ADRs, protocols and operations
mods/
  chelauncher-menu/         # the launcher's own main menu themes mod (Java, Gradle)
runtime-components/         # manifests only; binaries are release assets, not user mods
```

`mods/chelauncher-menu` builds one jar per Minecraft version and loader family from shared sources in `common/`. The built jars are copied to `crates/chelauncher-content/menu-mod/` and compiled into the launcher, which puts the matching one into a modded game's `mods` before each launch. After changing the mod, rebuild and copy the jars:

```text
cd mods/chelauncher-menu
gradlew build
copy fabric\build\libs\chelauncher-menu-fabric-*.jar ..\..\crates\chelauncher-content\menu-mod\
copy forge\build\libs\chelauncher-menu-forge-*.jar ..\..\crates\chelauncher-content\menu-mod\
```

`gradlew :fabric:runTour` (or `:forge:runTour`) opens the game, shows every theme and saves a screenshot of each to `run/screenshots`.

The desktop crate is the composition root. Adapter crates depend inward on `core` and `domain`; domain never depends on Tauri, HTTP, SQLite or a provider SDK.

## 4. Dependency direction

```mermaid
flowchart LR
  UI[React UI] --> IPC[Tauri commands]
  IPC --> APP[Application services]
  APP --> DOM[Domain]
  APP --> PORTS[Ports]
  MC[Minecraft adapters] --> PORTS
  CF[CurseForge adapter] --> PORTS
  STORE[SQLite adapter] --> PORTS
  PLATFORM[Download / process / filesystem] --> PORTS
  BOOT[Bootstrapper] -. starts .-> IPC
```

The UI receives DTOs and progress events. It cannot construct Java arguments, choose download URLs, unpack archives, mutate SQLite or access CurseForge credentials.

## 5. Data layout

Default root on Windows: `%LOCALAPPDATA%/Chelauncher/`.

```text
app/                 replaceable installed application
bootstrap/           bootstrapper state and rollback marker
runtime/             managed launcher runtime components
cache/
  curseforge/
  metadata/
  icons/
  downloads/
java/                multiple managed Java runtimes
minecraft/
  assets/             shared by all instances
  libraries/          shared by all instances
  versions/           shared version metadata and client jars
  play/<version>/
    minecraft/        user-owned quick-launch saves and settings; never cache-cleaned
profiles/             local profile-owned files and skin history
logs/
temp/                 transaction staging, safe to clean after recovery
state.db              indexed application state and schema migrations
instances/            default user instance root; configurable
```

Quick launch uses `LaunchService::run_version` with an in-memory Vanilla manifest, never a stored library instance. Version IDs pass the same single-directory-segment validation as instance directory names, and the installer resolves them through the official manifest. The quick-launch root is supplied by the composition root separately from the instance repository. Both launch modes share profile, Java, asset and process preparation and the same operation lock used by content installation.

Changing the configured instance root does not move data. Migration is a separate future operation with preflight space checks, copy verification, rollback and explicit confirmation.

## 6. Core models

- `Instance`: ID, display name, timestamps, Minecraft version, `LoaderSpec`, origin, managed mods, overrides, RAM/Java overrides and lifecycle state.
- `InstanceOrigin`: `Local`, `CurseForge { project_id, file_id }`, or `Imported`; origin is immutable after creation.
- `InstanceChangeSet`: additions, removals, disabled files and override hashes relative to the original pack.
- `InstalledMod`: provider/project/file identity when known, filename, hash, dependency edges, manual flag and enabled state. An unknown JAR remains `Manual` until positively matched.
- `Profile`: stable offline identity, nickname and skin settings.
- `Session`: authentication-provider-neutral access token/session DTO consumed by launch planning.
- `MinecraftVersionMetadata`: normalized official version metadata plus preserved provider payload version.
- `LaunchPlan`: executable, ordered JVM args, classpath entries, main class, ordered game args, environment, working directory and redacted diagnostics.
- `DownloadRequest`: validated URL, destination, expected size/hash and sensitivity classification; retry policy is owned centrally by `DownloadManager`.
- `RuntimeComponent`: component ID, loader/Minecraft compatibility, version, URL, size, SHA-256 and signature metadata.

`instance.json` is the portable source of truth for an instance. SQLite stores the searchable index and operational state. Reconciliation imports a valid manifest missing from the index and marks an indexed instance with a missing directory as unavailable; it never silently deletes either side.

## 7. Ports

Application-facing interfaces live in `chelauncher-core`:

- `ProfileRepository`, `InstanceRepository`, `SettingsRepository`
- `AuthenticationProvider`
- `MinecraftMetadataProvider`
- `LoaderProvider` and `LoaderRegistry`
- `ContentProvider`
- `DependencyResolver`
- `DownloadManager`
- `ArchiveExtractor`
- `JavaRuntimeManager`
- `RuntimeComponentManager`
- `LaunchPlanner` and `ProcessRunner`

Skin, updater and secret-storage ports are introduced with their milestones rather than left as unused abstractions.

Providers return typed data and `DownloadRequest` objects. Only `DownloadManager` transfers bytes. `ProcessRunner` accepts only an already validated `LaunchPlan`.

## 8. CurseForge contract

`CurseForgeProvider` uses the official REST API with an approved `x-api-key`; API code and DTOs are private to the adapter. The provider implements search, pagination, project/file queries, game version and loader filters, dependency metadata, icons and permitted downloads.

Important distribution rule: `downloadUrl` can be absent and `allowModDistribution` can prohibit third-party distribution. Chelauncher does not scrape pages or synthesize CDN URLs. It reports a typed `ManualActionRequired` error and exposes the official project link. Importing manually acquired restricted files and resuming interrupted transactions remain planned work.

The desktop key is configurable because any key shipped in a desktop binary can be extracted. Production options, in priority order:

1. an approved launcher-specific public API key with server-side restrictions and rotation;
2. a minimal owned credential broker if CurseForge terms require it;
3. user-supplied developer key only for development builds.

No credential is written to `instance.json`, logs or crash reports.

The desktop embeds its platform credential during compilation and connects automatically, with no credential UI or local user-key overrides. The build reads `CHELAUNCHER_CURSEFORGE_API_KEY` from the build environment or ignored repository-root `.env.curseforge`, then generates a private constant under `OUT_DIR` without printing the credential. API requests do not follow redirects; credentialed downloads follow only HTTPS redirects on the original host or official CurseForge CDN hosts. Download headers are redacted in debug output.

`CurseForgeInstaller` stages downloads and checked ZIP extraction outside live game folders. Pack publication uses `InstanceRepository::create_from_directory_atomic`, which copies the prepared instance to the instances volume, renames it into place, and indexes it, rolling back ordinary failures. Existing-instance mod installation resolves required dependencies, downloads all files first, commits without overwriting existing filenames, and removes its own committed files if a later operation fails. The desktop serializes game launches and content installation. Pack import currently supports Vanilla/Fabric; Forge/NeoForge packs are rejected before publication. Required manifest files retain their exact versions, while optional files are omitted.

## 9. Installation transactions

```text
prepare intent in SQLite
  -> create temp/install-{uuid} on target volume
  -> resolve immutable install plan
  -> download .part files
  -> verify hashes/sizes
  -> install Minecraft and loader into shared storage
  -> extract checked overrides into staging
  -> validate staged instance and write instance.json
  -> fsync important files
  -> atomic rename to final instance directory
  -> commit instance index and complete intent
```

Startup recovery removes only abandoned staging directories referenced by incomplete intents. Existing instances are never used as an extraction destination.

## 10. Security invariants

- Every untrusted archive entry is normalized and must remain beneath its destination root.
- Provider filenames are treated as labels; local destinations are generated or reduced to a safe basename.
- Redirects are revalidated and TLS verification is never disabled.
- Downloads use `.part`, bounded concurrency, timeout, retry with jitter, hash verification and atomic replace.
- Commands are argument arrays, never shell strings. Secrets are tagged and redacted before logging.
- External manifests are schema/size validated. Update manifests additionally require signature verification.
- Runtime components are stored outside `mods/`, checked before launch and repaired when missing or corrupt.

## 11. Milestones

1. **Foundation (complete)**: workspace, models, ports, migrations, offline UUID, safe paths, official version list, launch plan and thin desktop shell.
2. **Vanilla vertical slice (in progress)**: profile persistence, shared downloads, Mojang rules/arguments, assets/libraries/natives, automatic Temurin Java 8/17/21/25, bounded rotating process logs and the desktop launch command are implemented. The live launch matrix remains.
3. **Loader adapters (in progress)**: Fabric Meta discovery, profile installation, checked Maven libraries and launch-plan composition are implemented. A live Fabric launch matrix remains; Forge and NeoForge installer processors follow next.
4. **CurseForge catalogue and modpacks (in progress)**: official API, automatic bundled-credential connection, filtered/paged catalogue, project files UI, Vanilla/Fabric manifest import, checked overrides and ordinary-error rollback are implemented. Interrupted-install recovery and manual-acquisition import remain.
5. **Custom packs and dependency resolver**: mod search/add/remove/disable, graph preview, reverse-dependency protection and clone.
6. **Skins and launcher runtime**: PNG validation/history, classic/slim, local self-skin component and private-server companion protocol.
7. **Updates and packaging**: dedicated bootstrapper, signed GitHub release assets, staged update/rollback, independent runtime-component manifests and release workflow.
8. **MVP hardening**: integration matrix, interrupted-install recovery, log rotation/redaction, accessibility, localization and signed Windows packages.

Every milestone must leave `main` launchable and all earlier scenarios passing.

## 12. Upstream references checked

- [Tauri 2 architecture and license](https://v2.tauri.app/concept/architecture/)
- [Tauri signed updater](https://v2.tauri.app/plugin/updater/)
- [CurseForge REST API](https://docs.curseforge.com/rest-api/)
- [Fabric metadata service](https://meta.fabricmc.net/)
- [NeoForge project and license](https://github.com/neoforged/NeoForge)
- [Official Minecraft version manifest endpoint](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json)
- [Adoptium API v3](https://api.adoptium.net/)
- [Eclipse Temurin licensing FAQ](https://adoptium.net/docs/faq)
