// Production bundle and deterministic IPC. Never read or launch real user games.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const path = require("node:path");
const { sample, backend, serveDist } = require("./check-mods-ui.cjs");

function features() {
  const original = window.__TAURI_INTERNALS__.invoke;
  const state = (window.upgradeTest = { calls: [], playing: false });
  const item = { id: 2, name: "Sodium-1.21.1.jar", bytes: 39000, total: 125000, paused: false };
  const queue = { paused: false, perSecond: 219932, limitKib: 0, count: 1, rows: [item], completed: [] };
  const data = {
    path: "E:\\Chelauncher\\Data",
    free: 10000000000,
    total: 220000000,
    games: 15000000,
    packs: 165000000,
    cache: 10000000,
    temporary: 20000000,
    logs: 10000000,
    backups: 20000000,
    freed: 0,
  };
  const worlds = {
    message: "",
    enabled: true,
    snapshots: [{ id: "id", created: Date.now(), name: "Лучший мир", automatic: true, bytes: 12000000 }],
  };
  const info = { version: "0.2.0", automatic: true, previous: "0.1.0", message: "" };
  window.__TAURI_INTERNALS__.invoke = async (command, args = {}) => {
    state.calls.push({ command, args });
    switch (command) {
      case "webview_memory":
        return;
      case "launch_instance":
        return new Promise((done) => {
          state.finish = () => done({ success: true, code: 0 });
        });
      case "launch_progress":
        return { running: state.playing, stage: "RESOURCES", filesPlanned: 20, filesDone: 8, bytesReceived: 30000 };
      case "cancel_launch":
        state.finish();
        return;
      case "transfer_center":
        if (args.limitKib != null) queue.limitKib = args.limitKib;
        if (args.paused != null) (args.id ? item : queue).paused = args.paused;
        return structuredClone(queue);
      case "storage_choose":
        return "P:\\Игры\\ChelauncherData";
      case "storage_usage":
        if (args.clean) Object.assign(data, { freed: data.cache + data.temporary, cache: 0, temporary: 0 });
        return structuredClone(data);
      case "storage_move":
        throw Error("Этот диск отключён.");
      case "world_copies":
        if (args.which === "restore") worlds.message = "Копия готова";
        if (args.which === "disable") worlds.enabled = false;
        return structuredClone(worlds);
      case "launcher_update":
        if (args.which === "check") info.available = "0.3.0";
        if (args.which === "download") info.ready = info.available;
        return structuredClone(info);
      default:
        return original(command, args);
    }
  };
}

