// The only sockets used here belong to the loopback static web server.
const { chromium } = require("playwright");
const path = require("node:path");
const assert = require("node:assert/strict");
const { sample, backend, serveDist } = require("./check-mods-ui.cjs");
const { featureBackend } = require("./check-features-ui.cjs");
function contacts() {
  const api = window.__TAURI_INTERNALS__,
    original = api.invoke,
    state = window.modTest;
  let people = { enabled: false, friends: [], card: null };
  state.invite = () => {
    people.friends[0].notice = { id: "new-card", code: "CT2-" + "a".repeat(90), game: "1.21.1 / Fabric 0.20.1" };
    document.dispatchEvent(new Event("visibilitychange"));
  };
  api.invoke = async (command, args = {}) => {
    switch (command) {
      case "transfer_center": {
        if (args.paused === false && state.continue) {
          state.continue();
          delete state.continue;
        }
        const waiting = !!state.continue;
        return {
          paused: waiting,
          limitKib: 0,
          count: waiting ? 1 : 0,
          perSecond: 0,
          completed: [],
          rows: waiting ? [{ id: 7, name: "Example.jar", paused: false, bytes: 0 }] : [],
        };
      }
      case "together_status":
        if (state.returned)
          return {
            active: false,
            ready: false,
            instanceId: "test",
            sessionId: "hostA",
            profileId: "test",
            role: "host",
            visits: [{ nickname: "Robin", at: Date.now() - 4000 }],
            participants: [],
            log: [],
          };
        return original(command, args);
      case "friends_open":
        if (args.enabled !== null) people = { enabled: args.enabled, card: "CF1-test-player", friends: [] };
        return structuredClone(people);
      case "friends_action":
        if (args.action === "add") people.friends = [{ nickname: "Mira", online: true }];
        if (args.action === "dismiss") delete people.friends[0].notice;
        if (args.action === "remove") people.friends = [];
        state.actions ??= [];
        state.actions.push(args.action);
        return structuredClone(people);
      case "friends_status":
        return structuredClone(people);
      case "together_inspect":
        if (state.fail) throw new Error("У хозяина 1.20.1. Выберите сборку с той же версией.");
        return { id: "match", owner: "Mira", bytes: 2097152, names: ["A", "B", "C"] };
      case "together_sync":
        if (args.id !== "match" || args.instanceId !== "test" || args.profileId !== "test")
          throw new Error("Unexpected snapshot");
        state.sync = args;
        await new Promise((resolve) => {
          state.continue = resolve;
        });
        return { ...structuredClone(state.pack), id: "copy", displayName: "Together · Test" };
      case "launch_progress":
        return { running: true, bytesReceived: 0, filesPlanned: 2, filesDone: 2 };
      case "launch_instance":
        return new Promise((resolve) => {
          state.finish = () => resolve({ success: true, code: 0 });
        });
      default:
        return original(command, args);
    }
  };
}
async function main() {
  const { server, out } = await serveDist("together-ui");
  let browser, page;
  const errors = [];
  try {
    browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
    const deviceScaleFactor = Number(process.env.CHELAUNCHER_TEST_SCALE || 1);
    page = await browser.newPage({ deviceScaleFactor, viewport: { width: 960, height: 620 } });
    page.setDefaultTimeout(11000);
    page.on("pageerror", (e) => errors.push(e.message));
    const origin = "http://127.0.0.1:" + server.address().port;
    await page.route("**/*", (route) =>
      route
        .request()
        .url()
        .startsWith(origin + "/")
        ? route.continue()
        : route.abort(),
    );
    const fixture = await sample();
    await page.addInitScript({
      content:
        "(" +
        backend.toString() +
        ")(" +
        JSON.stringify(fixture) +
        ");(" +
        featureBackend.toString() +
        ")();(" +
        contacts.toString() +
        ")();",
    });
    await page.goto(origin);
    const button = (name, root = page) => root.getByRole("button", { name, exact: true });
    const panel = page.locator("dialog[open]").last();
    const shot = async (label) => {
      await page.mouse.move(0, 0);
      await page.screenshot({ path: path.join(out, label + ".png") });
    };
    const close = () => button("Закрыть", panel).first().click();
    await button("Друзья", page.locator(".rail")).click();
    await button("Подключить друзей", panel).click();
    await panel.getByLabel("Личный код друга").fill("CF1-fixture");
    await button("Добавить друга", panel).click();
    await panel.getByText("Mira", { exact: true }).waitFor();
    await shot("friends");
    await close();
    await page.evaluate(() => window.modTest.invite());
    await page.locator(".friend-toast").waitFor();
    await page.waitForTimeout(300);
    assert.ok(
      await page.evaluate(() => {
        const toast = document.querySelector(".friend-toast").getBoundingClientRect();
        const toolbar = document.querySelector(".library-toolbar").getBoundingClientRect();
        return toast.top > toolbar.bottom && toast.bottom < document.querySelector(".hud").getBoundingClientRect().top;
      }),
    );
    await shot("toast");
    await page.locator(".friend-toast button").first().click();
    await button("Открыть приглашение", panel).waitFor();
    await shot("invite");
    await button("Открыть приглашение", panel).click();
    assert.equal(await panel.getByLabel("Код от друга").inputValue(), "CT2-" + "a".repeat(90));
    await page.evaluate(() => (window.modTest.fail = true));
    await button("Подключиться", panel).click();
    await panel.getByText("Как подключиться").click();
    assert.equal(await button("Войти без сверки", panel).count(), 0);
    await page.evaluate(() => (window.modTest.fail = false));
    await button("Подключиться", panel).click();
    await button("Установить в копию", panel).waitFor();
    assert.equal(
      await page.evaluate(() => window.modTest.events.filter((e) => e.command === "join_together").length),
      0,
    );
    await shot("missing");
    await button("Назад", panel).click();
    await button("Подключиться", panel).click();
    await button("Установить в копию", panel).click();
    await button("Открыть загрузки", panel).click();
    const center = page.getByRole("dialog", { name: "Загрузки" });
    await center.getByText("Example.jar").waitFor();
    await shot("paused");
    await button("Продолжить всё", center).click();
    await button("Закрыть", center).click();
    await panel.getByText("Вы в комнате").waitFor();
    assert.equal(
      await page.evaluate(() => window.modTest.events.find((e) => e.command === "join_together").args.instanceId),
      "copy",
    );
    assert.equal(await panel.locator(".room-dot").getAttribute("data-quality"), "fair");
    await button("Войти в игру", panel).click();
    await page.waitForFunction(() => localStorage.getItem("together.visits.v1.test")?.includes("Mira"));
    await page.evaluate(() => window.modTest.finish());
    await page.locator(".together-indicator").click();
    await button("Выйти из комнаты", panel).click();
    await button("Подключиться", panel).waitFor();
    await close();
    await button("Друзья", page.locator(".rail")).click();
    await button("Недавние", panel).click();
    await button("Попросить код", panel).click();
    await panel.getByText("Попросили новый код").waitFor();
    await shot("recent");
    assert.deepEqual(await page.evaluate(() => window.modTest.actions), ["add", "dismiss", "ask"]);
    assert.equal(await page.evaluate(() => /CT[12]-|CF1-/.test(JSON.stringify(localStorage))), false);
    await close();
    await page.evaluate(() => {
      window.modTest.returned = true;
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await page.waitForFunction(() => localStorage.getItem("together.visits.v1.test")?.includes("Robin"));
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem("together.visits.v1.test")).length), 2);
    assert.deepEqual(errors, []);
    console.log(
      "Opt-in, contacts, invitation, diagnostics, consent, copy selection, measured latency, private recent history and new request passed",
    );
  } catch (error) {
    if (page) {
      await page.screenshot({ path: path.join(out, "failed.png") });
      console.error(errors, (await page.locator("body").innerText()).slice(-540));
    }
    throw error;
  } finally {
    if (browser) await browser.close();
    server.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
