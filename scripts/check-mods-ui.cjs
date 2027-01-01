// End-to-end view test against a private, in-memory Tauri fixture. No network or pack writes.
// Optionally supply CHELAUNCHER_TEST_INSTANCE (instance.json) and CHELAUNCHER_TEST_PREVIEWS
// (export from the ignored inventory test) to check a real local library.
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const http = require("node:http");
const { chromium } = require("playwright");

async function sample() {
  const instance = process.env.CHELAUNCHER_TEST_INSTANCE;
  const previews = process.env.CHELAUNCHER_TEST_PREVIEWS;
  if (instance && previews) {
    const { managedMods } = JSON.parse(await fs.readFile(instance, "utf8"));
    return { mods: managedMods, previews: JSON.parse(await fs.readFile(previews, "utf8")) };
  }
  const names = ["Sodium", "Lithium", "ImmediatelyFast", "Fabric API", "Cloth Config API", "Jade", "Architectury API", "Balm", "Mouse Tweaks"];
  const mods = Array.from({ length: 28 }, (_, i) => ({
    id: "m" + i, filename: "file-" + i + ".jar", enabled: true, projectName: names[i] || "Example " + i,
    modrinthProjectId: "example" + i, requiredDependencies: i === 5 ? ["m3"] : [],
  }));
  const icon = await fs.readFile(path.join(__dirname, "../apps/desktop/src/assets/icons/package.png"));
  return { mods, previews: mods.map(m => ({ name: m.projectName, filename: m.filename, version: "1.2.3",
    enabled: true, iconUrl: "data:image/png;base64," + icon.toString("base64"), modIds: [m.id], provides: [], requires: [] })) };
}

