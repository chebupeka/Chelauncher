// Run against the local Vite server with Playwright available in NODE_PATH.
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const { chromium } = require("playwright");

const baseUrl = process.env.CHELAUNCHER_TEST_URL || "http://127.0.0.1:1420";
const output = path.join(__dirname, "../artifacts/ui-checks");

function mockLauncher({ empty = false, noProfile = false, versionFailure = false } = {}) {
  const profile = { profileId: "profile", nickname: "Alex", skinModel: "CLASSIC" };
  const makeInstance = (id, displayName, minecraftVersion, loaderType = "FABRIC") => ({
    id, displayName, minecraftVersion, loader: { loaderType, version: loaderType === "FABRIC" ? "0.16.0" : null }, state: "READY", managedMods: [], updatedAt: new Date(0).toISOString(),
  });
  const state = window.launcherTest = {
    calls: [],
    instances: empty ? [] : [makeInstance("first", "Первая", "1.20.1"), makeInstance("second", "Вторая", "1.21.1"), makeInstance("vanilla", "Без модов", "1.21.1", "VANILLA")],
    failVersions: versionFailure,
    failInstall: true,
    activeInstalls: 0,
    maxActiveInstalls: 0,
    crashNext: false,
    launchOptions: null,
    assets: [],
  };
  const projects = [
    { projectId: "100", name: "Sodium" },
    { projectId: "200", name: "Несовместимый" },
    { projectId: "300", name: "Повторная попытка" },
  ].map(project => ({ ...project, provider: "curseforge", kind: "MOD", summary: "Мод для проверки установки в выбранную сборку.", iconUrl: null, projectUrl: null, downloadCount: 123456 }));
  projects.push({ projectId: "AANobbMI", name: "Только на Modrinth", provider: "modrinth", kind: "MOD", summary: "Мод, которого нет на CurseForge.", iconUrl: null, projectUrl: null, downloadCount: 500 });
  const packs = [{ projectId: "pack1", name: "Faithful", provider: "modrinth", kind: "RESOURCE_PACK", summary: "Ресурспак.", iconUrl: null, projectUrl: null, downloadCount: 900 }];
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args = {}) {
      state.calls.push({ command, args });
      if (command === "list_profiles") return noProfile ? [] : [profile];
      if (command === "create_offline_profile") return { ...profile, nickname: args.nickname };
      if (command === "list_instances") return structuredClone(state.instances);
      if (command === "get_settings") return { memoryMib: 4096, memoryAuto: true, gameWindow: { width: null, height: null, fullscreen: false }, extraJvmArgs: [] };
      if (command === "system_memory") return { totalMib: 16_200, recommendedMib: 10_240 };
      if (command === "launch_progress") return { stage: "MINECRAFT", filesPlanned: 200, filesDone: 50, bytesReceived: 4_000_000 };
      if (command === "set_launch_options") { state.launchOptions = args.options; return { memoryMib: args.options.memoryMib, ...args.options }; }
      if (command === "finish_startup") return;
      if (command === "curseforge_configured") return true;
      if (command === "list_minecraft_versions") {
        if (state.failVersions) throw new Error("Версии временно недоступны");
        return [
          { id: "24w14a", releaseType: "snapshot", releasedAt: "2024-04-03T00:00:00Z" },
          { id: "1.21.1", releaseType: "release", releasedAt: "2024-08-08T00:00:00Z" },
          { id: "1.20.1", releaseType: "release", releasedAt: "2023-06-12T00:00:00Z" },
          { id: "1.12.2", releaseType: "release", releasedAt: "2017-09-18T00:00:00Z" },
          { id: "b1.7.3", releaseType: "old_beta", releasedAt: "2011-07-08T00:00:00Z" },
          { id: "a1.2.6", releaseType: "old_alpha", releasedAt: "2010-12-03T00:00:00Z" },
        ];
      }
      if (command === "list_loader_versions") return [{ version: "0.17.0", stable: false }, { version: "0.16.0", stable: true }];
      if (command === "loader_game_versions") return { FABRIC: ["1.21.1", "1.20.1"], FORGE: ["1.20.1"], NEO_FORGE: ["1.21.1"], QUILT: ["1.21.1", "1.20.1"] }[args.loaderType];
      if (command === "fps_boost_mods") return {
        engines: [{ id: "AUTO", name: "Sodium", note: "Новое ядро рендера." }, { id: "VULKAN", name: "VulkanMod", note: "Рендер на Vulkan." }],
        core: [{ id: "lithium", name: "Lithium", note: "" }],
        extras: [{ id: "dynamic-fps", name: "Dynamic FPS", note: "Снижает нагрузку в свёрнутом окне." }, { id: "engine-extra", name: "Sodium Extra", note: "" }],
      };
      if (command === "install_fps_boost") {
        await new Promise(resolve => setTimeout(resolve, 200));
        const target = state.instances.find(instance => instance.id === args.instanceId);
        target.overrides = { performanceFlags: true };
        target.updatedAt = new Date().toISOString();
        state.boosts = [...(state.boosts ?? []), args.options];
        return { instance: structuredClone(target), engine: "Sodium", installed: ["Sodium", "Lithium"], alreadyPresent: [], unavailable: ["Voxy"], skipped: [], failed: [] };
      }
      if (command === "repair_game") { await new Promise(resolve => setTimeout(resolve, 300)); return { checkedMods: 2, downloadedBytes: 3 * 1024 * 1024 }; }
      if (command === "install_content_asset") { state.assets.push(args); return "Faithful"; }
      if (command === "launch_version" || command === "launch_instance") {
        await new Promise(resolve => setTimeout(resolve, 600));
        if (state.crashNext) {
          state.crashNext = false;
          return { success: false, code: -1, logFile: "C:/logs/crash.txt", crashHint: "Игре не хватило памяти. Увеличьте объём памяти в настройках.", logTail: ["java.lang.OutOfMemoryError: Java heap space"] };
        }
        return { success: true, code: 0 };
      }
      if (command === "set_mod_enabled" || command === "remove_mod") {
        const target = state.instances.find(instance => instance.id === args.instanceId);
        if (command === "remove_mod") target.managedMods = target.managedMods.filter(mod => mod.id !== args.modId);
        else target.managedMods.forEach(mod => { if (mod.id === args.modId) mod.enabled = args.enabled; });
        target.updatedAt = new Date().toISOString();
        return structuredClone(target);
      }
      if (command === "create_instance") {
        const instance = makeInstance("created", args.displayName, args.minecraftVersion, args.loaderType);
        state.instances.push(instance);
        return structuredClone(instance);
      }
      if (command === "search_content") {
        const items = args.query.kind === "MOD" ? projects : args.query.kind === "RESOURCE_PACK" ? packs : [];
        return { items, page: args.query.page, pageSize: 20, totalCount: items.length };
      }
      if (command === "list_content_files") {
        const file = (fileId, channel, minecraftVersion = args.minecraftVersion, loader = args.loader) => ({
          provider: "curseforge", projectId: args.projectId, fileId, displayName: `Файл ${fileId}`, filename: `${fileId}.jar`, channel,
          minecraftVersions: [minecraftVersion], loaders: [loader], downloadUrl: "https://example.invalid/mod.jar",
        });
        if (args.projectId === "200") return [file("9999", "RELEASE", "1.19.4")];
        return [file("9999", "RELEASE", args.minecraftVersion, "FORGE"), file("900", "BETA"), file("700", "RELEASE"), file("800", "RELEASE")];
      }
      if (command === "install_content_mod" || command === "install_curseforge_mod") {
        if (args.projectId === "200") throw new Error("Для «Несовместимый» нет версии под Minecraft ни на CurseForge, ни на Modrinth.");
        state.maxActiveInstalls = Math.max(state.maxActiveInstalls, ++state.activeInstalls);
        await new Promise(resolve => setTimeout(resolve, 100));
        state.activeInstalls--;
        if (args.projectId === "300" && state.failInstall) { state.failInstall = false; throw new Error("Сеть временно недоступна"); }
        const target = state.instances.find(instance => instance.id === args.instanceId);
        target.updatedAt = new Date().toISOString();
        target.managedMods.push({ id: `mod-${args.projectId}`, projectId: args.provider === "modrinth" ? null : Number(args.projectId), modrinthProjectId: args.provider === "modrinth" ? args.projectId : undefined, projectName: projects.find(project => project.projectId === args.projectId).name, fileId: args.fileId ? Number(args.fileId) : 800, displayName: projects.find(project => project.projectId === args.projectId).name, filename: `${args.projectId}.jar`, enabled: true });
        return structuredClone(target);
      }
      throw new Error(`Unexpected command: ${command}`);
    },
  };
}

