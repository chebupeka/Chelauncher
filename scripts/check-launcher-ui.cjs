// With Playwright on NODE_PATH, pass --dist for the built UI, or use the local Vite server.
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const { chromium } = require("playwright");

const { serveDist } = require("./check-mods-ui.cjs");
const output = path.join(__dirname, "../artifacts/ui-checks");

function mockLauncher({ empty = false, noProfile = false, versionFailure = false, generator = false, prism = false } = {}) {
  // This suite exercises the original dock. check-prism-ui covers the default appearance.
  if (!prism) localStorage.setItem("chelauncher.prism.v1", '{"prism":false}');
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
    releases: [],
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
      if (command === "check_connection") return true;
      if (command === "mod_inventory") return [];
      if (command === "list_installed_games") return {versions: [], instanceIds: []};
      if (command === "get_settings") return { memoryMib: 4096, memoryAuto: true, gameWindow: { width: null, height: null, fullscreen: false }, extraJvmArgs: [] };
      if (command === "system_memory") return { totalMib: 16_200, recommendedMib: 10_240 };
      if (command === "launch_progress") return { stage: "MINECRAFT", filesPlanned: 200, filesDone: 50, bytesReceived: 4_000_000 };
      if (command === "set_launch_options") { state.launchOptions = args.options; return { memoryMib: args.options.memoryMib, ...args.options }; }
      if (command === "finish_startup") return;
      if (command === "together_status") return {active:false};
      if (command === "pack_cover") return null;
      if (command === "ai_configured") return generator;
      if (command === "list_ai_models") return [{id:"local/free",name:"Test",contextLength:16384}];
      if (command === "generate_modpack") throw new Error("I/O error: failed to write E:\\Test (os error 112)");
      if (command === "fps_boost_support") return [];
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
        await new Promise(resolve => setTimeout(resolve, 1700));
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
        if (state.pause) await new Promise(resolve => state.releases.push(resolve));
        else await new Promise(resolve => setTimeout(resolve, 100));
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

async function checkModCatalog(page, name, id, version) {
  const button = name => page.getByRole("button", { name, exact: true });
  const clickTab = label => page.locator(".mod-tabs").getByText(label).click();
  const closeNotice = async () => {
    const close = button("Закрыть сообщение");
    if (await close.isVisible()) await close.click();
  };
  await page.locator(".instance-card").filter({hasText: name}).locator(".card-mods").click();
  await button("Добавить Sodium").waitFor();
  const target = page.getByRole("combobox", { name: "Выбрать сборку" });
  assert.equal(await target.inputValue(), id);
  const search = await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "search_content").at(-1));
  assert.equal(search.args.query.minecraftVersion, version);
  assert.equal(search.args.query.loader, "FABRIC");
  await button("Добавить Sodium").click();
  assert.ok(await button("Добавлено Sodium").isDisabled());
  assert.equal(await page.getByRole("dialog").count(), 0, "One click must install without another dialog");
  const install = await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "install_content_mod"));
  assert.deepEqual(install.args, { instanceId: id, provider: "curseforge", projectId: "100", fileId: null });
  await clickTab("В сборке");
  await button("Сведения о Sodium").waitFor();
  await page.screenshot({path: path.join(output, "mods.png")});
  await clickTab("Каталог");
  await button("Добавить Несовместимый").click();
  await page.getByText(/ни на CurseForge, ни на Modrinth/).waitFor();
  await closeNotice();
  await button("Добавить Повторная попытка").click();
  await page.getByText(/Сеть временно недоступна/).waitFor();
  await closeNotice();
  await button("Добавить Повторная попытка").click();
  await button("Добавлено Повторная попытка").waitFor();
  await page.waitForFunction(() => window.launcherTest.activeInstalls === 0);
  await target.selectOption("second");
  await button("Выбрать версию Sodium").click();
  const selected = page.locator(".project-page .target-bar [aria-checked=true]");
  assert.ok((await selected.innerText()).includes("Вторая"), "Manual selection should keep the selected instance");
  await page.keyboard.press("Escape");

  // Hold both responses. Assertions on the confirmation label must not depend on network timing.
  await page.evaluate(() => {window.launcherTest.pause = true;});
  await button("Добавить Sodium").click();
  await button("Добавить Повторная попытка").click();
  await button("Добавлено Sodium").waitFor();
  await button("Добавлено Повторная попытка").waitFor();
  assert.equal(await page.evaluate(() => window.launcherTest.activeInstalls), 2);
  assert.equal(await page.evaluate(() => window.launcherTest.maxActiveInstalls), 2);
  await page.evaluate(() => {
    const state = window.launcherTest;
    state.pause = false;
    state.releases.reverse().forEach(release => release());
  });
  await clickTab("В сборке");
  await button("Сведения о Повторная попытка").waitFor();
  await button("Сведения о Sodium").waitFor();
  await page.getByRole("switch", { name: "Выключить Sodium" }).click();
  const off = page.getByRole("switch", { name: "Включить Sodium" });
  await off.waitFor();
  assert.equal(await off.isChecked(), false);
  await closeNotice();
  await button("Управление Повторная попытка").click();
  await button("Удалить мод").click();
  await button("Подтвердить удаление").click();
  await page.locator(".mod-inspector").waitFor({state:"detached"});
  await closeNotice();
  assert.equal(await page.locator(".mod-tile").count(), 1);
  assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "remove_mod"))).map(call => call.args), [{ instanceId: "second", modId: "mod-300" }]);
  await page.screenshot({ path: path.join(output, "mods-manage.png") });
  await clickTab("Каталог");
  assert.ok(await button("Добавлено Sodium").isDisabled(), "Disabled mods are still in this pack");
  await button("Добавить Только на Modrinth").click();
  await button("Добавлено Только на Modrinth").waitFor();
  assert.equal((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "install_content_mod"))).at(-1).args.provider, "modrinth");
  await page.getByLabel("Категории каталога").getByRole("radio", { name: "Ресурспаки", exact: true }).click();
  await button("Установить Faithful").click();
  await page.getByText("«Faithful» установлен в", { exact: false }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.launcherTest.assets[0]), { instanceId: id, minecraftVersion: null, loaderType: null, provider: "modrinth", projectId: "pack1", fileId: null });
  assert.equal(await button("Установлен Faithful").isDisabled(), true);
  await page.screenshot({ path: path.join(output, "catalog-packs.png") });
}