function backend({ mods, previews }) {
  localStorage.setItem("chelauncher.prism.v1", '{"prism":false}');
  const pack = { id: "test", displayName: "Test", minecraftVersion: "1.21.1", loader: { loaderType: "FABRIC", version: "0.20.1" },
    state: "READY", updatedAt: "2025-01-21T00:00:00Z", managedMods: mods };
  const blank = { ...pack, id: "blank", displayName: "Вторая сборка", managedMods: [] };
  const state = window.modTest = { searches: [], calls: [], paused: false, error: false, pack, blank, previews };
  const copy = obj => structuredClone(obj);
  const versions = [{ id: "1.21.1", releaseType: "release", releasedAt: "2024-08-08T00:00:00Z" }];
  function change(target) {
    target.updatedAt = new Date(Date.parse(target.updatedAt) + 1000).toISOString();
    return copy(target);
  }
  function project(name, id, summary, count, provider = "curseforge") {
    const local = mods.find(m => name.startsWith(m.projectName) || m.projectName.startsWith(name));
    const logo = previews.find(p => p.filename === local?.filename)?.iconUrl;
    return { name, projectId: id, projectUrl: "https://example.invalid/" + id, provider, summary, iconUrl: logo ?? null,
      kind: "MOD", downloadCount: count, distributionAllowed: true };
  }
  const projects = [
    project("Cloth Config API (Fabric/Forge/NeoForge)", "348521", "Config screen API for Minecraft.", 397000000),
    project("Architectury API", "architectury", "An intermediary API aimed to ease developing multiplatform mods.", 363000000),
    project("Mouse Tweaks", "mouse", "Enhances inventory management by adding various functions to the mouse buttons.", 295000000),
    project("Balm", "balm", "Abstraction layer for multiplatform mods.", 282000000),
    project("Jade", "jade", "Shows information about what you are looking at.", 295000000),
    project("Fabric API", "fabric-api", "Essential hooks and patches for modding with Fabric.", 152000000, "modrinth"),
    project("Sodium", "sodium", "Rendering optimizations for Minecraft.", 124000000, "modrinth"),
    project("Lithium", "lithium", "General-purpose performance improvements.", 104000000, "modrinth"),
    project("ImmediatelyFast", "immediatelyfast", "Speed up immediate mode rendering in Minecraft.", 87000000, "modrinth"),
    project("An example with a deliberately long title checking the last row", "new", "New mod", 9000, "modrinth"),
    project("Test failure", "error", "Unavailable library", 990),
  ];
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args = {}) {
      const current = args.instanceId === "test" ? pack : blank;
      switch (command) {
        case "list_profiles": return [{ profileId: "test", nickname: "Alex", skinModel: "CLASSIC" }];
        case "get_settings": return { memoryMib: 4096, memoryAuto: true, extraJvmArgs: [] };
        case "check_connection": case "curseforge_configured": return true;
        case "system_memory": return { totalMib: 14080, recommendedMib: 10240, vanillaMib: [2048, 4096, 3520] };
        case "list_installed_games": return { versions: [], instanceIds: ["test", "blank"] };
        case "list_minecraft_versions": return versions;
        case "loader_game_versions": return args.loaderType === "FABRIC" ? ["1.21.1"] : [];
        case "list_instances": return copy([pack, blank]);
        case "mod_inventory": return copy(current === pack ? state.previews : []);
        case "search_content": {
          const q = args.query;
          state.searches.push(q);
          const items = q.kind === "MOD" ? projects.filter(p => p.name.toLowerCase().includes(q.text.toLowerCase())) : [];
          return copy({ items, totalCount: items.length });
        }
        case "content_details": return { authors: [], categories: [], loaders: [], minecraftVersions: [], gallery: [], descriptionHtml: "" };
        case "list_content_files": return [{ provider: "curseforge", filename: "example.jar", displayName: "Latest", fileId: "777",
          loaders: ["FABRIC"], minecraftVersions: ["1.21.1"], channel: "RELEASE" }];
        case "install_content_mod": {
          state.calls.push(args);
          if (state.paused) await new Promise(resolve => { state.resume = resolve; });
          if (args.projectId === "error") throw Error("Нет совместимой версии библиотеки");
          const item = projects.find(p => p.projectId === args.projectId);
          const dep = { id: "library", filename: "library.jar", projectName: "Required library", enabled: true };
          const mod = { id: "new", filename: "new.jar", projectName: item.name, enabled: true, requiredDependencies: ["library"] };
          current.managedMods.push(dep, mod);
          return change(current);
        }
        case "set_mod_enabled": {
          if (state.protect) throw Error("Библиотека требуется другому моду");
          current.managedMods.find(m => m.id === args.modId).enabled = args.enabled;
          return change(current);
        }
        case "remove_mod":
          current.managedMods = current.managedMods.filter(m => m.id !== args.modId);
          state.previews = state.previews.filter(p => current.managedMods.some(m => m.filename === p.filename));
          return change(current);
        case "update_mods": return { instance: change(current), updated: 0, skipped: [] };
        default: return false;
      }
    },
  };
}

async function serveDist(folder) {
  const root = path.join(__dirname, "../apps/desktop/dist");
  const out = path.join(__dirname, "../artifacts",folder);
  await fs.mkdir(out, { recursive: true });
  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url, "http://localhost").pathname;
      const name = url === "/" ? "index.html" : url.slice(1);
      const full = path.resolve(root, name);
      if (!full.startsWith(root + path.sep)) throw new Error("Unexpected path");
      const data = await fs.readFile(full);
      const type = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" }[path.extname(full)];
      res.writeHead(200, type ? { "content-type": type + ";charset=utf-8" } : {});
      res.end(data);
    } catch { res.writeHead(404); res.end(); }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  return {server,out};
}