async function main() {
  await fs.mkdir(output, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge" });
  const failures = [];
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 820 }, reducedMotion: "reduce" });
    await context.addInitScript(mockLauncher, {});
    const page = await context.newPage();
    page.on("pageerror", error => failures.push(error.message));
    await page.goto(baseUrl);
    const version = page.getByRole("combobox", { name: "Версия для быстрого запуска" });
    await version.waitFor();
    await page.waitForFunction(() => document.querySelector(".quick-version select").value === "1.21.1");
    await page.waitForFunction(() => document.querySelectorAll(".quick-version optgroup").length === 8);
    assert.deepEqual(await version.locator('optgroup[label="С модами · Fabric"] option').allTextContents(), ["Fabric 1.21.1", "Fabric 1.20.1"], "Fabric is offered only for releases it supports");
    assert.deepEqual(await version.locator('optgroup[label="С модами · Forge"] option').allTextContents(), ["Forge 1.20.1"]);
    assert.deepEqual(await version.locator('optgroup[label="С модами · NeoForge"] option').allTextContents(), ["NeoForge 1.21.1"]);
    assert.deepEqual(await version.locator('optgroup[label="С модами · Quilt"] option').allTextContents(), ["Quilt 1.21.1", "Quilt 1.20.1"]);
    await page.screenshot({ path: path.join(output, "quick-play.png") });
    await version.selectOption("forge:1.20.1");
    await page.getByRole("button", { name: "Починить", exact: true }).click();
    await page.getByText("Forge 1.20.1: проверены игра, Java и загрузчик, модов: 2 — скачано заново 3 МБ.", { exact: true }).waitFor();
    assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "repair_game"))).args, { instanceId: null, minecraftVersion: "1.20.1", loaderType: "FORGE", profileId: "profile" });
    await version.selectOption("b1.7.3");
    await page.getByRole("button", { name: "Играть", exact: true }).last().click();
    await page.waitForFunction(() => window.launcherTest.calls.some(call => call.command === "launch_version"));
    assert.equal(await page.getByRole("button", { name: "Запуск…", exact: true }).isDisabled(), true);
    const progress = page.getByRole("status", { name: "Подготовка игры" });
    await progress.getByText("Загрузка Minecraft · 25%").waitFor();
    assert.equal(await progress.getByRole("button", { name: "Отмена" }).isEnabled(), true, "Preparation can be cancelled");
    await page.screenshot({ path: path.join(output, "launch-progress.png") });
    await page.getByText("Minecraft b1.7.3: игра завершена", { exact: true }).waitFor();
    const quickCalls = await page.evaluate(() => window.launcherTest.calls);
    assert.equal(quickCalls.some(call => call.command === "create_instance"), false, "Quick launch must not create an instance");
    assert.deepEqual(quickCalls.find(call => call.command === "launch_version").args, { minecraftVersion: "b1.7.3", loaderType: "VANILLA", profileId: "profile" });
    await version.selectOption("fabric:1.21.1");
    await page.getByRole("button", { name: "Играть", exact: true }).last().click();
    await page.getByText("Fabric 1.21.1: игра завершена", { exact: true }).waitFor();
    assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "launch_version"))).at(-1).args, { minecraftVersion: "1.21.1", loaderType: "FABRIC", profileId: "profile" });
    await version.selectOption("b1.7.3");
    await page.reload();
    await page.waitForFunction(() => document.querySelector(".quick-version select").value === "b1.7.3");

    await page.getByRole("button", { name: "Создать сборку", exact: true }).click();
    const create = page.getByRole("dialog", { name: "Создать сборку", exact: true });
    await create.getByLabel("Название сборки").fill("Моя сборка");
    assert.equal(await create.getByRole("checkbox", { name: /Сразу включить FPS boost/ }).isChecked(), true, "FPS boost is offered by default for modded instances");
    await create.getByText("Sodium, Lithium, FerriteCore и другие моды", { exact: false }).waitFor();
    await create.getByText("Ядро рендера и дополнительные моды", { exact: true }).click();
    await create.getByRole("checkbox", { name: "Dynamic FPS", exact: true }).check();
    await page.screenshot({ path: path.join(output, "create-boost.png") });
    assert.equal(await create.getByLabel("Имя папки").count(), 0);
    await create.getByRole("button", { name: "Создать сборку", exact: true }).click();
    await create.waitFor({ state: "hidden" });
    const creation = await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "create_instance"));
    assert.equal(creation.args.loaderType, "FABRIC");
    assert.equal(creation.args.loaderVersion, "0.16.0", "Stable Fabric must be selected automatically");
    assert.match(creation.args.directoryName, /^Pack-/);
    await page.getByText("FPS boost для «Моя сборка» — поставлено: Sodium, Lithium; нет под эту версию: Voxy. Флаги Java для плавных кадров включены.", { exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "FPS boost ✓", exact: true }).count(), 1);
    assert.deepEqual(await page.evaluate(() => window.launcherTest.boosts[0]), { engine: "AUTO", extras: ["dynamic-fps"] });
    await page.getByRole("button", { name: "FPS boost ✓", exact: true }).click();
    const boost = page.getByRole("dialog", { name: "FPS boost" });
    assert.equal(await boost.getByRole("checkbox", { name: "Dynamic FPS", exact: true }).isChecked(), true, "The extras choice is remembered");
    await boost.getByRole("radio", { name: /VulkanMod/ }).check();
    await boost.getByText("С VulkanMod шейдеры не работают", { exact: false }).waitFor();
    assert.equal(await boost.getByRole("checkbox", { name: "VulkanMod Extra", exact: true }).count(), 1);
    await page.screenshot({ path: path.join(output, "fps-boost.png") });
    await boost.getByRole("button", { name: "Установить", exact: true }).click();
    await page.waitForFunction(() => window.launcherTest.boosts.length === 2);
    assert.deepEqual(await page.evaluate(() => window.launcherTest.boosts[1]), { engine: "VULKAN", extras: ["dynamic-fps"] });
    await page.getByRole("button", { name: "Добавить моды в сборку Моя сборка", exact: true }).click();
    await page.getByRole("button", { name: "Добавить Sodium", exact: true }).waitFor();
    assert.equal(await page.getByRole("combobox", { name: "Сборка для добавления модов" }).inputValue(), "created");
    const search = await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "search_content").at(-1));
    assert.equal(search.args.query.minecraftVersion, "1.21.1");
    assert.equal(search.args.query.loader, "FABRIC");
    await page.getByRole("button", { name: "Добавить Sodium", exact: true }).click();
    await page.getByRole("button", { name: "Sodium уже установлен", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "Sodium уже установлен", exact: true }).isDisabled(), true);
    assert.equal(await page.getByRole("dialog").count(), 0, "One click must install without another dialog");
    const install = await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "install_content_mod"));
    assert.deepEqual(install.args, { instanceId: "created", provider: "curseforge", projectId: "100", fileId: null }, "The core picks the file for the chosen instance");
    await page.getByText("Моды в сборке · 1", { exact: true }).click();
    await page.locator(".installed-mods li").getByText("Sodium", { exact: true }).waitFor();
    await page.screenshot({ path: path.join(output, "mods.png") });

    await page.getByRole("button", { name: "Добавить Несовместимый", exact: true }).click();
    await page.getByRole("alert").filter({ hasText: "ни на CurseForge, ни на Modrinth" }).waitFor();
    await page.getByRole("button", { name: "Добавить Повторная попытка", exact: true }).click();
    await page.getByRole("alert").filter({ hasText: "Сеть временно недоступна" }).waitFor();
    await page.getByRole("button", { name: "Добавить Повторная попытка", exact: true }).click();
    await page.getByRole("button", { name: "Повторная попытка уже установлен", exact: true }).waitFor();
    await page.getByRole("combobox", { name: "Сборка для добавления модов" }).selectOption("second");
    await page.getByRole("button", { name: "Добавить Sodium", exact: true }).waitFor();
    await page.locator(".catalog-card").filter({ hasText: "Sodium" }).getByRole("button", { name: "Выбрать другую версию" }).click();
    assert.equal(await page.getByRole("combobox", { name: "Установить в сборку" }).inputValue(), "second", "Manual file selection must preserve the chosen target");
    await page.getByRole("button", { name: "Отмена", exact: true }).click();
    await page.getByRole("button", { name: "Добавить Sodium", exact: true }).click();
    await page.getByRole("button", { name: "Добавить Повторная попытка", exact: true }).click();
    await page.getByRole("button", { name: "Sodium уже установлен", exact: true }).waitFor();
    await page.getByRole("button", { name: "Повторная попытка уже установлен", exact: true }).waitFor();
    assert.equal(await page.evaluate(() => window.launcherTest.maxActiveInstalls), 2, "Mods must install in parallel without waiting for each other");
    await page.getByText("Моды в сборке · 2", { exact: true }).click();
    await page.getByRole("checkbox", { name: "Выключить Sodium" }).click();
    await page.getByRole("checkbox", { name: "Включить Sodium" }).waitFor();
    assert.equal(await page.getByRole("checkbox", { name: "Включить Sodium" }).isChecked(), false);
    await page.getByRole("button", { name: "Удалить Повторная попытка" }).click();
    await page.locator(".mod-remove-confirm").getByRole("button", { name: "Удалить", exact: true }).click();
    await page.getByText("Моды в сборке · 1", { exact: true }).waitFor();
    assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "remove_mod"))).map(call => call.args), [{ instanceId: "second", modId: "mod-300" }]);
    await page.screenshot({ path: path.join(output, "mods-manage.png") });
    await page.getByRole("button", { name: "Добавить Только на Modrinth", exact: true }).click();
    await page.getByRole("button", { name: "Только на Modrinth уже установлен", exact: true }).waitFor();
    assert.equal((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "install_content_mod"))).at(-1).args.provider, "modrinth");
    await page.getByLabel("Категории каталога").getByRole("button", { name: "Ресурспаки", exact: true }).click();
    await page.getByRole("button", { name: "Установить Faithful", exact: true }).click();
    await page.getByText("«Faithful» установлен:", { exact: false }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.launcherTest.assets[0]), { instanceId: "created", minecraftVersion: null, loaderType: null, provider: "modrinth", projectId: "pack1", fileId: null });
    assert.equal(await page.getByRole("button", { name: "Faithful установлен", exact: true }).isDisabled(), true);
    await page.screenshot({ path: path.join(output, "catalog-packs.png") });

    await page.getByRole("navigation").getByRole("button", { name: "Сборки", exact: true }).click();
    await page.evaluate(() => { window.launcherTest.crashNext = true; });
    await page.locator(".hero-actions").getByRole("button", { name: "Играть", exact: true }).click();
    const crash = page.getByRole("alertdialog", { name: "Игра вылетела" });
    await crash.getByText("Игре не хватило памяти", { exact: false }).waitFor();
    await crash.getByText("java.lang.OutOfMemoryError: Java heap space").waitFor();
    assert.equal(await crash.getByRole("button", { name: "Открыть лог" }).count(), 1);
    await page.screenshot({ path: path.join(output, "crash.png") });
    await crash.getByRole("button", { name: "Понятно" }).click();
    await crash.waitFor({ state: "hidden" });

    await page.getByRole("navigation").getByRole("button", { name: "Настройки", exact: true }).click();
    await page.getByText("В компьютере 16 ГБ ОЗУ", { exact: false }).waitFor();
    assert.match(await page.locator(".settings-card").first().locator(".memory-value").innerText(), /^10\s*ГБ$/);
    await page.getByLabel("Ширина").fill("1280");
    await page.getByLabel("Высота").fill("720");
    await page.locator(".settings-card").nth(1).getByRole("button", { name: "Сохранить" }).click();
    await page.getByText("Настройки запуска сохранены", { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.launcherTest.launchOptions), { memoryAuto: true, memoryMib: 4096, gameWindow: { width: 1280, height: 720, fullscreen: false }, extraJvmArgs: [] });
    await page.screenshot({ path: path.join(output, "settings.png") });

    await page.getByRole("button", { name: "Играть", exact: true }).first().click();
    await page.setViewportSize({ width: 860, height: 600 });
    await page.screenshot({ path: path.join(output, "quick-play-small.png") });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth), false);

    const emptyContext = await browser.newContext({ viewport: { width: 1280, height: 820 } });
    await emptyContext.addInitScript(mockLauncher, { empty: true, noProfile: true, versionFailure: true });
    const emptyPage = await emptyContext.newPage();
    emptyPage.on("pageerror", error => failures.push(error.message));
    await emptyPage.goto(baseUrl);
    await emptyPage.getByRole("alert").filter({ hasText: "Версии временно недоступны" }).waitFor();
    await emptyPage.evaluate(() => { window.launcherTest.failVersions = false; });
    await emptyPage.getByRole("button", { name: "Повторить загрузку версий", exact: true }).click();
    await emptyPage.waitForFunction(() => document.querySelector(".quick-version select").value === "1.21.1");
    await emptyPage.getByRole("button", { name: "Играть", exact: true }).last().click();
    await emptyPage.getByLabel("Ваш никнейм").count().then(async count => {
      const input = count ? emptyPage.getByLabel("Ваш никнейм") : emptyPage.locator("#nickname");
      await input.fill("Player");
    });
    await emptyPage.getByRole("button", { name: "Сохранить профиль" }).click();
    await emptyPage.getByRole("button", { name: "Каталог", exact: true }).click();
    await emptyPage.getByRole("button", { name: "Моды", exact: true }).click();
    await emptyPage.getByText("Сначала создайте свою сборку с модами.", { exact: true }).waitFor();
    assert.equal(await emptyPage.getByRole("button", { name: "Добавить Sodium", exact: true }).isDisabled(), true);
    assert.deepEqual(failures, [], "No uncaught browser errors");
    console.log("UI checks passed: all version types, remembered choice, launch without instance, simple creation, correct mod target, stable file selection, duplicate prevention, parallel installs, Fabric/Forge/NeoForge/Quilt quick launch, repair, FPS boost, Modrinth mods, resource packs, launch progress, mod toggle and removal, crash dialog, auto memory and window settings, incompatibility, retry, manual selection, empty state, profile setup, small window.");
    console.log(`Screenshots: ${output}`);
  } finally {
    await browser.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
