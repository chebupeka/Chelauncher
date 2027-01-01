// Standalone desktop UI smoke test. All Tauri operations are local fixtures.
const assert = require("node:assert/strict");
const path = require("node:path");
const { serveDist } = require("./check-mods-ui.cjs");
const { chromium } = require("playwright");

function backend() {
  localStorage.setItem("chelauncher.prism.v1", '{"prism":false}');
  const state = window.vanillaTest = { options: null, calls: [], fail: false };
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args = {}) {
      switch (command) {
        case "list_profiles": return [{ profileId: "test", nickname: "Player_123456789", skinModel: "CLASSIC" }];
        case "check_connection": return true;
        case "get_settings": return state.options || { memoryMib: 4096, memoryAuto: true, extraJvmArgs: [] };
        case "set_vanilla_options": state.options = { vanillaMode: args.mode, measureVanilla: args.measure }; return;
        case "system_memory": return { totalMib: 14080, recommendedMib: 10240, vanillaMib: [2048, 4096, 3520] };
        case "list_installed_games": return { versions: [], instanceIds: [] };
        case "list_minecraft_versions": return [{ id: location.search.includes("old") ? "1.5.2" : "1.21.1", releaseType: "release", releasedAt: "2024-08-08T00:00:00Z" }];
        case "loader_game_versions": return args.loaderType === "FABRIC" ? ["1.21.1"] : [];
        case "list_instances": return location.search.includes("many") ? Array.from({ length: 28 }, (_, index) => ({
          id: "local-" + index, displayName: "Сборка мира · длинное название для карточки " + index,
          minecraftVersion: "1.21.1", loader: { loaderType: "VANILLA", version: null },
          state: "READY", updatedAt: "2026-01-21T00:00:00Z", managedMods: []
        })) : [];
        case "launch_progress": return { stage: "STARTING", filesDone: 1, filesPlanned: 1, bytesReceived: 0 };
        case "launch_version": {
          state.calls.push(args);
          if (state.hold) await new Promise(resolve => { state.resume = resolve; });
          const mode = args.withoutOptimizations ? "LEGACY" : state.options.vanillaMode;
          const measure = !args.withoutOptimizations && state.options.measureVanilla;
          const vanilla = { mode, measurement: measure ? "ACTIVE" : "DISABLED", renderAgent: mode === "CJAVA", lwjglFix: false };
          if (state.fail) {
            state.fail = false;
            return { code: 1, success: false, vanilla };
          }
          return { success: true, code: 0, vanilla,
            frameStats: measure ? { frameCount: 1234, durationMs: 12000, averageFps: 102.8,
              p95Ms: 12.5, p99Ms: 18.7, over50Ms: 3, over100Ms: 1 } : null };
        }
        default: return false;
      }
    },
  };
}

