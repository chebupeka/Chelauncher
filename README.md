# Chelauncher

Лаунчер Minecraft для Windows с отдельными сборками, автоматической установкой Java и каталогом модов.

[**Загрузчик для Windows**](https://github.com/chebupeka/Chelauncher/releases/latest/download/Chelauncher-Downloader.exe) · [Скачать установщик напрямую](https://github.com/chebupeka/Chelauncher/releases/latest/download/Chelauncher-Setup.exe) · [Все версии](https://github.com/chebupeka/Chelauncher/releases)

[Новое в Chelauncher 0.4.0](docs/release-notes.md) · [Миры и копии](docs/desktop-0.3.md#как-вернуть-мир) · [Друзья](docs/desktop-0.3.md#игра-с-друзьями) · [CJAVA в игре](docs/performance-lab.md#помощник-cjava-в-игре)

## Призма и Legacy

В **Настройки → Оформление лаунчера** выберите один из двух вариантов. Лаунчер запоминает выбор между запусками.

[Попробовать оба оформления без установки](https://github.com/chebupeka/Chelauncher/releases/download/v0.4.0/Chelauncher-Preview.zip) · Распакуйте архив и откройте `Preview.html`. В нём запуск игры имитируется. В `Review.html` можно сравнить переходы по кадрам.

| [Призма](docs/prism.md) | [Legacy](docs/images/legacy.png) |
| --- | --- |
| ![Чёрная дыра и кнопка «Играть»](docs/images/prism.png) | ![Лес, боковая панель и библиотека сборок](docs/images/legacy.png) |
| По умолчанию. Три галактики, кнопка «Играть» внизу и полёт сквозь призму при запуске. | Классический лесной фон, боковая панель и сборки на главном экране. |

## Установка

1. Запустите [Chelauncher-Downloader.exe](https://github.com/chebupeka/Chelauncher/releases/latest/download/Chelauncher-Downloader.exe). Он скачает установщик, сверит размер и SHA-256 и откроет его. Поддерживаются Windows 10 и 11 (x64).
2. Откройте **Chelauncher** через меню «Пуск». Выберите ник и версию Minecraft. Лаунчер загрузит Java и игровые файлы при первом запуске.

При обрыве связи нажмите **Повторить** в [окне загрузчика](docs/images/downloader.png). Если GitHub временно ограничил запросы, нажмите **Открыть GitHub** и выберите [Chelauncher-Setup.exe](https://github.com/chebupeka/Chelauncher/releases/latest/download/Chelauncher-Setup.exe) на странице релиза. Достаточно одного из этих файлов.

В релизной сборке доступен каталог Modrinth. Для поиска через CurseForge и генерации модпаков через OpenRouter нужны локальные ключи при сборке.

## Ванильный Minecraft

В «Играть» рядом с Vanilla или в «Настройки → Ванильный Minecraft» выберите **Legacy Java** (по умолчанию) или **CJAVA**. CJAVA включает профиль Chelauncher для встроенной Java, ускоренную повторную проверку ресурсов и оптимизацию отрисовки на совместимых версиях. Замер FPS включается отдельно для обоих режимов.

[Как сравнить режимы, результаты и ограничения](docs/vanilla-optimization.md) · [Сборка и проверка агента](mods/vanilla-optimizer/README.md)

## Инструменты сборки

Откройте **…** на сборке или щёлкните правой кнопкой мыши. В меню доступны «Играть с друзьями» (Together), обложка, экспорт `.mrpack` и «Производительность». Для Together по умолчанию выбран офлайн-профиль. В [Together](docs/launcher-features.md#together) выберите **Через интернет** и создайте именной код для друга. VPN и проброс портов не нужны. Для игры дома есть отдельный режим **Локальная сеть**. У режима с проверкой Microsoft отдельный мир. В разделе модов можно выбрать версии, проверить обновления и зависимости, сравнить сборки и установить JAR перетаскиванием. В профиле игрока доступен гардероб с редактором.

[Диагностика, моды, обмен, сервер и гардероб](docs/launcher-features.md) · [Оптимизатор и бенчмарк](docs/performance-lab.md)

## О проекте

Chelauncher is a desktop Minecraft launcher and isolated instance manager. The project is being built as a native Rust core with a small Tauri UI. The UI only calls application services; Minecraft installation, dependency resolution, downloads, storage and launch planning live outside the frontend.

The current repository supports Vanilla, Fabric, Quilt, Forge and NeoForge instances, offline identity, official Minecraft installation, shared assets/libraries, automatic Java selection and persistent SQLite state. Fabric and Quilt come from their metadata services; Forge (1.13 and newer) and NeoForge are installed by running their official installer with `--installClient` into the shared Minecraft folder, after which the generated version file supplies the libraries and arguments. The content catalog searches CurseForge and Modrinth together (a project published on both is shown once): mods, CurseForge and Modrinth modpacks, resource packs, shader packs and maps. When a mod or one of its required dependencies has no fitting or downloadable file on one site, the same project is looked up by name on the other site and installed from there; installed mods are recognized across both sites, so a dependency is never added twice.

## Development

Prerequisites:

- Rust stable (1.91 or newer)
- Node.js 24
- pnpm 11.19.0
- Windows WebView2 (preinstalled on Windows 11)

Commands:

```powershell
cargo test --workspace
pnpm install
pnpm dev
```

Run `pnpm launcher:build` from the repository root to build the local `Chelauncher.exe`. The Windows installer and the downloader use the [release process](docs/releasing.md).

Run `Chelauncher.exe --self-check` to verify the packaged UI on Windows. The check starts a hidden WebView2 with a temporary profile and SQLite database. It succeeds after React loads the bundled UI and reads profiles, instances and settings through Tauri IPC. Exit status 1 reports a failure reading the local data, and 2 means the interface did not respond within 90 seconds of WebView creation. In PowerShell, inspect `(Start-Process -FilePath .\Chelauncher.exe -ArgumentList '--self-check' -WindowStyle Hidden -Wait -PassThru).ExitCode`. Normal startup does not use this temporary profile.

Architecture and milestone decisions are documented in [`docs/architecture.md`](docs/architecture.md).

## Credentials

CurseForge connects automatically using a launcher key embedded during compilation. There is no API-key field or connection setup in the UI. Existing local credential settings are not read.

For local builds, put `CHELAUNCHER_CURSEFORGE_API_KEY=<approved key>` in the ignored repository-root `.env.curseforge` file, or supply the variable in the build environment. The build writes the credential directly into ignored build output and embeds it into the executable, without printing it to build logs. Embedded desktop credentials are extractable, so keep builds with local credentials on your machine. The release workflow sets `CHELAUNCHER_PUBLIC_BUILD=1` to omit both credentials.

Downloads send the API key in a sensitive `x-api-key` header to the official HTTPS CurseForge CDN, as required by the [current download authentication contract](https://blog.curseforge.com/introducing-api-key-authentication-for-curseforge-file-downloads/). Projects that do not expose a permitted download URL return a clear manual-action message; CDN links are never synthesized.

The AI modpack generator (sidebar «ИИ-сборка») asks a free OpenRouter model for a Fabric mod list, matches every suggestion to a CurseForge project with a file for the chosen Minecraft version, and installs the selected mods with their required dependencies into a new Fabric instance. Put `CHELAUNCHER_OPENROUTER_API_KEY=<key>` in the ignored `.env.openrouter` file or the build environment; it is embedded the same way as the CurseForge key. Only zero-priced text models are offered, with `openrouter/free` routing to whichever one is available; when a model is busy or answers badly, up to three free models are tried. Without the key the generator page explains that it is unavailable. `cargo test -p chelauncher-content live_generation -- --ignored --nocapture` runs the whole flow against the real services when both keys are set in the environment.

The **Играть** home screen lists all official Minecraft versions, including releases, snapshots, alpha and beta, plus **Fabric**, **Forge**, **NeoForge** and **Quilt** entries for every release each loader supports. Choose a nickname and version, then press **Играть**; no library instance is created. The chosen version is remembered, game files, Java and the stable loader build are installed automatically, and each version keeps its own saves and settings under `minecraft/play/<version>/minecraft` (`play/<loader>-<version>/minecraft` with a loader). **Папка** opens that game folder. **Починить** (also on every instance) re-checks game files, Java, the loader and tracked mods against their hashes and downloads anything missing or damaged, without starting the game.

While the game is prepared a bar shows the current step, the share of files done, downloaded megabytes and speed, with **Отмена** to stop. The launcher window hides when Minecraft starts and returns when it exits. If the game exits with an error, a dialog names a recognized cause (memory, Java version, incompatible or conflicting mods, graphics driver) and shows the last lines of the crash report or log, with **Открыть лог** and **Скопировать**.

For Legacy Java and modded instances, settings pick game memory from installed RAM by default (8 GB → 4 GB, 16 GB → 10 GB, 32 GB and more → 12 GB) or use a manual value, and set the game window size, fullscreen and extra Java arguments for every launch. An offline profile can carry a PNG skin (64×64 or 64×32, classic or slim); it is shown as a rotating 3D model in the profile menu and shows in vanilla and in every Forge, Fabric, NeoForge and Quilt game. Before a modded game starts the launcher puts `CustomSkinLoader` from Modrinth into its `mods` (as `chelauncher-…jar`, unless the player has their own copy there, enabled or not; then the launcher's copy is removed), copies the skin to `CustomSkinLoader/LocalSkin/skins/<nickname>.png` and puts its own source first in the mod's load list with the profile's arm model, so a nickname taken on Mojang or a skin site still shows the launcher skin. Without the network the game starts without the mod. Vanilla cannot load mods, so a vanilla game with a profile skin gets [authlib-injector](https://github.com/yushijinhun/authlib-injector) (downloaded from its official site with a SHA-256 check and kept in `runtime/authlib-injector`) as a Java agent pointed at a small Yggdrasil-compatible server the launcher runs on `127.0.0.1` for as long as the game is open: it hands out the player's profile with the skin and arm model, signed by an RSA key kept in `profiles/skin-server-key.pem`, and the skin PNG itself. The skin is visible only to the player, not to others on a server. Vanilla starts without the skin agent if no profile skin is selected. The optional CJAVA profile and frame measurements are independent of skins.

**FPS boost** (on every modded instance, and offered when creating one) installs the optimization set curated by Miha1ych for his video «ВАМ ВРАЛИ ОБ ОПТИМИЗАЦИИ МАЙНКРАФТ»: one render core for the loader (Sodium on Fabric/Quilt; Sodium, Embeddium or Rubidium on NeoForge; Embeddium or Rubidium on Forge) plus Lithium, FerriteCore, EntityCulling, ImmediatelyFast, ModernFix, Krypton, Starlight, More Culling (with the Cloth Config it needs, which its Modrinth page does not always list; More Culling is taken back if Cloth Config cannot be installed) and Async Particles. Every mod is checked for the instance's version and loader and silently skipped when it has no build. The **Дополнительно** block adds the author's optional mods by ticks (C2ME, Dynamic FPS, ScalableLux — which then replaces Starlight — Cull Leaves, BadOptimizations, MemoryLeakFix, Let Me Despawn, Exordium, Voxy and Sodium Extra or its port for the chosen core). Voxy is a beta that accepts only the exact Sodium builds it names, so it is installed only in a build made for the Sodium in the instance and otherwise skipped with the reason. The render core can be switched to VulkanMod on Fabric, Quilt and NeoForge (its NeoForge ports count as VulkanMod); it has no Forge build, and where it has no build the usual core is installed instead. With VulkanMod, ImmediatelyFast, Exordium and More Culling are skipped as incompatible. Render cores are never mixed: a core already in the instance is kept, and any mod that would pull in another core (such as Voxy, which needs Sodium, next to VulkanMod) is skipped and reported. The choices are remembered. It also launches that instance with a client G1 profile (`MaxGCPauseMillis=50`, `G1NewSizePercent=20`, `G1ReservePercent=20`, `ParallelRefProcEnabled`, plus `G1HeapRegionSize=16M` from 8 GB) instead of the server-oriented Aikar flags; a garbage collector chosen in the Java arguments setting takes precedence.

Open **Моды** on a Fabric, Quilt, Forge or NeoForge instance. **В сборке** lists installed mods with local icons, versions and dependency links. Search with **Ctrl+F** by name, mod ID, version or filename. Filter the list by state or dependency, switch layouts, or open a card for details. These controls also work offline. Files copied directly to the mods folder are shown read-only when their metadata is recognized. The launcher can disable its own files (renamed to `.jar.disabled`), remove them together with unused automatic dependencies, or update them with **Обновить все**.

**Каталог** filters projects by the selected Minecraft version and loader. **Добавить** chooses a compatible release. Use the layers button to choose a file. **Добавлено** covers existing projects and accepted requests, including matches across Modrinth and CurseForge. An unsuccessful request restores the action and reports the error. Installation checks required client dependencies from the catalog and supported loader metadata recursively. It reuses installed and embedded libraries, verifies the IDs of libraries found by name, and keeps disabled mods disabled. A missing required library stops installation before any changes reach the instance. Optional and server-only JAR requirements are skipped. Modpacks keep their specified files and author overrides. Automatic recovery after forced termination and importing restricted files remain future work.

For a reproducible UI check, run `pnpm --dir apps/desktop build`, make Playwright available to Node, and run `node scripts/check-mods-ui.cjs`. The script starts its own local server with a simulated Tauri bridge and saves screenshots under `artifacts/mods-ui`. It can also use a local test fixture via `CHELAUNCHER_TEST_INSTANCE` and `CHELAUNCHER_TEST_PREVIEWS`. The desktop checks default to Microsoft Edge, with `CHELAUNCHER_TEST_BROWSER` and `CHELAUNCHER_TEST_SCALE` available for other setups. For the parallel install and retry scenarios, start the Vite server and run `node scripts/check-launcher-ui.cjs --mods-only`. The vanilla profile has a separate `scripts/check-vanilla-ui.cjs` check.

The desktop feature checks use the built frontend. Run `node scripts/check-features-ui.cjs` to exercise the optimizer, benchmark, local collections, cover, .mrpack, server controls, mod tools and crash actions with a simulated IPC bridge. The full `node scripts/check-launcher-ui.cjs` route also covers quick play, empty profiles, repair and creation. Set `CHELAUNCHER_TEST_URL` to the local UI server for that script. The Rust suite uses a temporary SQLite database, real IPC dispatch, ZIP archives and a disposable child process for server shutdown.

To test a local pack without contacting a catalog, set `CHELAUNCHER_TEST_INSTANCE` to the directory containing its `instance.json` and run `cargo test --workspace --locked local_instance_export_import -- --ignored --nocapture`. The test copies active JARs into a temporary directory, exports and imports a private archive, compares their bytes and runs the server-side mod filter. It never starts Minecraft. To recheck the two pinned installer files online, run `cargo test --workspace --locked pinned_installers_match_provider_files -- --ignored`.
