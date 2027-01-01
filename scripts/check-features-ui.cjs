// Launch the production web UI with in-memory IPC and no game, network or user files.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const path = require("node:path");
const { sample, backend, serveDist } = require("./check-mods-ui.cjs");

function featureBackend() {
  const api = window.__TAURI_INTERNALS__,
    original = api.invoke,
    state = window.modTest;
  const initial = {
    renderDistance: "28",
    simulationDistance: "20",
    maxFps: "240",
    enableVsync: "true",
    graphicsMode: "2",
    particles: "0",
    ao: "true",
    entityShadows: "true",
    clouds: "true",
  };
  let video = { ...initial },
    restore = false,
    server = { active: false },
    png;
  const account = { profileId: "test", nickname: "Alex", createdAt: "2025-01-21T00:00:00Z", skinModel: "CLASSIC" };
  state.events = [];
  state.relayState = (internet) => {
    server.internet = internet;
  };
  api.metadata = { currentWebview: { label: "main" }, currentWindow: { label: "main" } };
  const callbacks = new Map(),
    listeners = new Map();
  let callbackId = 0;
  api.transformCallback = (cb) => {
    callbacks.set(++callbackId, cb);
    return callbackId;
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, id) {
      callbacks.delete(id);
      listeners.get(event)?.delete(id);
    },
  };
  state.drop = (paths) => {
    for (const event of ["tauri://drag-enter", "tauri://drag-drop"]) {
      const ids = listeners.get(event);
      if (!ids?.size) throw new Error("Missing " + event + " listener");
      for (const id of ids) callbacks.get(id)({ id, event, payload: { position: { x: 1, y: 2 }, paths } });
    }
  };
  const changed = () => {
    state.pack.updatedAt = new Date(Date.parse(state.pack.updatedAt) + 1000).toISOString();
    return structuredClone(state.pack);
  };
  const file = (id) => ({
    provider: "modrinth",
    filename: id + ".jar",
    displayName: "Release " + id,
    fileId: id,
    loaders: ["FABRIC"],
    minecraftVersions: ["1.21.1"],
    channel: "RELEASE",
    downloadUrl: "https://cdn.modrinth.com/test.jar",
  });
  state.pack.overrides = {};
  state.pack.managedMods.forEach((m, i) => {
    m.displayName = m.projectName;
    m.modrinthVersionId = "old" + i;
    state.previews[i].sizeBytes = 1024 * (i + 3);
  });
  api.invoke = async (command, args = {}) => {
    if (!["together_status", "get_settings"].includes(command)) state.events.push({ command, args });
    switch (command) {
      case "plugin:event|listen":
        if (!listeners.has(args.event)) listeners.set(args.event, new Set());
        listeners.get(args.event).add(args.handler);
        return args.handler;
      case "plugin:event|unlisten":
        return;
      case "launch_instance":
        if (args.togetherSession) return { success: true, code: 0 };
        return {
          success: false,
          code: -1,
          logTail: ["Mixin apply failed"],
          diagnosis: {
            modId: "m0",
            relatedId: null,
            canDisable: true,
            evidence: "Mixin apply failed example from mod m0",
            recommendation: "В отчёте указан m0. Проверьте его версию и зависимости.",
          },
        };
      case "list_profiles":
        return [account];
      case "get_profile_skin":
        return png;
      case "set_profile_skin":
        png = args.png;
        return { ...account, skinId: "user", skinModel: args.model };
      case "wardrobe_page":
        return {
          skins: [
            {
              uuid: args.after ? "2".repeat(32) : "1".repeat(32),
              name: (args.filter || "Gallery") + (args.after ? " 2" : " 1"),
              texture: "a".repeat(64),
            },
          ],
          next: args.after ? null : "b".repeat(32),
        };
      case "wardrobe_texture": {
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 64;
        canvas.getContext("2d").fillRect(0, 0, 64, 64);
        const blob = await new Promise((resolve) => canvas.toBlob(resolve));
        return blob.arrayBuffer();
      }
      case "export_skin":
        return true;
      case "pack_cover":
        return null;
      case "select_cover":
        return state.previews[0].iconUrl;
      case "world_copies":
        return {
          enabled: true,
          snapshots: [{ id: "fixture-room", name: "world", created: Date.now(), automatic: false, bytes: 8900000 }],
          message: { backup: "Копия создана", export: "Архив сохранён", import: "Мир получен" }[args.which],
        };
      case "together_status":
        return structuredClone(server);
      case "plugin:clipboard-manager|write_text":
        state.clipboard = args.text;
        return;
      case "plugin:clipboard-manager|read_text":
        return state.clipboard;
      case "together_preview":
        return {
          stamp: "abc",
          lan: "192.168.10.5",
          networks: [
            { address: "192.168.10.5", name: "Wi-Fi" },
            { address: "10.0.0.5", name: "Вторая сеть" },
          ],
          plan: {
            issues: [],
            files: [
              { name: "Client", filename: "client.jar", excluded: "Только клиент", included: false },
              { name: "Shared", filename: "both.jar", included: !args.omit.includes("both.jar") },
            ],
          },
        };
      case "start_together":
        server = {
          instanceId: "test",
          active: true,
          phase: "Сервер работает",
          log: ["Ready"],
          ready: true,
          role: "host",
          mode: args.options.mode,
          profileId: args.options.profileId,
          nickname: "Alex",
          participants: [],
          sessionId: "my-room",
          internet: args.options.internet ? "online" : null,
          lan: args.options.address === "127.0.0.1" ? null : args.options.address,
          address: (args.options.mode === "offline" ? "127.0.0.1" : args.options.address) + ":" + args.options.port,
        };
        return;
      case "together_networks":
        if (state.noLan) return [];
        return [
          { address: "192.168.10.5", name: "Wi-Fi" },
          { address: "10.0.0.5", name: "Вторая сеть" },
        ];
      case "share_together":
        if (args.sessionId !== server.sessionId || server.role !== "host" || server.mode !== "offline")
          throw Error("Unexpected room");
        server = {
          ...server,
          lan: args.address,
          internet: args.internet ? state.openAs || "online" : null,
          participants: [],
        };
        return;
      case "invite_together":
        server.participants.push({ nickname: args.nickname, connected: false, expiresIn: 599 });
        state.arrival = () => {
          server.participants[0].connected = true;
          if (server.internet) server.participants[0].link = { direct: true, rttMs: 27 };
        };
        return (server.internet ? "CT2-" : "CT1-") + "x".repeat(90);
      case "revoke_together":
        server.participants = server.participants.filter((p) => p.nickname !== args.nickname);
        return;
      case "together_inspect":
        return {owner:"Mira",id:"match",names:[],bytes:0,elapsedMs:16};
      case "join_together":
        server = {
          instanceId: args.instanceId,
          profileId: args.profileId,
          sessionId: "visiting",
          nickname: "Alex",
          log: [],
          role: "guest",
          internet: args.code.startsWith("CT2-") ? "online" : null,
          link: args.code.startsWith("CT2-") ? { direct: false, rttMs: 83 } : null,
          mode: "offline",
          active: true,
          ready: true,
          phase: "Вы в комнате",
          address: "127.0.0.1:53201",
          participants: [],
        };
        return;
      case "stop_together":
        server = { ...server, active: false, ready: false, phase: "Сервер остановлен" };
        return;
      case "cjava_profile":
        state.live ??= {
          supported:true,configured:true,
          options:{features:["battery","adaptive","minimized","warnings","autoTune","mods"],goal:60,cpuLimit:95,gpuLimit:88},
          history:[{at:Date.now(),goal:60,nextCap:10,host:true,advice:["gpu","startup"],metrics:{
            durationMs:60000,frames:2700,windows:30,low:12,gpuBusy:10,withGpu:12,withCpu:0,cpuBusy:0,heapPressure:0,changes:2,
            baseChunks:12,minChunks:10,heapMib:4096,peakHeap:3200,peakCpu:0,peakGpu:77,p99Ms:44
          },mods:[{file:"fixture-loader.jar",ms:800}]}],
        };
        if(args.options){state.live.options=args.options;state.live.configured=true;}
        if(args.clear)state.live.history=[];
        return structuredClone(state.live);
      case "hardware_profile":
        return {
          cpu: "AMD Ryzen 5 7535HS",
          cores: 6,
          threads: 12,
          installedMib: 16384,
          totalMib: 14078,
          freeMib: 6500,
          laptop: true,
          onBattery: false,
          gpus: [{ name: "AMD Radeon(TM) 660M", vramMib: 2048, width: 2560, height: 1600, hz: 60 }],
        };
      case "video_options":
        if (args.restore) {
          video = { ...initial };
          restore = false;
        }
        if (args.desired) {
          if (JSON.stringify(args.expected) !== JSON.stringify(video)) throw new Error("Missing current settings");
          video = { ...video, ...args.desired };
          restore = true;
        }
        return { current: video, canRestore: restore };
      case "set_pack_runtime":
        state.pack.overrides = { memoryMib: args.memory, javaExecutable: args.java, extraJvmArgs: args.args };
        return structuredClone(state.pack);
      case "benchmark_worlds":
        return ["Test world"];
      case "run_benchmark":
        return {
          stats: {
            averageFps: args.omit.length ? 70 : 60,
            frameCount: 3600,
            durationMs: 60000,
            p95Ms: 17,
            p99Ms: 21,
            over50Ms: 7,
            over100Ms: 1,
          },
          startupMs: 12300,
          javaMajor: 21,
          heapMib: 3584,
          fingerprint: "worldA",
          composition: "sameMods",
          omitted: args.omit,
          renderAgent: true,
        };
      case "export_mrpack":
        return { path: "example.mrpack", linked: 2, included: 0, settings: 0 };
      case "import_mrpack":
        return { ...state.blank, id: "imported", displayName: "Imported example" };
      case "duplicate_jars":
        return [[state.previews[0].filename, state.previews[1].filename]];
      case "preview_mod_updates":
        return state.noUpdates
          ? []
          : [0, 1].map((i) => ({ modId: "m" + i, current: "old" + i, file: file("new" + i) }));
      case "list_content_files":
        return [file("newer"), file("earlier")];
      case "pin_mod":
        state.pack.overrides.pinnedMods = args.pinned ? [args.modId] : [];
        return changed();
      case "update_selected_mods":
        for (const selected of args.choices) {
          const m = state.pack.managedMods.find((m) => m.id === selected.modId);
          if (m.modrinthVersionId !== selected.current) throw Error("Stale mod");
          m.modrinthVersionId = selected.fileId;
        }
        return { instance: changed(), updated: args.choices.length, skipped: [] };
      case "batch_mods":
        if (args.remove) state.pack.managedMods = state.pack.managedMods.filter((m) => !args.ids.includes(m.id));
        else
          state.pack.managedMods
            .filter((m) => args.ids.includes(m.id))
            .forEach((m) => {
              m.enabled = false;
            });
        return changed();
      case "install_local_jars":
        return changed();
      case "list_loader_versions":
        return [{ stable: true, version: "0.20.1" }];
      case "create_instance":
        return { ...state.blank, id: "new", displayName: args.displayName };
      default:
        return original(command, args);
    }
  };
}