async function main() {
  const {server,out}=await serveDist("mods-ui");
  let browser, page;
  const errors = [];
  try {
    browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
    const deviceScaleFactor = Number((process.env.CHELAUNCHER_TEST_SCALE || "1").replace(",", "."));
    assert.ok(Number.isFinite(deviceScaleFactor) && deviceScaleFactor > 0, "Invalid display scale");
    page = await browser.newPage({ viewport: { width: 1180, height: 780 }, deviceScaleFactor, reducedMotion: "reduce" });
    page.on("pageerror", e => errors.push(e.message));
    page.setDefaultTimeout(7500);
    const fixture = await sample();
    await page.addInitScript(backend, fixture);
    const origin = "http://127.0.0.1:" + server.address().port;
    await page.route("**/*", route => route.request().url().startsWith(origin + "/") ? route.continue() : route.abort());
    await page.goto(origin);
    assert.equal(await page.evaluate(() => devicePixelRatio), deviceScaleFactor);
    console.log("Browser display scale", deviceScaleFactor);
    const button = name => page.getByRole("button", { name, exact: true });
    const input = page.getByRole("textbox", { name: "Поиск по модам сборки" });
    const tiles = page.locator(".mod-tile");
    const market = page.locator(".mod-market");
    const previewCount = fixture.previews.filter(item => item.iconUrl).length;
    const screenshot = async file => {
      await page.mouse.move(8, 8);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.screenshot({ path: path.join(out, file + ".png") });
    };
    // Capture a normal window whose bottom edge lines up with a complete row.
    const preview = async (container, rowCount, name) => {
      const original = page.viewportSize();
      const height = await page.locator(container).evaluate((grid,count) => {
        const columns = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
        const cells = [...grid.children];
        const card = cells[Math.min(cells.length, columns * count) - 1];
        return Math.ceil(card.getBoundingClientRect().bottom + 20);
      },rowCount);
      await page.setViewportSize({width:original.width, height:Math.max(height,600)});
      await screenshot(name);
      await page.setViewportSize(original);
    };
    const closeMessage = async () => {
      const close = button("Закрыть сообщение");
      if (await close.isVisible()) await close.click();
    };
    const checkWidths = async () => {
      const bad = await page.evaluate(() => [...document.querySelectorAll(".mod-workspace,.mod-header,.mod-scroll,.mod-shelf,.mod-market,.mod-tile,.mod-result,.mod-local-filters,.mod-tile-main,.mod-actions,.mod-pills,.mod-tile-copy,.mod-logo,.mod-result footer,.mod-target-picker")]
        .filter(el => el.scrollWidth > el.clientWidth + 1).map(el => [el.className, el.scrollWidth, el.clientWidth]));
      assert.deepEqual(bad, [], "Overflow at width " + page.viewportSize().width + " " + JSON.stringify(bad));
    };
    await page.locator(".instance-card").filter({hasText: "Test"}).locator(".card-mods").click();
    await tiles.first().waitFor();
    await page.waitForFunction(count => document.querySelectorAll(".mod-shelf img[src^='data:image/png']").length >= count, previewCount);
    assert.equal(await tiles.count(), fixture.mods.length);
    assert.equal(await page.locator(".inv-slot").count(), 0);
    assert.ok(await page.locator(".mod-logo img").first().evaluate(async el => {
      await el.decode();
      return el.naturalWidth > 0;
    }));
    assert.equal(await page.evaluate(() => window.modTest.searches.length), 0);
    const sizes = [[1180, 780], [860, 600], [968, 660], [1129, 650], [1130, 668], [1366, 768], [1536, 900], [1920, 1080]];
    for (const [width, height] of sizes) {
      await page.setViewportSize({width,height});
      await checkWidths();
      if ([860,1180,1366].includes(width)) await screenshot("library-" + width);
      await tiles.last().scrollIntoViewIfNeeded();
      assert.equal(await tiles.last().evaluate(tile => {
        const rect = tile.getBoundingClientRect();
        const area = tile.closest(".mod-scroll").getBoundingClientRect();
        return rect.bottom <= area.bottom + 1 && rect.top >= area.top;
      }), true);
      await page.locator(".mod-scroll").evaluate(el => {el.scrollTop = 0;});
    }
    await page.setViewportSize({width:1180,height:780});
    await preview(".mod-shelf", 5, "library");
    await page.keyboard.press("Control+f");
    assert.ok(await input.evaluate(el => document.activeElement === el));
    await input.fill("Cloth CONFIG");
    assert.equal(await tiles.count(), 1);
    await input.press("Escape");
    await button("Список модов").click();
    await page.locator(".mod-shelf.rows").waitFor();
    await checkWidths();
    await screenshot("list");
    await input.fill("Jade");
    await tiles.first().locator(".mod-tile-main").click();
    const inspector = page.locator(".mod-inspector");
    await inspector.getByText("Зависимости", {exact:false}).waitFor();
    await screenshot("details");
    await inspector.locator(".mod-related button").first().click();
    await inspector.getByText("Используют этот мод",{exact:false}).waitFor();
    await page.evaluate(() => { window.modTest.protect = true; });
    await inspector.getByRole("switch").click();
    await inspector.getByRole("alert").filter({hasText: /Библиотека требуется/}).waitFor();
    assert.equal(await inspector.getByRole("switch").getAttribute("aria-checked"), "true");
    await page.evaluate(() => { window.modTest.protect = false; });
    await page.keyboard.press("Escape");
    await inspector.waitFor({state:"detached"});
    await button("Карточки модов").click();
    await input.fill("");
    await page.locator(".mod-tabs").getByText("Каталог").click();
    await market.locator(".mod-result").first().waitFor();
    assert.ok(await button("Добавлено Cloth Config API").isDisabled());
    await checkWidths();
    await preview(".mod-market", 2, "catalog");
    await page.setViewportSize({width:860,height:600});
    await checkWidths();
    await screenshot("catalog-small");
    await page.setViewportSize({width:1180,height:780});
    await button("Подробнее о Cloth Config API").click();
    const dialog = page.locator(".project-page");
    await dialog.waitFor();
    assert.ok(await dialog.getByRole("button", { name: /Добавлено/ }).isDisabled());
    await page.keyboard.press("Escape");
    assert.equal(await page.evaluate(() => window.modTest.calls.length), 0);
    const target = page.getByLabel("Выбрать сборку", { exact: true });
    await target.selectOption("blank");
    await button("Добавить Jade").waitFor();
    await page.evaluate(() => { window.modTest.paused = true; });
    await button("Добавить Jade").click();
    await page.waitForFunction(() => window.modTest.resume);
    assert.ok(await button("Добавлено Jade").isDisabled());
    assert.equal(await page.getByText("В фоне", {exact:false}).count(), 0);
    await preview(".mod-market", 2, "immediate");
    await target.selectOption("test");
    assert.ok(await button("Добавлено Cloth Config API").isDisabled());
    await target.selectOption("blank");
    assert.ok(await button("Добавлено Jade").isDisabled());
    await page.evaluate(() => {
      const t = window.modTest;
      t.paused = false; t.resume(); delete t.resume;
    });
    await page.locator(".mod-tabs").getByText("В сборке").click();
    await page.getByRole("button", { name: "Сведения о Required library" }).waitFor();
    assert.equal(await tiles.count(), 2);
    assert.equal(await page.locator(".toast").count(), 0);
    await button("Сведения о Jade").click();
    await inspector.getByText("Required library").waitFor();
    await page.keyboard.press("Escape");
    await page.locator(".mod-tabs").getByText("Каталог").click();
    const remote = page.getByRole("textbox", { name: "Поиск по каталогу" });
    await remote.fill("test failure");
    await page.waitForFunction(() => window.modTest.searches.at(-1)?.text === "test failure");
    await button("Добавить Test failure").click();
    await page.getByText(/Нет совместимой версии библиотеки/).waitFor();
    assert.ok(await button("Добавить Test failure").isEnabled());
    assert.equal(await page.evaluate(() => window.modTest.calls.length), 2);
    await closeMessage();
    await remote.fill("jade");
    await button("Найти").click();
    await button("Добавлено Jade").waitFor();
    await page.getByLabel("Категория модов", {exact:true}).selectOption("DECORATION");
    await page.waitForFunction(() => window.modTest.searches.at(-1)?.category === "DECORATION");
    await target.selectOption("test");
    await page.locator(".mod-tabs").getByText("В сборке").click();
    await input.fill("Cloth");
    const label = await tiles.first().locator("strong").innerText();
    await tiles.first().getByRole("switch").click();
    await page.getByRole("switch", { name: "Включить " + label }).waitFor();
    await closeMessage();
    await page.locator(".mod-pills").getByText("Выключены").click();
    assert.equal(await tiles.count(), 1);
    await page.getByRole("switch", { name: "Включить " + label }).click();
    await page.locator(".mod-empty").waitFor();
    await closeMessage();
    await button("Сбросить фильтры").click();
    await page.locator(".mod-pills").getByText("Зависимости").click();
    await page.locator(".mod-tile").first().waitFor();
    assert.equal(await page.locator(".mod-tile:not(:has(.mod-relations))").count(), 0);
    await page.locator(".mod-pills").getByText("Все", {exact:false}).click();
    await page.getByLabel("Сортировка модов").selectOption("name");
    await input.fill("jade");
    await tiles.first().locator(".mod-more").click();
    await inspector.getByRole("button", { name:"Удалить мод" }).click();
    await inspector.getByRole("button", { name:"Отмена" }).click();
    assert.equal(await tiles.count(), 1);
    await inspector.getByRole("button", { name:"Удалить мод" }).click();
    await inspector.getByRole("button", { name:"Подтвердить удаление" }).click();
    await inspector.waitFor({state:"detached"});
    await closeMessage();
    await button("Искать в каталоге").click();
    await button("Добавить Jade").waitFor();
    assert.equal(await remote.inputValue(), "jade");
    await button("Выбрать версию Jade").click();
    await dialog.getByRole("button", { name: "Добавить", exact:true }).click();
    await button("Добавлено Jade").waitFor();
    assert.equal(await page.evaluate(() => window.modTest.calls.at(-1).fileId), "777");
    await page.evaluate(() => window.dispatchEvent(new Event("offline")));
    await input.waitFor();
    assert.ok(await button("Обновить все").isDisabled());
    assert.ok(await page.locator(".mod-tabs").getByText("Каталог").isDisabled());
    await input.fill("Cloth");
    await tiles.first().waitFor();
    assert.equal(await tiles.count(), 1);
    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await remote.waitFor();
    await page.locator(".catalog-kinds").getByText("Карты", {exact:true}).click();
    await page.locator(".catalog-filters input").waitFor();

    // A folder change while the user is away from the launcher should refresh
    // names without adopting the new JARs as managed files.
    await page.locator(".catalog-kinds").getByText("Моды", {exact:true}).click();
    await page.locator(".mod-tabs").getByText("В сборке").click();
    await input.fill("");
    await page.evaluate(() => {
      const extras = Array.from({length: 500}, (_, i) => ({
        filename: "local-addon-" + i + ".jar",
        enabled: i % 2 === 0,
        name: i === 499 ? "Локальный мод без значка с длинным названием в библиотеке и без связи с интернетом" : "Локальный мод " + i,
        version: "1.21.1+" + i, iconUrl:null, modIds:["local_addon_" + i], provides: [], requires: []
      }));
      window.modTest.previews.push(...extras);
      window.dispatchEvent(new Event("focus"));
    });
    await page.waitForFunction(count => document.querySelectorAll(".mod-tile").length >= count, fixture.mods.length + 500);
    await page.setViewportSize({width:860,height:600});
    await checkWidths();
    await input.fill("local_addon_499");
    assert.equal(await tiles.count(),1);
    assert.ok(await tiles.locator("img").evaluate(async el => { await el.decode(); return el.naturalWidth > 0; }));
    assert.equal(await tiles.getByRole("switch").count(),0);
    await tiles.locator(".mod-more").click();
    await inspector.getByText("Файл добавлен вручную",{exact:false}).waitFor();
    assert.equal(await inspector.getByRole("button",{name:"Удалить мод"}).count(),0);
    await page.keyboard.press("Escape");
    await input.fill("local_addon_25");
    await button("Список модов").click();
    await checkWidths();
    await page.locator(".mod-scroll").evaluate(el => {el.scrollTop=el.scrollHeight;});
    await tiles.last().scrollIntoViewIfNeeded();
    assert.ok(await tiles.last().isVisible());
    await button("Карточки модов").click();
    await input.fill("Локальный мод 499");
    assert.equal(await tiles.count(),1);
    console.log("Additional 500 manual JARs, identity, local artwork fallback and layout passed");

    assert.deepEqual(errors, []);
    console.log("Verified", fixture.mods.length, "mods,", previewCount, "local logos, 8 window sizes, toggles, removal, dependencies, disabled controls, cross-provider status, offline access, search and error recovery");
  } catch (error) {
    if (page) {
      console.error(errors, (await page.locator("body").innerText()).slice(0, 1100));
      await page.screenshot({ path: path.join(out, "failed.png") });
    }
    throw error;
  } finally {
    if (browser) await browser.close();
    server.close();
  }
}

module.exports={backend,sample,serveDist};
if(require.main===module)main().catch(error => { console.error(error); process.exitCode = 1; });