async function main() {
  const { server, out } = await serveDist("upgrade-ui");
  let browser, page;
  const errors = [];
  try {
    browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
    const deviceScaleFactor = Number(process.env.CHELAUNCHER_TEST_SCALE || 1);
    page = await browser.newPage({
      deviceScaleFactor,
      viewport: { width: 1080, height: 740 },
      reducedMotion: "no-preference",
    });
    page.setDefaultTimeout(16000);
    page.on("pageerror", (e) => errors.push(e.message));
    const fixture = await sample();
    const origin = "http://127.0.0.1:" + server.address().port;
    await page.route("**/*", (route) =>
      route
        .request()
        .url()
        .startsWith(origin + "/")
        ? route.continue()
        : route.abort(),
    );
    await page.addInitScript({
      content: "(" + backend.toString() + ")(" + JSON.stringify(fixture) + ");(" + features.toString() + ")();",
    });
    await page.goto(origin);
    const button = (name, root = page) => root.getByRole("button", { name, exact: true });
    const tool = page.locator("dialog[open]").last();
    const close = () => button("Закрыть", tool).first().click();
    const shot = async (label) => {
      await page.mouse.move(1, 1);
      await page.waitForTimeout(240);
      const bad = await page.evaluate(() =>
        [
          ...document.querySelectorAll(
            ".panel-body,.hud,.quick-controls,.hud-tray,.panel-item,.manage-links,.color-card",
          ),
        ]
          .filter((el) => el.clientWidth > 0 && el.clientWidth + 2 < el.scrollWidth)
          .map((el) => el.className),
      );
      assert.deepEqual(bad, [], label);
      await page.screenshot({ path: path.join(out, label + ".png") });
    };
    const cards = page.locator(".instance-card");
    await button("Закрепить Вторая сборка").click();
    await cards.first().getByText("Вторая сборка").waitFor();
    await page.reload();
    await button("Открепить Вторая сборка", cards.first()).waitFor();
    await cards.first().locator(".card-launch").click();
    await button("Загрузка 40%").click();
    await page.getByText("Подготовка ресурсов", { exact: true }).waitFor();
    await button("Отменить запуск").click();
    await page.locator(".play-button:not(.play-busy)").waitFor();
    assert.equal(await page.locator(".card-played").count(), 0);
    await cards.first().locator(".card-launch").click();
    await page.evaluate(() => {
      window.upgradeTest.playing = true;
    });
    await button("В игре").waitFor();
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { value: true, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await page.waitForFunction(() =>
      window.upgradeTest.calls.some((row) => row.command === "webview_memory" && row.args.inactive),
    );
    assert.equal(await cards.count(), 0);
    await page.evaluate(() => {
      delete document.hidden;
      document.dispatchEvent(new Event("visibilitychange"));
      window.upgradeTest.finish();
    });
    await cards.first().locator(".card-played").waitFor();
    await shot("library");
    const find = page.getByLabel("Поиск по сборкам");
    await find.fill("Вторая");
    assert.equal(await cards.count(), 1);
    await shot("single");
    await find.fill("");
    assert.equal(await cards.count(), 2);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await cards.first().hover({ position: { x: 40, y: 40 } });
    assert.equal(await cards.first().evaluate((el) => getComputedStyle(el).transform), "none");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.locator(".rail").hover();
    await page.waitForFunction(() => document.querySelector(".rail").clientWidth > 200);
    await page.waitForTimeout(200);
    await page.screenshot({ path: path.join(out, "rail.png") });
    await button("Загрузки").click();
    await button("Пауза", tool).click();
    await button("Продолжить", tool).click();
    await tool.locator("select").selectOption("512");
    await button("Пауза для всех", tool).click();
    await button("Продолжить всё", tool).waitFor();
    await shot("downloads");
    await button("Продолжить всё", tool).click();
    await close();
    await button("Настройки").click();
    for (const [name, id] of [
      ["По сезону", "season"],
      ["Голубая", "ice"],
      ["Аметистовая", "amethyst"],
      ["Красная", "red"],
      ["Золотая", "gold"],
    ]) {
      await button(name).click();
      assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), id);
    }
    await page.getByLabel("Свой цвет").fill("#010005");
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "custom");
    await button("Изумрудная").click();
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "emerald");
    await page.waitForFunction(
      () =>
        getComputedStyle(document.querySelector(".vanilla-modes [aria-pressed=true]")).backgroundColor ===
        "rgb(99, 222, 163)",
    );
    await shot("colors");
    await page.setViewportSize({ width: 860, height: 600 });
    await button("Миры и копии").click();
    await tool.getByText("Лучший мир").waitFor();
    await shot("worlds");
    await button("Восстановить", tool).click();
    await tool.getByText(/отдельное сохранение/).waitFor();
    await button("Восстановить", tool).click();
    await tool.getByText("Копия готова").waitFor();
    await close();
    await button("Место на диске").click();
    await button("Перенести", tool).waitFor();
    await shot("disk");
    await button("Перенести", tool).click();
    assert.equal(await tool.locator("input").isChecked(), false);
    await shot("move");
    await button("Назад", tool).click();
    await tool.getByText(/^Освободить /).click();
    await button("Очистить", tool).click();
    await tool.getByText(/^Освобождено/).waitFor();
    await close();
    await button("Обновления").click();
    await button("Проверить обновления", tool).click();
    await button("Скачать 0.3.0", tool).click();
    await button("Установить", tool).waitFor();
    await shot("updates");
    await button("Вернуться к 0.1.0", tool).click();
    await button("Перезапустить", tool).waitFor();
    await page.keyboard.press("Escape");
    await close();
    await page.reload();
    await cards.first().locator(".card-played").waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "emerald");
    await button("Список").click();
    await shot("short-list");
    assert.deepEqual(errors, []);
    console.log(
      "Pinned order, dates, cancelled and running launches, release, themes, sidebar, queue, storage, copies, update and rollback UI passed.",
    );
  } catch (e) {
    if (page) await page.screenshot({ path: path.join(out, "failed.png") });
    console.log(errors);
    throw e;
  } finally {
    if (browser) await browser.close();
    server.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