async function main() {
  await fs.mkdir(output, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge" });
  const failures = [];
  let server;
  try {
    if (process.argv.includes("--dist")) ({server} = await serveDist("ui-checks"));
    const baseUrl = server ? "http://127.0.0.1:" + server.address().port : process.env.CHELAUNCHER_TEST_URL || "http://127.0.0.1:1420";
    const context = await browser.newContext({ viewport: { width: 1280, height: 820 }, reducedMotion: "reduce" });
    await context.addInitScript(mockLauncher, {});
    const page = await context.newPage();
    page.on("pageerror", error => failures.push(error.message));
    await page.goto(baseUrl);
    if (process.argv.includes("--mods-only")) {
      page.setDefaultTimeout(7500);
      await checkModCatalog(page, "Первая", "first", "1.20.1");
      const empty = await browser.newPage({viewport: {width:860,height:600}, reducedMotion:"reduce"});
      empty.on("pageerror", error => failures.push(error.message));
      empty.setDefaultTimeout(7500);
      await empty.addInitScript(mockLauncher, {empty:true});
      await empty.goto(baseUrl);
      await empty.getByRole("navigation").getByRole("button", {name:"Каталог"}).click();
      await empty.getByRole("radio", {name:"Моды", exact:true}).click();
      await empty.getByText("Чтобы добавить мод, выберите или создайте сборку", {exact:false}).waitFor();
      assert.equal(await empty.getByRole("button", {name:"Добавить Sodium"}).isDisabled(), true);
      assert.equal(await empty.locator(".mod-tabs").getByText("В сборке").isDisabled(), true);
      await empty.locator(".mod-context").getByRole("button", {name:"Создать сборку"}).click();
      await empty.getByRole("dialog").waitFor();
      await empty.close();
      assert.deepEqual(failures, []);
      console.log("Concurrent mod installs, selected pack, conflict, retry, disabled mod detection, empty library and resource packs passed");
      return;
    }
    page.setDefaultTimeout(15000);
    await page.locator(".hud").waitFor();
    assert.equal(await page.getByRole("navigation").getByRole("button",{name:"ИИ-сборка"}).count(),0);
    const ai=await browser.newPage({viewport:{width:980,height:680},reducedMotion:"reduce"});
    ai.setDefaultTimeout(13000);
    ai.on("pageerror",error=>failures.push(error.message));
    await ai.addInitScript(mockLauncher,{generator:true});
    await ai.goto(baseUrl);
    await ai.getByRole("navigation").getByRole("button",{name:"ИИ-сборка"}).click();
    await ai.getByLabel("Во что хочется поиграть?").fill("Драконы и замки");
    assert.equal(await ai.evaluate(()=>window.launcherTest.calls.some(c=>c.command==="list_ai_models")),false);
    await ai.screenshot({path:path.join(output,"generator.png")});
    await ai.getByRole("button",{name:"Выбрать модель"}).click();
    await ai.waitForFunction(()=>window.launcherTest.calls.some(c=>c.command==="list_ai_models"));
    await ai.getByRole("button",{name:"Подобрать моды"}).click();
    await ai.getByText(/На диске мало места/).waitFor();
    assert.equal(await ai.getByText(/os error 112/).isVisible(),false);
    await ai.getByText("Подробнее").click();
    await ai.getByText(/os error 112/).waitFor();
    await ai.close();
    const version = page.locator(".hud .vault-trigger");
    const options = page.locator(".quick-options-button");
    const loader = name => page.locator(".quick-loaders").getByRole("radio", { name, exact: true });
    const quick = page.locator(".hud .play-button");
    const pick = async (engine, value) => {
      await options.click();
      await loader(engine).click();
      await version.click();
      const vault = page.locator(".vault");
      await vault.locator(".vault-search input").fill(value);
      await vault.locator(".vault-layers").getByRole("button", {name: value, exact:true}).click();
      await version.getByText(value,{exact:true}).waitFor();
    };
    await version.getByText("1.21.1",{exact:true}).waitFor();
    for(const [name, expected] of [
      ["Fabric",["1.21.1","1.20.1"]],["Forge",["1.20.1"]],["NeoForge",["1.21.1"]],["Quilt",["1.21.1","1.20.1"]],
      ["Vanilla",["1.21.1","1.20.1","1.12.2","24w14a","b1.7.3","a1.2.6"]]
    ]) {
      await options.click();
      await loader(name).click();
      await version.click();
      const vault = page.locator(".vault");
      await vault.waitFor();
      while (await vault.locator(".dig-button").count()) await vault.locator(".dig-button").first().click();
      assert.deepEqual(await vault.locator(".vault-layers .ore-chip").allTextContents(),expected,name+" filtering");
      await vault.getByRole("button",{name:"Закрыть"}).click();
    }
    await page.screenshot({ path: path.join(output, "quick-play.png") });
    await pick("Forge","1.20.1");
    await options.click();
    await page.locator(".hud .tool-slot").filter({hasText:"Починить файлы"}).click();
    await page.getByText("Forge 1.20.1: скачано заново 3 МБ", { exact: true }).waitFor();
    assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "repair_game"))).args, { instanceId: null, minecraftVersion: "1.20.1", loaderType: "FORGE", profileId: "profile" });
    await pick("Vanilla","b1.7.3");
    await quick.click();
    await page.waitForFunction(() => window.launcherTest.calls.some(call => call.command === "launch_version"));
    await quick.getByText("Загрузка 25%", {exact:true}).waitFor();
    assert.equal(await quick.locator("[role=progressbar]").getAttribute("aria-valuenow"), "25");
    await quick.click();
    const progress = page.locator(".launch-details");
    await progress.getByText("Загрузка Minecraft").waitFor();
    assert.equal(await progress.getByRole("button", { name: "Отменить запуск" }).isEnabled(), true, "Preparation can be cancelled");
    await page.screenshot({ path: path.join(output, "launch-progress.png") });
    await progress.waitFor({state:"hidden"});
    assert.equal(await page.getByText(/игра завершена/).count(), 0);
    const quickCalls = await page.evaluate(() => window.launcherTest.calls);
    assert.equal(quickCalls.some(call => call.command === "create_instance"), false, "Quick launch must not create an instance");
    // Theme selection survives switching off the Minecraft resource pack.
    // A clean classic profile still sends the default drawing and prism=false.
    assert.deepEqual(quickCalls.find(call => call.command === "launch_version").args, {
      minecraftVersion: "b1.7.3", loaderType: "VANILLA", profileId: "profile",
      withoutOptimizations: false, prism: false, prismTheme: "C",
    });
    await pick("Fabric","1.21.1");
    await page.getByRole("button", { name: "Играть", exact: true }).last().click();
    await page.waitForFunction(()=>window.launcherTest.calls.filter(c=>c.command==="launch_version").length===2);
    await page.locator(".play-button:not(.play-busy):enabled").waitFor();
    assert.equal(await page.getByText(/игра завершена/).count(), 0);
    assert.deepEqual((await page.evaluate(() => window.launcherTest.calls.filter(call => call.command === "launch_version"))).at(-1).args, {
      minecraftVersion: "1.21.1", loaderType: "FABRIC", profileId: "profile",
      withoutOptimizations: false, prism: false, prismTheme: "C",
    });
    await pick("Vanilla","b1.7.3");
    await page.reload();
    await version.getByText("b1.7.3",{exact:true}).waitFor();

    await page.getByRole("button", { name: "Создать сборку", exact: true }).click();
    const create = page.getByRole("dialog", { name: "Создать сборку", exact: true });
    await create.getByLabel("Название сборки").fill("Моя сборка");
    assert.equal(await create.getByRole("switch", { name: /Сразу включить FPS boost/ }).isChecked(), true, "FPS boost is offered by default for modded instances");
    await create.getByText("Настроить FPS boost", { exact: true }).click();
    await create.getByText("Lithium",{exact:true}).waitFor();
    assert.equal(await create.getByRole("switch", { name: /Dynamic FPS/ }).count(),0);
    await create.getByText("Дополнительные моды").click();
    await create.getByRole("switch", { name: /Dynamic FPS/ }).click();
    await page.screenshot({ path: path.join(output, "create-boost.png") });
    assert.equal(await create.getByLabel("Имя папки").count(), 0);
    await create.getByRole("button", { name: "Создать сборку", exact: true }).click();
    await create.waitFor({ state: "hidden" });
    const creation = await page.evaluate(() => window.launcherTest.calls.find(call => call.command === "create_instance"));
    assert.equal(creation.args.loaderType, "FABRIC");
    assert.equal(creation.args.loaderVersion, "0.16.0", "Stable Fabric must be selected automatically");
    assert.match(creation.args.directoryName, /^Pack-/);
    await page.getByText("FPS boost · установлено 2, пропущено 1", {exact:true}).waitFor();
    const toast = page.locator(".toast");
    assert.equal(await toast.getByText(/Voxy/).first().isVisible(), false);
    await toast.getByText("Подробнее").click();
    assert.match(await toast.innerText(),/Sodium, Lithium/);
    assert.match(await toast.innerText(),/Voxy/);
    await toast.getByText("Подробнее").click();
    await options.click();
    const boosted=page.locator(".hud .boost-tool[data-enabled=true]");
    await boosted.waitFor();
    assert.deepEqual(await page.evaluate(() => window.launcherTest.boosts[0]), { engine:"AUTO", extras:["dynamic-fps"] });
    await boosted.click();
    const boost = page.getByRole("dialog", { name: "FPS boost" });
    await boost.getByText(/Дополнительные моды/).waitFor();
    await page.screenshot({path:path.join(output,"fps-boost-simple.png")});
    await boost.getByText(/Дополнительные моды/).click();
    assert.equal(await boost.getByRole("switch", { name: /Dynamic FPS/ }).isChecked(), true, "The extras choice is remembered");
    await boost.getByRole("radio", { name: /VulkanMod/ }).click();
    await boost.getByText("Сначала отключите Iris", { exact: false }).waitFor();
    assert.equal(await boost.getByRole("switch", { name: /VulkanMod Extra/ }).count(), 1);
    await page.screenshot({ path: path.join(output, "fps-boost.png") });
    await boost.getByRole("button", { name: "Установить", exact: true }).click();
    await page.waitForFunction(() => window.launcherTest.boosts.length === 2);
    assert.deepEqual(await page.evaluate(() => window.launcherTest.boosts[1]), { engine: "VULKAN", extras: ["dynamic-fps"] });
    await checkModCatalog(page, "Моя сборка", "created", "1.21.1");

    await page.getByRole("navigation").getByRole("button", { name: "Играть", exact: true }).click();
    await page.evaluate(() => { window.launcherTest.crashNext = true; });
    await page.locator(".instance-card").filter({hasText:"Моя сборка"}).locator(".card-launch").click();
    const crash = page.getByRole("alertdialog", { name: "Игра вылетела" });
    await crash.getByText("Игре не хватило памяти", { exact: false }).waitFor();
    const technical = crash.getByText("java.lang.OutOfMemoryError: Java heap space");
    assert.equal(await technical.isVisible(), false);
    await page.screenshot({ path: path.join(output, "crash.png") });
    await crash.getByText("Подробности ошибки").click();
    await technical.waitFor();
    assert.equal(await crash.getByRole("button", { name: "Открыть лог" }).count(), 1);
    await page.screenshot({ path: path.join(output, "crash-details.png") });
    await crash.getByRole("button", { name: "Понятно" }).click();
    await crash.waitFor({ state: "hidden" });
    assert.equal(await page.locator('.toast[data-kind="error"]').getByText(/код завершения/).count(), 0);

    await page.getByRole("navigation").getByRole("button", { name: "Настройки", exact: true }).click();
    await page.locator(".memory-value").getByText("ГБ из 16").waitFor();
    const settingsGroup = name => page.locator(".settings-card")
      .filter({ has: page.getByRole("heading", { name, exact: true }) });
    assert.match(await settingsGroup("Память для игры").locator(".memory-value").innerText(), /^10\s*ГБ из 16$/);
    await page.getByLabel("Ширина").fill("1280");
    await page.getByLabel("Высота").fill("720");
    await settingsGroup("Окно игры").getByRole("button", { name: "Сохранить" }).click();
    await page.getByText("Настройки запуска сохранены", { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.launcherTest.launchOptions), { memoryAuto: true, memoryMib: 4096, gameWindow: { width: 1280, height: 720, fullscreen: false }, extraJvmArgs: [] });
    await page.screenshot({ path: path.join(output, "settings.png") });

    await page.getByRole("button", { name: "Играть", exact: true }).first().click();
    await page.setViewportSize({ width: 860, height: 600 });
    assert.equal(await page.locator('.toast[data-kind="success"]').count(), 0);
    await page.screenshot({ path: path.join(output, "quick-play-small.png") });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth), false);

    const emptyContext = await browser.newContext({ viewport: { width: 1280, height: 820 } });
    await emptyContext.addInitScript(mockLauncher, { empty: true, noProfile: true, versionFailure: true });
    const emptyPage = await emptyContext.newPage();
    emptyPage.on("pageerror", error => failures.push(error.message));
    await emptyPage.goto(baseUrl);
    await emptyPage.getByLabel("Никнейм",{exact:true}).fill("Player");
    await emptyPage.locator(".switcher-new").getByRole("button",{name:"Войти"}).click();
    await emptyPage.getByRole("button",{name:"Личный кабинет Player"}).waitFor();
    assert.equal(await emptyPage.locator('.toast[data-kind="success"]').count(),0);
    assert.equal(await emptyPage.getByRole("button",{name:"Импорт .mrpack"}).innerText(),"Импорт");
    await emptyPage.locator(".hud").getByRole("alert").filter({hasText:"Версии временно недоступны"}).waitFor();
    await emptyPage.evaluate(() => {window.launcherTest.failVersions=false;});
    await emptyPage.locator(".hud").getByRole("button",{ name: "Повторить", exact:true }).click();
    await emptyPage.locator(".hud .vault-trigger").getByText("1.21.1",{exact:true}).waitFor();
    await emptyPage.getByRole("button", { name: "Каталог", exact: true }).click();
    await emptyPage.getByRole("radio", { name: "Моды", exact: true }).click();
    await emptyPage.getByText("Чтобы добавить мод, выберите или создайте сборку", { exact: false }).waitFor();
    assert.equal(await emptyPage.getByRole("button", { name: "Добавить Sodium", exact: true }).isDisabled(), true);
    assert.deepEqual(failures, [], "No uncaught browser errors");
    console.log("UI checks passed: all version types, remembered choice, launch without instance, simple creation, correct mod target, stable file selection, duplicate prevention, parallel installs, Fabric/Forge/NeoForge/Quilt quick launch, repair, FPS boost, Modrinth mods, resource packs, launch progress, mod toggle and removal, crash dialog, auto memory and window settings, incompatibility, retry, manual selection, empty state, profile setup, small window.");
    console.log(`Screenshots: ${output}`);
  } finally {
    server?.close();
    await browser.close();
  }
}

module.exports = { mockLauncher };
if (require.main === module) main().catch(error => { console.error(error); process.exitCode = 1; });