async function main() {
  const { server, out } = await serveDist("features-ui");
  let browser, page;
  const errors = [];
  try {
    browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
    page = await browser.newPage({ viewport: { width: 1080, height: 740 }, reducedMotion: "reduce" });
    page.setDefaultTimeout(15000);
    page.on("pageerror", (e) => errors.push(e.message));
    const fixture = await sample();
    await page.addInitScript({
      content: "(" + backend.toString() + ")(" + JSON.stringify(fixture) + ");(" + featureBackend.toString() + ")();",
    });
    const origin = "http://127.0.0.1:" + server.address().port;
    await page.route("**/*", (route) =>
      route
        .request()
        .url()
        .startsWith(origin + "/")
        ? route.continue()
        : route.abort(),
    );
    await page.goto(origin);
    const button = (name, root = page) => root.getByRole("button", { name, exact: true });
    const tool = page.locator("dialog[open]").last();
    const close = async () => {
      await button("Закрыть", tool).first().click();
      await page.locator("dialog[open]").waitFor({ state: "hidden" });
    };
    const shot = async (label) => {
      await page.mouse.move(1, 1);
      await page.screenshot({ path: path.join(out, label + ".png") });
    };
    const card = page.locator(".instance-card").filter({ hasText: "Test" }).first();
    async function menu(name) {
      if (name === "Играть с друзьями") {
        await card.getByRole("button", { name: "Меню сборки Test" }).click();
        await page.getByText(name, { exact: true }).last().waitFor();
        await shot("room-menu");
      } else {
        await card.click({ button: "right" });
      }
      await page.getByText(name, { exact: true }).last().click();
      await tool.waitFor();
    }
    async function checkPanelWidths() {
      const bad = await page.evaluate(() =>
        [
          ...document.querySelectorAll(
            "dialog[open] .panel-body,dialog[open]>section,.panel-tabs,.skin-shelf,.skin-tiles,.skin-inspector,.lab-specs,.panel-row,.panel-item,.together-controls,.skin-editor-grid,.wardrobe-layout,.outfit-controls,.outfit-swatches,.outfit-grid",
          ),
        ]
          .filter((el) => el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 2)
          .map((el) => [el.className, el.clientWidth, el.scrollWidth]),
      );
      assert.deepEqual(bad, [], "overflow at " + page.viewportSize().width + " " + JSON.stringify(bad));
    }
    await card.waitFor();
    await shot("library");
    await menu("Производительность");
    const cpu = tool.getByText(/7535HS/);
    const system = tool.getByText("Мой компьютер", { exact: true });
    await system.waitFor();
    assert.equal(await cpu.isVisible(), false);
    await system.click();
    await cpu.waitFor();
    await checkPanelWidths();
    await system.click();
    await button("144", tool).click();
    await button("Ноутбук", tool).click();
    assert.equal(await button("144", tool).isDisabled(), true);
    assert.equal(await button("60", tool).getAttribute("aria-pressed"), "true");
    await button("Слабый ПК", tool).click();
    assert.equal(await button("144", tool).getAttribute("aria-pressed"), "true");
    await button("60", tool).click();
    await shot("optimizer");
    assert.ok((await tool.locator(".lab-preview strong").count()) <= 3);
    const advice = tool.getByText("Почему такие настройки");
    await advice.click();
    await tool.getByText(/Реальную скорость покажет тест FPS/).waitFor();
    await advice.click();
    await checkPanelWidths();
    await tool.getByRole("button", { name: /Применить графику/ }).click();
    await button("Вернуть прежние", tool).click();
    await tool.getByText(/значения восстановлены/).waitFor();
    await button("В игре",tool).click();
    await tool.getByText("45 FPS в среднем").waitFor();
    await tool.getByText(/При просадках была загружена видеокарта/).waitFor();
    const helper=tool.getByLabel("Помощник CJAVA");
    assert.equal(await helper.isChecked(),false);
    await helper.check();
    await button("120",tool).click();
    await tool.getByLabel("Показывать FPS и память поверх игры").check();
    await shot("cjava");
    await tool.getByText("Настроить помощника").click();
    await tool.getByLabel("Снижать нагрузку при сворачивании").uncheck();
    await tool.getByLabel("Порог GPU",{exact:true}).selectOption("90");
    await shot("cjava-controls");
    await tool.getByText("Настроить помощника").click();
    await tool.getByText("Время запуска модов",{exact:true}).click();
    await tool.getByText("fixture-loader.jar").waitFor();
    await tool.getByText("Подробности замера").click();
    await tool.getByText(/Пиковая температура · GPU 77/).waitFor();
    assert.equal(await tool.getByText(/CPU 0 °/).count(),0);
    const live=await page.evaluate(()=>window.modTest.live.options);
    assert.equal(live.goal,120);
    assert.equal(live.gpuLimit,90);
    assert.ok(live.features.includes("overlay")&&!live.features.includes("minimized"));
    await tool.getByText("Управление историей").click();
    await button("Стереть замеры CJAVA этой сборки",tool).click();
    await helper.uncheck();
    await helper.check();
    assert.equal(await button("120",tool).getAttribute("aria-pressed"),"true");
    await checkPanelWidths();
    await button("Java и память", tool).click();
    assert.equal(await tool.getByLabel("Аргументы JVM сборки").isVisible(), false);
    await page.getByLabel("Память сборки в МБ").fill("3584");
    await shot("runtime");
    await button("Сохранить", tool).click();
    await tool.getByText(/Сохранено только/).waitFor();
    await button("Тест FPS", tool).click();
    const compareGroup = tool.getByText("Сравнить моды", { exact: true });
    await compareGroup.waitFor();
    assert.equal(await tool.locator(".panel-list input").first().isVisible(), false);
    await shot("benchmark");
    await compareGroup.click();
    await tool.locator(".panel-list input").first().check();
    await shot("benchmark-options");
    await button("Запустить сравнение", tool).click();
    await tool.getByText("Подробные результаты").waitFor();
    assert.equal(await tool.locator(".lab-table").first().isVisible(), false);
    const passes = await page.evaluate(() =>
      window.modTest.events.filter((e) => e.command === "run_benchmark").map((e) => e.args.omit),
    );
    assert.deepEqual(passes, [[], ["m0"]]);
    await tool.getByText("Итог сравнения").waitFor();
    await shot("history");
    await checkPanelWidths();
    await button("Тест FPS", tool).click();
    await compareGroup.click();
    await tool.getByRole("checkbox", { name: /Fabric API/ }).check();
    await button("Добавить зависимые к исключениям", tool).click();
    await tool.getByRole("checkbox", { name: /по три замера/ }).check();
    await button("Запустить сравнение", tool).click();
    await tool.getByText("Итог трёх повторов").waitFor();
    const sequence = await page.evaluate(() =>
      window.modTest.events
        .filter((e) => e.command === "run_benchmark")
        .slice(-6)
        .map((e) => e.args.omit.length),
    );
    assert.deepEqual(sequence, [0, 2, 2, 0, 0, 2]);
    await tool.getByText("Подробные результаты").click();
    await tool.getByText("Лимит памяти JVM, МиБ").waitFor();
    await shot("repeat-history");
    await checkPanelWidths();
    await close();
    console.log("Settings, restore, Java, paired measurements and history passed");
    await menu("Обложка сборки");
    await button("Скриншоты из игры", tool).click();
    const preview = tool.locator("canvas");
    await preview.waitFor();
    await shot("cover");
    const scale = tool.getByRole("slider", { name: "Масштаб" });
    await scale.press("ArrowRight");
    assert.equal(await scale.inputValue(), "101");
    const canvasState = () => preview.evaluate((el) => el.toDataURL("image/jpeg", 0.5));
    const previous = await canvasState();
    const box = await preview.boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 3, { steps: 5 });
    await page.mouse.up();
    assert.ok(previous !== (await canvasState()), "The selected crop moves when dragged");
    await preview.press("ArrowDown");
    await button("Сбросить", tool).click();
    assert.equal(await scale.inputValue(), "100");
    await button("Сохранить", tool).click();
    assert.ok(
      await page.evaluate(
        () => window.modTest.events.find((e) => e.command === "set_pack_cover").args.jpeg.length > 100,
      ),
    );
    await menu("Экспорт .mrpack");
    const lookupChoice = tool.getByRole("checkbox", { name: /Найти моды на Modrinth/ });
    assert.equal(await lookupChoice.isVisible(), false);
    await shot("exchange");
    await tool.getByText("Что добавить в архив").click();
    assert.equal(await lookupChoice.isChecked(), false);
    await lookupChoice.check();
    await button("Сохранить .mrpack", tool).click();
    await tool.getByText("Архив готов").waitFor();
    assert.equal(
      await page.evaluate(() => window.modTest.events.find((e) => e.command === "export_mrpack").args.lookup),
      "hashes",
    );
    await close();
    await button("Импорт .mrpack").click();
    await shot("import");
    assert.equal(await tool.getByRole("checkbox", { name: /Необязательные файлы/ }).isVisible(), false);
    await button("Выбрать .mrpack", tool).click();
    await page.getByText("Imported example", { exact: true }).first().waitFor();
    await page.setViewportSize({ width: 860, height: 600 });
    await menu("Играть с друзьями");
    const start = button("Создать комнату", tool);
    const accept = tool.getByRole("checkbox", { name: /Принимаю условия/ });
    const options = tool.locator("summary").filter({ hasText: "Настройки комнаты" });
    const roomEvents = (name) =>
      page.evaluate((cmd) => window.modTest.events.filter((e) => e.command === cmd).map((e) => e.args), name);
    await start.waitFor();
    assert.equal(await start.isDisabled(), true);
    assert.equal(await button("Создать", tool).getAttribute("aria-pressed"), "true");
    assert.equal(await button("Играть одному", tool).getAttribute("aria-pressed"), "true");
    assert.equal(await tool.getByLabel("Порт", { exact: true }).isVisible(), false);
    await checkPanelWidths();
    await shot("together");
    await button("Локальная сеть", tool).click();
    await shot("room-create");
    await options.click();
    assert.equal(await tool.getByRole("combobox", { name: "Профили", exact: true }).inputValue(), "offline");
    const network = tool.getByRole("combobox", { name: "Сеть", exact: true });
    assert.equal(await network.inputValue(), "192.168.10.5");
    assert.equal(await network.locator("option:checked").innerText(), "Wi-Fi · 192.168.10.5");
    await network.selectOption("10.0.0.5");
    await shot("room-networks");
    const roomCopies = button("Мир и копии", tool);
    await roomCopies.scrollIntoViewIfNeeded();
    await shot("room-files");
    await roomCopies.click();
    await button("Создать копию", tool).click();
    await tool.getByText("Копия создана").waitFor();
    await checkPanelWidths();
    await shot("room-copies");
    await button("Передать", tool).click();
    await tool.getByText(/данные игроков/).waitFor();
    await shot("room-export");
    await button("Сохранить ZIP", tool).click();
    await tool.getByText("Архив сохранён").waitFor();
    await button("Принять мир", tool).click();
    await tool.getByText(/Сначала сохраним предыдущий/).waitFor();
    await shot("room-import");
    await button("Выбрать архив", tool).click();
    await tool.getByText("Мир получен").waitFor();
    const transfers = (await roomEvents("world_copies")).filter((a) => a.which !== "list");
    assert.deepEqual(transfers.map((a) => a.which), ["backup", "export", "import"]);
    assert.equal(transfers[1].id, "fixture-room");
    assert.ok(transfers.every((a) => a.target.instanceId && a.target.room === "offline"));
    await button("Закрыть", tool).first().click();
    await roomCopies.waitFor();
    await tool.getByLabel("Сложность").selectOption("hard");
    await tool.getByLabel("Режим игры").selectOption("creative");
    await tool.getByLabel("Дальность").selectOption("12");
    await tool.getByLabel("Игроков").selectOption("6");
    await tool.getByLabel("Память сервера").selectOption("3072");
    await tool.getByLabel("Порт", { exact: true }).fill("25566");
    await tool.getByRole("checkbox", { name: /Shared/ }).uncheck();
    await tool.getByText("Моды · 0 из 2").waitFor();
    await checkPanelWidths();
    await options.click();
    await accept.check();
    await start.click();
    await tool.getByText("Комната готова").waitFor();
    const host = (await roomEvents("start_together")).at(-1).options;
    assert.equal(host.mode, "offline");
    assert.equal(host.profileId, "test");
    assert.equal(host.address, "10.0.0.5");
    assert.equal(host.port, 25566);
    assert.deepEqual(host.rules,{difficulty:"hard",gamemode:"creative",distance:12});
    assert.equal(host.acceptEula, true);
    assert.deepEqual(host.omit, ["both.jar"]);
    assert.equal(await tool.getByText("127.0.0.1:25566").isVisible(), false);
    await shot("room-host");
    await tool.getByLabel("Ник друга").fill("aLeX");
    assert.equal(await button("Создать код", tool).isDisabled(), true);
    await tool.getByLabel("Ник друга").fill("Mira");
    await button("Создать код", tool).click();
    await button("Скопировать код", tool).click();
    await tool.getByText("Скопировано", { exact: true }).waitFor();
    await page.waitForTimeout(1100);
    await shot("room-invite");
    assert.equal(await page.evaluate(() => window.modTest.clipboard.startsWith("CT1-")), true);
    assert.equal(await page.evaluate(() => JSON.stringify(localStorage).includes("CT1-")), false);
    assert.deepEqual((await roomEvents("invite_together")).at(-1), { sessionId: "my-room", nickname: "Mira" });
    await button("Отозвать код", tool).click();
    await tool.getByLabel("Ник друга").fill("Mira");
    await button("Создать код", tool).click();
    await tool.getByText("Код для Mira").waitFor();
    await page.evaluate(() => window.modTest.arrival());
    await tool.getByText("В комнате", { exact: true }).waitFor();
    assert.equal(await button("Показать код", tool).count(), 0);
    await shot("room-friends");
    await checkPanelWidths();
    await button("Закрыть вход", tool).click();
    await button("Да, закрыть вход", tool).waitFor();
    assert.equal((await roomEvents("share_together")).length, 0);
    await button("Отмена", tool).click();
    await button("Отключить", tool).click();
    await button("Да, отключить", tool).click();
    assert.deepEqual((await roomEvents("revoke_together")).at(-1), { sessionId: "my-room", nickname: "Mira" });
    await button("Закрыть вход", tool).click();
    await button("Позвать друзей", tool).waitFor();
    assert.equal(await tool.getByLabel("Ник друга").count(), 0);
    await shot("room-private");
    await button("Позвать друзей", tool).click();
    await button("Локальная сеть", tool).click();
    await tool.getByText("Выбрать сеть").click();
    const shareNetwork = tool.getByLabel("Сеть для друзей");
    assert.equal(await shareNetwork.locator("option:checked").innerText(), "Wi-Fi · 192.168.10.5");
    await shareNetwork.selectOption("10.0.0.5");
    await button("Открыть вход по коду", tool).click();
    await tool.getByLabel("Ник друга").fill("Nik");
    await button("Создать код", tool).click();
    await tool.getByText("Код для Nik").waitFor();
    await button("Закрыть вход", tool).click();
    await button("Да, закрыть вход", tool).click();
    await button("Позвать друзей", tool).waitFor();
    assert.deepEqual(
      (await roomEvents("share_together")).map((e) => e.address),
      [null, "10.0.0.5", null],
    );
    await page.evaluate(() => {
      window.modTest.noLan = true;
      window.modTest.openAs = "opening";
    });
    await button("Позвать друзей", tool).click();
    assert.ok(await button("Локальная сеть", tool).isDisabled());
    await button("Открыть вход по коду", tool).click();
    await tool.getByText(/Открываем вход через интернет/).waitFor();
    assert.equal(await tool.getByLabel("Ник друга").count(), 0);
    assert.ok(await button("Войти в игру", tool).isEnabled());
    await button("Отмена", tool).click();
    await page.evaluate(() => {
      window.modTest.openAs = "online";
    });
    await button("Позвать друзей", tool).click();
    assert.equal(await button("Через интернет", tool).getAttribute("aria-pressed"), "true");
    await button("Открыть вход по коду", tool).click();
    assert.deepEqual((await roomEvents("share_together")).at(-1), {
      sessionId: "my-room",
      address: null,
      internet: true,
    });
    await tool.getByLabel("Ник друга").fill("Mira");
    await button("Создать код", tool).click();
    await button("Скопировать код", tool).click();
    await tool.getByText("Скопировано", { exact: true }).waitFor();
    assert.ok(await page.evaluate(() => window.modTest.clipboard.startsWith("CT2-")));
    assert.ok(!(await page.evaluate(() => JSON.stringify(localStorage).includes("CT2-"))));
    await page.evaluate(() => window.modTest.arrival());
    await tool.getByText("Напрямую · 27 мс").waitFor();
    await checkPanelWidths();
    await shot("room-internet");
    await page.evaluate(() => window.modTest.relayState("reconnecting"));
    await tool.getByText(/Восстанавливаем связь с ретранслятором/).waitFor();
    await tool.getByLabel("Ник друга").fill("Other");
    assert.ok(await button("Создать код", tool).isDisabled());
    assert.ok(await button("Отключить", tool).isEnabled());
    await page.evaluate(() => window.modTest.relayState("online"));
    await tool.getByText(/Восстанавливаем связь с ретранслятором/).waitFor({ state: "hidden" });
    assert.ok(await button("Создать код", tool).isEnabled());
    await button("Закрыть вход", tool).click();
    await button("Да, закрыть вход", tool).click();
    await button("Позвать друзей", tool).waitFor();
    assert.equal((await roomEvents("start_together")).length, 1);
    assert.equal((await roomEvents("stop_together")).length, 0);
    await button("Войти в игру", tool).click();
    await page.locator(".together-indicator").click();
    assert.equal((await roomEvents("launch_instance")).at(-1).togetherSession, "my-room");
    await button("Закрыть комнату", tool).click();
    await start.waitFor();
    await close();
    await menu("Играть с друзьями");
    await options.click();
    await tool.getByText("Моды · 0 из 2").waitFor();
    assert.equal(await button("Играть одному", tool).getAttribute("aria-pressed"), "true");
    assert.equal(await tool.getByLabel("Порт", { exact: true }).inputValue(), "25566");
    assert.equal(await tool.getByLabel("Игроков").inputValue(), "6");
    assert.equal(await tool.getByLabel("Память сервера").inputValue(), "3072");
    assert.equal(await tool.getByRole("checkbox", { name: /Shared/ }).isChecked(), false);
    assert.equal(await accept.isChecked(), false);
    await button("Через интернет", tool).click();
    await options.click();
    await checkPanelWidths();
    await shot("room-online-create");
    await accept.check();
    await start.click();
    await tool.getByLabel("Ник друга").waitFor();
    const online = (await roomEvents("start_together")).at(-1).options;
    assert.equal(online.address, "127.0.0.1");
    assert.equal(online.internet, true);
    await button("Закрыть комнату", tool).click();
    await start.waitFor();
    await options.click();
    await tool.getByRole("combobox", { name: "Профили", exact: true }).selectOption("microsoft");
    assert.equal(await button("Через интернет", tool).count(), 0);
    await button("Локальная сеть", tool).click();
    await accept.check();
    await start.click();
    await tool.getByText("192.168.10.5:25566").waitFor();
    assert.equal(await tool.getByLabel("Ник друга").count(), 0);
    assert.equal((await roomEvents("start_together")).at(-1).options.mode, "microsoft");
    await button("Закрыть комнату", tool).click();
    await start.waitFor();
    await close();
    await menu("Играть с друзьями");
    assert.equal(await button("Играть одному", tool).getAttribute("aria-pressed"), "true");
    await button("Войти по коду", tool).click();
    await shot("room-join");
    assert.ok(await button("Подключиться", tool).isDisabled());
    await tool.getByLabel("Код от друга").fill("CT1-" + "x".repeat(90));
    assert.ok(await button("Подключиться", tool).isEnabled());
    await tool.getByLabel("Код от друга").fill("CT2-" + "x".repeat(83));
    assert.ok(await button("Подключиться", tool).isDisabled());
    await tool.getByLabel("Код от друга").fill("wrong");
    assert.ok(await button("Подключиться", tool).isDisabled());
    await button("Вставить", tool).click();
    await page.waitForFunction(() => document.querySelector("#together-ticket")?.type === "password");
    await button("Подключиться", tool).click();
    await tool.getByText("Вы в комнате").waitFor();
    await tool.getByText(/Ретранслятор · 83 мс/).waitFor();
    await shot("room-guest");
    assert.equal(await button("Позвать друзей", tool).count(), 0);
    assert.equal(await button("Закрыть вход", tool).count(), 0);
    await tool.getByText("Подключиться вручную", { exact: true }).click();
    await tool.getByText("127.0.0.1:53201").waitFor();
    await checkPanelWidths();
    await button("Войти в игру", tool).click();
    await page.locator(".together-indicator").click();
    const launch = (await roomEvents("launch_instance")).at(-1);
    assert.equal(launch.togetherSession, "visiting");
    assert.equal(launch.profileId, "test");
    assert.ok(!/CT[12]-/.test(JSON.stringify(launch)));
    await button("Выйти из комнаты", tool).click();
    await button("Подключиться", tool).waitFor();
    await button("Создать", tool).click();
    await start.waitFor();
    await close();
    console.log(
      "Together LAN and internet, host, personalized invitations, revocation, guest, Microsoft, EULA, launch and local-only settings passed",
    );
    await button("Личный кабинет Alex").click();
    await button("Гардероб").click();
    await tool.locator(".skin-tile img").nth(17).waitFor();
    await shot("wardrobe-small");
    await button("Конструктор образа", tool).click();
    await tool.getByLabel("Костюм", { exact: true }).selectOption("8");
    await button("Одежда 7", tool).click();
    await button("Волосы 3", tool).click();
    await button("Вариант 3", tool).click();
    assert.equal(await button("Одежда 7", tool).getAttribute("aria-pressed"), "true");
    const chosenDesign = await tool.locator("aside strong").textContent();
    assert.match(chosenDesign, /Рыцарь №[0-9]+/);
    await shot("outfit");
    await checkPanelWidths();
    await button("Выбрать образ", tool).click();
    assert.equal(await tool.getByLabel("Название скина").inputValue(), chosenDesign);
    await button("Конструктор образа", tool).click();
    assert.equal(await button("Вариант 3", tool).getAttribute("aria-pressed"), "true");
    await button("Отделка 9", tool).click();
    await button("Сбросить", tool).click();
    assert.equal(await tool.locator("aside strong").textContent(), chosenDesign);
    await button("Отмена", tool).click();
    await checkPanelWidths();
    await button("MineSkin", tool).click();
    await tool.getByText("Gallery 1").click();
    await tool.getByLabel("Поиск скинов MineSkin").fill("Knight");
    await button("Найти", tool).click();
    await tool.getByText("Knight 1").click();
    await tool.getByRole("button", { name: /Дальше/ }).click();
    await tool.getByText("Knight 2").click();
    await checkPanelWidths();
    const pageArgs = await page.evaluate(() =>
      window.modTest.events.filter((a) => a.command === "wardrobe_page").map((a) => a.args),
    );
    assert.deepEqual(pageArgs.at(-1), { after: "b".repeat(32), filter: "Knight" });
    await button("Все скины", tool).click();
    await tool.getByText("Gallery 1").waitFor();
    await button("Мастерская", tool).click();
    await page.setViewportSize({ width: 1280, height: 830 });
    await tool.locator(".skin-tile").first().click();
    await shot("wardrobe-large");
    await tool.getByLabel("Стиль одежды").selectOption("4");
    await tool.locator(".skin-tile").first().click();
    await button("Случайный", tool).click();
    await button("Изменить", tool).click();
    await page.getByLabel("Область скина").selectOption("2");
    const canvas = page.locator(".skin-editor canvas");
    await canvas.click({ position: { x: 55, y: 101 } });
    await button("↶ Отменить", tool).click();
    await button("↷ Вернуть", tool).click();
    await shot("editor");
    await checkPanelWidths();
    await button("Готово", tool).click();
    await tool.getByLabel("Название скина").fill("Check 1");
    await tool.getByLabel("Добавить в коллекцию").fill("Новая");
    await button("Сохранить", tool).click();
    await tool.getByText(/Добавлено в/).waitFor();
    await button("Надеть", tool).click();
    await tool.getByText(/Новый скин появится/).waitFor();
    await button("История", tool).click();
    await tool.locator(".skin-tile img").first().waitFor();
    await page.reload();
    await button("Личный кабинет Alex").click();
    await button("Гардероб").click();
    await button("Коллекции", tool).click();
    await tool.getByLabel("Коллекция", { exact: true }).selectOption("Новая");
    await tool.getByText("Check 1", { exact: true }).click();
    await button("Экспорт PNG", tool).click();
    await tool.getByText("PNG сохранён").waitFor();
    await checkPanelWidths();
    const skins = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 64;
      const ctx = canvas.getContext("2d");
      return Array.from({ length: 120 }, (_, i) => {
        ctx.fillStyle = "rgb(24,118," + i + ")";
        ctx.fillRect(0, 0, 64, 64);
        return canvas.toDataURL("image/png").split(",")[1];
      });
    });
    const files = skins.map((s, i) => ({
      name: "my-collection-" + i + ".png",
      mimeType: "image/png",
      buffer: Buffer.from(s, "base64"),
    }));
    const picker = tool.locator('input[aria-label="PNG для коллекции"]');
    await picker.setInputFiles([
      ...files,
      { ...files[0], name: "same.png" },
      { ...files[0], name: "invalid.png", buffer: Buffer.from("not-png") },
    ]);
    await tool.getByText(/Добавлено в «Новая» · 120 · Повторов 1 · Пропущено 1/).waitFor({ timeout: 60000 });
    await tool.getByPlaceholder("Поиск по названию").fill("my-collection-0");
    await tool.getByText("my-collection-0", { exact: true }).click();
    await picker.setInputFiles([{ ...files[0], name: "another-name.png" }]);
    await tool.getByText(/Добавлено в «Новая» · 0 · Повторов 1/).waitFor();
    await tool.getByPlaceholder("Поиск по названию").fill("my-collection-0");
    await tool.getByText("my-collection-0", { exact: true }).waitFor();
    await shot("own-collection");
    await checkPanelWidths();
    await close();
    console.log("120 local PNGs, duplicate suppression across imports, damaged file, paging and search passed");
    console.log(
      "Wardrobe, public skin search with pagination, 18 designs, pixel edit, undo, redo, history, persistence and export passed",
    );
    await page.locator(".nav-item").first().click();
    await card.locator(".card-mods").click();
    await button("Инструменты").click();
    await button("Связи", tool).click();
    await shot("graph");
    await button("Дубликаты", tool).click();
    await tool
      .getByText(/Дубликатов нет|Одинаковые файлы|Один мод в нескольких файлах/)
      .first()
      .waitFor();
    await shot("duplicates");
    await button("Сравнить", tool).click();
    await checkPanelWidths();
    await shot("comparison");
    await close();
    const noDialog = () => page.locator("dialog[open]").waitFor({ state: "hidden" });
    const eventsFor = (name) =>
      page.evaluate((name) => window.modTest.events.filter((e) => e.command === name).map((e) => e.args), name);
    await button("Обновить все").click();
    await tool.getByText(/new0\.jar/).waitFor();
    assert.equal((await eventsFor("update_selected_mods")).length, 0);
    await tool.getByRole("checkbox").nth(1).uncheck();
    await button("Обновить · 1", tool).click();
    await noDialog();
    assert.deepEqual((await eventsFor("update_selected_mods")).at(-1).choices, [
      { modId: "m0", current: "old0", fileId: "new0" },
    ]);
    await page.evaluate(() => (window.modTest.noUpdates = true));
    await button("Обновить все").click();
    await tool.getByText("Доступных обновлений нет").waitFor();
    await close();
    const versionDialog = async (pinned = false) => {
      await button("Управление Lithium").click();
      await button(pinned ? "Версия закреплена" : "Версии и закрепление").click();
      await tool.getByText("Release earlier").waitFor();
    };
    await versionDialog();
    await button("Закрепить версию", tool).click();
    await noDialog();
    await versionDialog(true);
    assert.ok(await button("Сменить версию", tool).isDisabled());
    await button("Открепить", tool).click();
    await noDialog();
    await versionDialog();
    await tool.getByText("Release earlier").click();
    await button("Сменить версию", tool).click();
    await noDialog();
    assert.deepEqual((await eventsFor("update_selected_mods")).at(-1).choices, [
      { modId: "m1", current: "old1", fileId: "earlier" },
    ]);
    await button("Инструменты").click();
    await tool.getByPlaceholder("Поиск по установленным модам").fill("Lithium");
    await button("Выбрать найденные", tool).click();
    await button("Отключить", tool).click();
    await noDialog();
    assert.deepEqual((await eventsFor("batch_mods")).at(-1), { instanceId: "test", ids: ["m1"], remove: false });
    await button("Инструменты").click();
    await tool.getByText("Lithium", { exact: true }).click();
    await button("Удалить", tool).click();
    await button("Подтвердить удаление", tool).waitFor();
    assert.equal((await eventsFor("batch_mods")).length, 1);
    await button("Отмена", tool).click();
    await close();
    await page.evaluate(() =>
      window.modTest.drop(["E:\\example\\demo.jar", "E:\\example\\readme.md", "E:\\example\\extra.JAR"]),
    );
    await tool.getByText("demo.jar").waitFor();
    await button("Установить · 2", tool).click();
    await noDialog();
    assert.deepEqual((await eventsFor("install_local_jars")).at(-1).files, [
      "E:\\example\\demo.jar",
      "E:\\example\\extra.JAR",
    ]);
    console.log("Mod tools, selected updates, pin, version change, bulk disable, removal confirmation and drop passed");
    await page.locator(".nav-item").first().click();
    await card.click({ button: "right" });
    await page.getByText("Играть", { exact: true }).last().click();
    const crash = page.getByRole("alertdialog");
    const evidence = crash.getByText("Mixin apply failed example from mod m0");
    assert.equal(await evidence.isVisible(), false);
    await button("Отключить m0", crash).waitFor();
    await shot("crash");
    await crash.getByText("Подробности ошибки").click();
    await evidence.waitFor();
    await crash.getByText("Подробности ошибки").click();
    await button("Отключить m0", crash).click();
    await crash.waitFor({ state: "hidden" });
    assert.deepEqual((await eventsFor("set_mod_enabled")).at(-1), { instanceId: "test", modId: "m0", enabled: false });
    console.log("Crash action and exact mod identification passed");
    assert.deepEqual(errors, []);
  } catch (e) {
    if (page) {
      console.error(errors, (await page.locator("body").innerText()).slice(-900));
      await page.screenshot({ path: path.join(out, "failed.png") });
    }
    throw e;
  } finally {
    if (browser) await browser.close();
    server.close();
  }
}
module.exports={featureBackend};
if(require.main===module)main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