async function main() {
  const {server,out} = await serveDist("vanilla-ui");
  let browser, page;
  const errors = [];
  try {
    browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
    const deviceScaleFactor = Number(process.env.CHELAUNCHER_TEST_SCALE || 1);
    page = await browser.newPage({ viewport: { width: 1180, height: 780 }, deviceScaleFactor, reducedMotion: "reduce" });
    page.on("pageerror", e => errors.push(e.message));
    page.setDefaultTimeout(7500);
    await page.addInitScript(backend);
    const origin = "http://127.0.0.1:" + server.address().port;
    await page.route("**/*", route => route.request().url().startsWith(origin + "/") ? route.continue() : route.abort());
    await page.goto(origin);
    const nav = name => page.getByRole("navigation").getByRole("button", { name, exact: true }).click();
    const card = page.locator(".vanilla-settings");
    const button = name => card.getByRole("button", { name, exact: true });
    const options = page.locator(".quick-options-button");
    await options.click();
    const quick = page.locator(".hud .vanilla-modes");
    const launchMode = name => quick.getByRole("button", { name, exact: true });
    assert.equal(await launchMode("Legacy Java").getAttribute("aria-pressed"), "true");
    assert.equal(await quick.getByRole("button").count(), 2);
    const loaders = page.locator(".quick-loaders");
    await loaders.getByText("Fabric", { exact: true }).click();
    await quick.waitFor({ state: "detached" });
    await loaders.getByText("Vanilla", { exact: true }).click();
    await launchMode("CJAVA").click();
    await page.waitForFunction(() => window.vanillaTest.options?.vanillaMode === "CJAVA");
    await page.keyboard.press("Escape");
    const toolbar = await page.evaluate(async () => {
      await document.fonts.ready;
      const profile = getComputedStyle(document.querySelector(".quick-profile-button"));
      const options = getComputedStyle(document.querySelector(".quick-options-button"));
      const surfaces = document.querySelectorAll(".rail, .nav-item, .rail-profile, .hud, .hud button, .library-toolbar, .library-toolbar button, .instance-card");
      const rounded = [...surfaces].filter(el => getComputedStyle(el).borderRadius !== "0px");
      return {
        rounded: rounded.map(el => el.className),
        consistent: ["height", "font", "border", "boxShadow", "backgroundColor"]
          .every(prop => profile[prop] === options[prop]),
        pixelFont: profile.fontFamily.includes("Chelauncher Block") &&
          [...document.fonts].some(face => face.family.includes("Chelauncher Block") && face.status === "loaded"),
      };
    });
    assert.deepEqual(toolbar, { rounded: [], consistent: true, pixelFont: true });

    // Check both sides of responsive layout changes at the minimum window height.
    const breakpoints = [860, 861, 899, 900, 901, 959, 960, 961, 980, 981, 982, 983, 984, 985, 986, 999, 1000, 1009, 1010, 1011, 1049, 1050, 1051, 1100, 1300, 1920];
    for (const width of breakpoints) {
      await page.setViewportSize({ width, height: 600 });
      const clipped = await page.evaluate(() => {
        const panel = document.querySelector(".library-scroll").getBoundingClientRect();
        const controls = document.querySelectorAll(".starter-card .card-launch, .hud .quick-profile-button, .hud .quick-options-button, .hud .play-button, .hud .vault-trigger");
        if (controls.length !== 8) return ["Missing cards or launch controls"];
        const nickname = document.querySelector(".quick-profile-button strong");
        if (nickname.scrollWidth > nickname.clientWidth + 1) return ["Truncated 16-character nickname"];
        const hud = [...controls].filter(control => control.closest(".hud"));
        if (new Set(hud.map(control => control.offsetHeight)).size > 1) return ["Mismatched launch control heights"];
        return [...controls].filter(control => {
          const box = control.getBoundingClientRect();
          const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
          return !control.contains(hit) || box.left < 0 || box.top < 0 || box.right > innerWidth + 1 ||
            box.bottom > innerHeight + 1 || (control.closest(".starter-card") && box.bottom > panel.bottom + 1);
        }).map(control => control.title || control.className);
      });
      assert.deepEqual(clipped, [], "Clipped buttons at " + width + "px: " + clipped);
    }
    for (const [width, height] of [[1920, 1080], [1536, 864], [1440, 900], [1366, 768], [1280, 720], [1180, 780], [1024, 600], [980, 620], [860, 600]]) {
      await page.setViewportSize({ width, height });
      await page.mouse.move(8, 8);
      await page.screenshot({ path: path.join(out, "play-" + width + ".png") });
      await options.click();
      assert.equal(await page.locator(".quick-loaders").evaluate(el => el.scrollWidth > el.clientWidth + 1), false);
      assert.equal(await quick.evaluate(el=>[...el.querySelectorAll("button")].every(button=>{
        const {x,y,width,height}=button.getBoundingClientRect();
        return button.contains(document.elementFromPoint(x+width/2,y+height/2));
      })),true);
      if(width===860)await page.screenshot({path:path.join(out,"launch-options.png")});
      await page.keyboard.press("Escape");
      const cards = await page.evaluate(() => {
        const panel = document.querySelector(".library-scroll");
        const bounds = panel.getBoundingClientRect();
        const all = [...panel.querySelectorAll(".starter-card")];
        return all.map(card => {
          const box = card.getBoundingClientRect(), plus = card.querySelector(".card-launch").getBoundingClientRect();
          return { visible: box.top >= bounds.top && box.bottom <= bounds.bottom + 1 && plus.bottom <= box.bottom,
            label: card.querySelector("h3").textContent, bottom: box.bottom, limit: bounds.bottom };
        });
      });
      assert.equal(cards.length, 4);
      assert.ok(cards.every(c => c.visible), JSON.stringify({ width, height, cards }));
    }
    const search = page.getByLabel("Поиск по сборкам");
    await search.fill("missing-pack");
    const emptyResult = page.locator(".library .empty-results");
    await emptyResult.getByText("Сборки не найдены").waitFor();
    assert.notEqual(await emptyResult.evaluate(el => getComputedStyle(el).backgroundColor), "rgba(0, 0, 0, 0)");
    await search.fill("");
    await page.evaluate(() => window.dispatchEvent(new Event("offline")));
    await emptyResult.getByText("Нет установленных сборок").waitFor();
    for (const width of [860, 961, 1051]) {
      await page.setViewportSize({ width, height: 600 });
      assert.ok(await search.evaluate(input => {
        const font = getComputedStyle(input);
        const context = document.createElement("canvas").getContext("2d");
        context.font = font.font;
        const padding = parseFloat(font.paddingLeft) + parseFloat(font.paddingRight);
        return context.measureText(input.placeholder).width + padding <= input.clientWidth;
      }), "Clipped offline search box at " + width + "px");
    }
    await page.setViewportSize({ width: 860, height: 600 });
    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await page.locator(".starter-card").first().waitFor();
    await page.getByRole("button", { name: "Список", exact: true }).click();
    await page.screenshot({ path: path.join(out, "list-860.png") });
    assert.ok(await page.locator(".library-scroll").evaluate(el => {
      const area = el.getBoundingClientRect();
      return [...el.querySelectorAll(".starter-card .card-launch")].every(button => {
        const box = button.getBoundingClientRect();
        return box.top >= area.top && box.bottom <= area.bottom + 1;
      });
    }));
    await page.getByRole("button", { name: "Плитки", exact: true }).click();
    await nav("Настройки");
    assert.equal(await button("CJAVA").getAttribute("aria-pressed"), "true");
    await button("Legacy Java").click();
    await page.waitForFunction(() => window.vanillaTest.options?.vanillaMode === "LEGACY");
    await button("CJAVA").click();
    const support = card.locator(".vanilla-versions");
    await support.locator("summary").click();
    assert.equal((await support.locator("p").last().innerText()).split(" · ").length, 77);
    for (const version of ["1.8", "1.9.3", "1.14.2", "1.21.1", "26.4.1"]) {
      assert.ok((await support.locator("p").last().innerText()).split(" · ").includes(version));
    }
    await support.locator("summary").click();
    await card.getByRole("switch").click();
    await page.waitForFunction(() => window.vanillaTest.options?.vanillaMode === "CJAVA" && window.vanillaTest.options.measureVanilla);
    await nav("Играть");
    const seasonal = page.locator(".seasonal-scene");
    const hasEffects = await seasonal.evaluate(el => !el.hidden);
    await page.evaluate(() => { window.vanillaTest.hold = true; });
    await page.locator(".play-button").click();
    await page.waitForFunction(() => window.vanillaTest.calls.length === 1);
    if (hasEffects) {
      await page.evaluate(() => {
        Object.defineProperty(document, "hidden", { configurable: true, value: true });
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await page.waitForFunction(() => {
        const canvas = document.querySelector(".seasonal-scene");
        return canvas.hidden && canvas.width === 1 && canvas.height === 1;
      });
      await page.evaluate(() => {
        delete document.hidden;
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await page.waitForFunction(() => !document.querySelector(".seasonal-scene").hidden);
    }
    await page.evaluate(() => {
      const state = window.vanillaTest;
      state.hold = false;
      state.resume();
      delete state.resume;
    });
    await page.getByText(/102[.,]8 FPS/).waitFor();
    await nav("Настройки");
    assert.equal(await card.getByRole("table").count(),0);
    await card.getByText(/Последний замер/).click();
    await card.getByRole("table").getByText("102,8").waitFor();
    await page.mouse.move(8, 8);
    const closeToast = page.getByRole("button", { name: "Закрыть сообщение" });
    if (await closeToast.isVisible()) await closeToast.click();
    for (const [width, height] of [[1180, 780], [860, 600]]) {
      await page.setViewportSize({ width, height });
      await card.scrollIntoViewIfNeeded();
      await page.evaluate(() => document.querySelector(".vanilla-settings").scrollIntoView({ block: "center" }));
      await page.screenshot({ path: path.join(out, "vanilla-" + width + ".png") });
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth), false);
    }
    await button("Очистить замеры").click();
    assert.equal(await card.getByRole("table").count(), 0);
    await page.mouse.move(8, 8);
    await card.evaluate(el => el.scrollIntoView({ block: "center" }));
    await page.screenshot({ path: path.join(out, "settings-cjava.png") });
    await nav("Играть");
    await page.evaluate(() => { window.vanillaTest.fail = true; });
    await page.locator(".play-button").click();
    const dialog = page.getByRole("alertdialog");
    await dialog.waitFor();
    await page.screenshot({ path: path.join(out, "retry.png") });
    await dialog.getByRole("button", { name: "Повторить без оптимизаций" }).click();
    await page.waitForFunction(() => window.vanillaTest.calls.length === 3);
    const result = await page.evaluate(() => window.vanillaTest);
    assert.deepEqual(result.calls.map(c => c.withoutOptimizations), [false, false, true]);
    assert.deepEqual(result.calls[2], { ...result.calls[1], withoutOptimizations: true });
    assert.equal(result.options.vanillaMode, "CJAVA");
    await page.goto(origin + "/?old");
    await options.click();
    await page.waitForFunction(() => document.querySelector(".hud .vanilla-modes button:last-child")?.title.includes("1.5.2"));
    const hint = await launchMode("CJAVA").getAttribute("title");
    assert.ok(hint.includes("замер FPS недоступны") && !hint.includes("ускоренная проверка"));
    await page.goto(origin + "/?many");
    const instances = page.locator(".instance-grid .instance-card");
    await instances.last().waitFor();
    assert.equal(await instances.count(), 28);
    for (const mode of ["Плитки", "Список"]) {
      await page.getByRole("button", { name: mode, exact: true }).click();
      const last = instances.last().locator(".card-launch");
      await last.scrollIntoViewIfNeeded();
      assert.ok(await last.evaluate(button => {
        const panel = button.closest(".library-scroll");
        const area = panel.getBoundingClientRect();
        const box = button.getBoundingClientRect();
        return panel.scrollTop > 0 && box.top >= area.top && box.bottom <= area.bottom + 1 &&
          button.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
      }), "Last card is clipped in " + mode);
    }
    assert.deepEqual(errors, []);
    console.log("Passed loader isolation, 77 releases, 1.5.2 fallback, save, FPS, history, retry, 9 grid sizes, list and long library scrolling");
    console.log("Checked buttons at " + breakpoints.length + " widths with scale " + deviceScaleFactor);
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

main().catch(error => { console.error(error); process.exitCode = 1; });
