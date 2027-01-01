// Browser integration of the default desktop appearance. No real network, profile or game.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require("playwright");
const { mockLauncher } = require("./check-launcher-ui.cjs");
const { serveDist } = require("./check-mods-ui.cjs");

function flightBackend() {
  const state = window.launcherTest;
  const invoke = window.__TAURI_INTERNALS__.invoke;
  state.starts = [];
  state.cancelCount = 0;
  state.backgroundCount = 0;
  state.progress = { filesDone: 64, filesPlanned: 100, bytesReceived: 0, stage: "RESOURCES", running: false, opening: false };
  window.__TAURI_INTERNALS__.invoke = async (command, args) => {
    switch (command) {
      case "launch_version":
      case "launch_instance": {
        state.starts.push({command, args});
        return new Promise((resolve) => {
          state.complete = () => resolve({ success: true, code: 0 });
          state.fail = () => resolve({ success: false, code: -1, crashHint: "Сбой", logFile: "test.log", logTail: [] });
        });
      }
      case "launch_progress":
        state.animationPending = args.animationPending;
        return structuredClone(state.progress);
      case "cancel_launch": state.cancelCount++; state.complete(); return;
      case "keep_launcher_visible": state.backgroundCount++; return;
      case "transfer_center": return { paused: false, perSecond: 0, count: 0, rows: [], completed: [] };
      case "list_profiles": return [{profileId: "profile", nickname: "Player_123456789", skinModel: "CLASSIC"}];
      default: return invoke(command, args);
    }
  };
}

// Sample the browser's real layout between packets. A steady screenshot
// won't catch partial digits when the speed appears or the task ends.
function measureCaptions(data) {
  const clipped = [];
  for (const show of [true, false]) {
    const row = data.cloneNode(true);
    row.style.visibility = "hidden";
    row.toggleAttribute("data-known", !show);
    const [title, stats, timer] = row.children;
    title.textContent = "Fabric 1.20.1";
    timer.textContent = "100:19";
    stats.setAttribute("data-speed", "");
    stats.firstElementChild.textContent = "123 456 / 999 999";
    stats.lastElementChild.textContent = "1 023,9 МБ/с";
    data.after(row);
    try {
      row.getBoundingClientRect();
      row.toggleAttribute("data-known", show);
      const animations = row.getAnimations({subtree:true});
      if (!animations.length) throw Error("No expansion animation");
      for (const a of animations) a.pause();
      for (let ms = 0; ms <= 500; ms += 10) {
        for (const a of animations) a.currentTime = ms;
        if (title.scrollWidth > title.clientWidth+1) clipped.push(["title",show,ms]);
        for (const span of stats.children) {
          if (+getComputedStyle(span).getPropertyValue("--flight-ink") < .001) continue;
          const range = document.createRange();
          range.selectNodeContents(span);
          const ink = range.getBoundingClientRect(), slot = span.getBoundingClientRect();
          if (ink.left < slot.left-.5 || ink.right > slot.right+.5) clipped.push([span.textContent,show,ms]);
        }
      }
    } finally { row.remove(); }
  }
  return clipped;
}

async function main() {
  const { server, out } = await serveDist("prism");
  const browser = await chromium.launch({ channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge", headless: true });
  const errors = [];
  let page;
  try {
    page = await browser.newPage({ viewport: { width:1280, height:800 }, reducedMotion:"no-preference" });
    page.on("pageerror", e => errors.push(e.message));
    page.on("console", msg => {
      if (/Could not decode the illustration|Prism projection unavailable/.test(msg.text())) errors.push(msg.text());
    });
    page.setDefaultTimeout(7500);
    await page.addInitScript({ content: '(' + mockLauncher.toString() + ')({ generator:true, prism:true });(' + flightBackend.toString() + ')();' });
    const url = "http://127.0.0.1:" + server.address().port;
    await page.goto(url);
    const play = page.locator(".hud .play-button:not(.play-busy):enabled");
    const click = q => page.locator(q).click();
    const snap = async name => {
      await page.mouse.move(0, 390);
      await page.waitForTimeout(360);
      // Allow for PNG encoding under concurrent native builds. Interaction
      // checks retain their shorter timeouts.
      await page.screenshot({path: path.join(out, name + ".png"),timeout:30000});
    };
    await play.waitFor();
    await page.waitForFunction(() => {
      const requested = performance.getEntriesByType("resource").map(entry => entry.name);
      return ["horizon","vortex","daybreak","wisps","moons","orbit","radiance","tempest"].every(name =>
        requested.some(url => url.includes("/assets/"+name+"-") && url.endsWith(".png")));
    });
    assert.equal(await page.locator(".prism-sky").count(), 1);
    assert.equal(await page.locator(".instance-card").count(), 0);
    const viewport = async (width,height) => {
      await page.setViewportSize({width,height});
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const issues = await page.evaluate(() => {
        const list = [];
        const home = document.querySelector(".play-button").getBoundingClientRect();
        if (Math.abs(home.left + home.width/2 - innerWidth / 2) > 2 || home.top < innerHeight*.72)
          list.push("Play must be at the bottom centre");
        const profile = document.querySelector(".rail-profile .rail-label");
        if (!profile.clientWidth || profile.scrollWidth > profile.clientWidth+1) list.push("Clipped nickname");
        const ink = document.querySelector(".prism-sky").getContext("2d").getImageData(0,0,1,1).data;
        if (ink[0] > 10 || ink[1] > 10 || ink[2] > 10 || ink[3] !== 255) list.push("Sky is not black");
        for (const selector of [".prism-menu", ".prism-brand", ".rail-profile", ".library-toggle", ".theme-toggle",
          ".friends-toggle", ".window-controls button", ".play-button", ".vault-trigger", ".quick-options-button"]) {
          const btn = document.querySelector(selector);
          const b = btn.getBoundingClientRect();
          if (!b.width || b.left < 0 || b.top < 0 || b.right > innerWidth+1 || b.bottom > innerHeight+1 ||
              !btn.contains(document.elementFromPoint(b.left+b.width/2,b.top+b.height/2))) list.push(selector);
        }
        return list;
      });
      assert.deepEqual(issues, [], "Prism controls " + width + "x" + height);
    };
    for (const [w,h] of [[860,540],[860,600],[900,600],[960,620],[1024,768],[1152,648],[1440,900],
      [1600,900],[1920,1080],[2150,900],[1280,800]]) {
      await viewport(w,h);
      if (w === 860 || w === 1920) await snap("home-" + w);
    }
    await snap("home");
    const canvasTheme = id => page.waitForFunction(t=>document.querySelector(".prism-sky")?.dataset.theme===t,id);
    await canvasTheme("C");
    await click(".theme-toggle");
    const picker = page.locator(".theme-picker");
    assert.equal(await picker.locator("[aria-pressed=true]").getAttribute("data-theme"),"C");
    await snap("picker");
    await page.keyboard.press("Escape");
    assert.equal(await picker.locator(".theme-options").count(),0);
    const choose = async id => {
      await click(".theme-toggle");
      await picker.locator('[data-theme="'+id+'"]').click();
      await canvasTheme(id);
      assert.equal(await picker.locator(".theme-options").count(),0);
      assert.equal(await page.evaluate(()=>JSON.parse(localStorage.getItem("chelauncher.prism.v1")).theme),id);
    };
    await choose("B");
    await choose("A");
    await page.reload();
    await play.waitFor();
    await canvasTheme("A");
    await page.waitForFunction(()=>performance.getEntriesByType("resource").some(r=>r.name.includes("quasar-dawn")));
    await snap("theme-a");
    await choose("C");
    await click(".quick-options-button");
    await snap("options");
    await page.locator(".quick-loaders").getByRole("radio", {name:/Fabric/}).click();
    await page.keyboard.press("Escape");
    assert.match(await page.locator(".hud .vault-trigger").innerText(),/Fabric/);
    await click(".hud .vault-trigger");
    await snap("versions");
    const loaders = page.getByRole("group", {name:"Загрузчик версии"});
    await loaders.getByRole("button", {name:"Vanilla"}).click();
    assert.equal(await loaders.getByRole("button", {name:"Vanilla"}).getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Escape");
    assert.match(await page.locator(".hud .vault-trigger").innerText(),/Fabric/);
    await click(".hud .vault-trigger");
    assert.equal(await loaders.getByRole("button", {name:"Fabric"}).getAttribute("aria-pressed"), "true");
    await loaders.getByRole("button", {name:"Vanilla"}).click();
    await page.locator(".vault-search input").fill("1.21.1");
    await page.keyboard.press("Enter");
    assert.match(await page.locator(".hud .vault-trigger").innerText(),/Vanilla · 1\.21\.1/);
    await click(".hud .vault-trigger");
    await loaders.getByRole("button", {name:"Fabric"}).click();
    await page.locator(".vault-layers .ore-chip").filter({hasText:"1.21.1"}).first().click();
    assert.match(await page.locator(".hud .vault-trigger").innerText(),/Fabric · 1\.21\.1/);
    await click(".library-toggle");
    await page.locator(".instance-card").first().waitFor();
    assert.equal(await page.locator(".orbit-cover").count(), 3);
    await page.waitForFunction(()=>[...document.querySelectorAll(".orbit-cover")].every(el=>el.width>1));
    await snap("library");
    await page.locator(".card-select").first().click();
    await page.keyboard.press("Escape");
    assert.equal(await page.locator(".instance-card").count(),0);
    // The full tray for a modpack includes a final row for repairing files.
    // Verify clearance from Play both below and above the layout breakpoint.
    for (const [width,height] of [[860,600],[1024,768],[1250,720],[1251,720],[1280,800]]) {
      await page.setViewportSize({width,height});
      await click(".quick-options-button");
      const tray = page.locator(".quick-options .launch-options");
      await tray.getByText("Починить файлы").waitFor();
      const box = await tray.boundingBox();
      const button = await play.boundingBox();
      assert.ok(box && button && box.y > 0 && box.x >= 0 && box.x+box.width <= width &&
        (box.x >= button.x+button.width+8 || box.y+box.height+8 <= button.y),
        "Launch options overlap Play at "+width+"×"+height);
      if (width === 860) await snap("options-860");
      await page.keyboard.press("Escape");
      await tray.waitFor({state:"detached"});
    }
    const canvas = await page.locator(".prism-sky").elementHandle();
    await choose("B");
    await page.waitForTimeout(760);
    await snap("theme-b");
    const departing = await play.elementHandle();
    await play.click();
    const flight = page.getByRole("dialog",{name:"Запуск игры"});
    await flight.waitFor();
    await page.waitForFunction(()=>document.querySelector(".flight-progress")?.getAttribute("aria-valuenow")==="64");
    assert.ok(await departing.evaluate(button => button.isConnected && button.disabled &&
      button.textContent.trim()==="Играть"),"Play changed into a second meter while folding away");
    assert.ok((await flight.locator(".flight-data").innerText()).includes("64 / 100"));
    await page.waitForTimeout(2480);
    assert.equal(await page.evaluate(el=>el===document.querySelector(".prism-sky"), canvas),true);
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[0].args.instanceId),"first");
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[0].args.prism),true);
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[0].args.prismTheme),"B");
    await snap("loading");
    for (const [width,height] of [[860,550],[1024,928],[1280,800]]) {
      await page.setViewportSize({width,height});
      assert.deepEqual(await flight.locator(".flight-data").evaluate(measureCaptions), [],
        "A progress label was clipped at " + width + "×" + height);
    }
    await page.evaluate(()=>Object.assign(window.launcherTest.progress,{stage:"JAVA",filesDone:83}));
    await page.waitForFunction(()=>document.querySelector(".flight-progress")?.getAttribute("aria-valuenow")==="83");
    assert.deepEqual(await flight.locator(".flight-stage strong").allTextContents(), ["83%","83%"],
      "The old caption kept a stale percentage");
    await flight.getByRole("button",{name:"Отменить запуск"}).click();
    await play.waitFor();
    assert.equal(await page.evaluate(()=>window.launcherTest.cancelCount),1);

    await page.evaluate(()=>Object.assign(window.launcherTest.progress,{stage:"RESOURCES",filesDone:64}));
    await click(".vault-trigger");
    await page.locator(".vault-layers .ore-chip").filter({hasText:"1.21.1"}).first().click();
    await choose("A");
    await play.click();
    await flight.waitFor();
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[1].command),"launch_version");
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[1].args.prismTheme),"A");
    // Sample the painted rail itself. A transform on the fading parent
    // used to move the line even though its layout coordinates were fixed.
    const railBounds = () => flight.locator(".flight-progress canvas").evaluate(canvas => {
      const {x,y,width,height} = canvas.getBoundingClientRect();
      return [x,y,width,height];
    });
    const rail = await railBounds();
    await page.evaluate(()=>Object.assign(window.launcherTest.progress,{stage:"STARTING",filesPlanned:0}));
    await page.waitForFunction(()=>!document.querySelector(".flight-progress")?.hasAttribute("aria-valuenow"));
    await page.waitForTimeout(1670);
    await snap("starting");
    assert.equal(await flight.getByRole("button",{name:"Отменить запуск"}).count(),0);
    await page.evaluate(()=>Object.assign(window.launcherTest.progress,{running:true,opening:true,boot:"java",scene:"panorama"}));
    await flight.getByText("Запуск Java").waitFor();
    assert.deepEqual(await railBounds(),rail,"Starting Java moved the progress rail");
    // Slow the heading at two different points while real progress polling
    // continues. A brief JVM phase must not reappear at full brightness.
    const stage = flight.locator(".flight-stage");
    const sampleHeading = fraction => stage.evaluate((row,t) => {
      for (const animation of row.getAnimations({subtree:true})) {
        animation.pause();
        animation.currentTime=t*animation.effect.getComputedTiming().duration;
      }
      const ink = el => Number(getComputedStyle(el).getPropertyValue("--flight-ink"));
      return { next:ink(row.firstElementChild), previous:ink(row.lastElementChild),
        departing:row.lastElementChild.textContent };
    }, fraction);
    const fading = await sampleHeading(.2);
    assert.ok(fading.next===0 && fading.previous>0 && fading.previous<1);
    await page.evaluate(()=>{window.launcherTest.progress.boot="loader"});
    await flight.getByText("Подготовка загрузчика").waitFor();
    assert.deepEqual(await sampleHeading(.2),fading,"An invisible intermediate label flashed");
    const entering = await sampleHeading(.65);
    assert.ok(entering.previous===0 && entering.next>0 && entering.next<1);
    await page.evaluate(()=>{window.launcherTest.progress.boot="mods"});
    await flight.getByText("Загрузка модов").waitFor();
    const leaving = await sampleHeading(0);
    assert.equal(leaving.departing,"Подготовка загрузчика");
    assert.ok(Math.abs(leaving.previous-entering.next)<.001,"A partially visible label jumped to full brightness");
    await stage.evaluate(row=>row.getAnimations({subtree:true}).forEach(animation=>animation.play()));
    await page.waitForTimeout(2620);
    assert.equal(await page.locator(".app-frame[data-passing]").count(),0);
    await snap("through-prism");
    assert.equal(await page.evaluate(()=>window.launcherTest.animationPending),true);
    await page.evaluate(()=>{window.launcherTest.progress.boot="client"});
    await flight.getByText("Запуск Minecraft").waitFor();
    await page.waitForTimeout(2410);
    await snap("stream");
    await page.evaluate(()=>{window.launcherTest.progress.boot="graphics"});
    await flight.getByText("Подготовка графики").waitFor();
    await page.locator(".app-frame[data-passing]").waitFor({state:"attached"});
    await page.waitForTimeout(850);
    assert.deepEqual(await railBounds(),rail,"Fading out moved the progress rail");
    await snap("arrival");
    // Graphics can be logged several seconds before a window really appears.
    // Keep the new sky, restore the status and release the animation hold.
    await page.locator(".app-frame[data-passing]").waitFor({state:"detached"});
    await page.waitForFunction(()=>window.launcherTest.animationPending===false);
    await page.waitForTimeout(620);
    assert.ok(await flight.isVisible());
    assert.equal(await flight.locator(".flight-information").evaluate(el=>getComputedStyle(el).opacity),"1");
    assert.deepEqual(await railBounds(),rail,"Restoring progress after a late game window moved the rail");
    assert.equal(await page.evaluate(el=>el===document.querySelector(".prism-sky"), canvas),true);
    await page.evaluate(()=>{window.launcherTest.progress.windowVisible=true});
    await flight.getByText("Открываем окно игры…").waitFor();
    await page.locator(".app-frame[data-passing]").waitFor({state:"attached"});
    await page.evaluate(()=>{window.launcherTest.progress.opening=false});
    await flight.waitFor({state:"detached"});
    await page.locator(".play-button:disabled").waitFor();
    await page.evaluate(()=>window.launcherTest.complete());
    await play.waitFor();
    await click(".prism-menu");
    await snap("navigation");
    await click(".transfer-toggle");
    await page.getByRole("dialog",{name:"Загрузки"}).waitFor();
    await page.keyboard.press("Escape");
    await page.keyboard.press("4");
    const setting = page.getByRole("switch",{name:"Призма в меню Minecraft"});
    const themes = page.locator(".settings-card .theme-options");
    assert.equal(await themes.locator("[aria-pressed=true]").getAttribute("data-theme"),"A");
    await themes.locator('[data-theme="C"]').click();
    await canvasTheme("C");
    await setting.click();
    assert.equal(await setting.getAttribute("aria-checked"),"false");
    await snap("settings");
    await page.keyboard.press("1");
    await play.waitFor();
    await page.emulateMedia({reducedMotion:"reduce"});
    await choose("B");
    await page.waitForTimeout(300);
    const still = async () => page.locator(".prism-sky").evaluate(canvas=>canvas.toDataURL());
    const frame = await still();
    await page.waitForTimeout(300);
    assert.ok(frame===await still(), "Reduced motion should freeze all moving layers");
    await page.evaluate(()=>Object.assign(window.launcherTest.progress,{stage:"JAVA",running:false,opening:false,boot:null,windowVisible:false}));
    await play.click();
    await flight.waitFor();
    await page.waitForFunction(()=>document.querySelector(".flight-caption")?.innerText.includes("Java"));
    assert.equal(await page.evaluate(()=>window.launcherTest.starts.at(-1).args.prism),false);
    assert.equal(await page.evaluate(()=>window.launcherTest.starts.at(-1).args.prismTheme),"B");
    assert.equal(await page.locator(".flight-caption").evaluate(el=>getComputedStyle(el).opacity),"1");
    await page.keyboard.press("Escape");
    await flight.waitFor({state:"detached"});
    await page.waitForFunction(()=>window.launcherTest.backgroundCount===1);
    await page.locator(".quick-controls .play-busy:enabled").waitFor();
    await page.evaluate(()=>window.launcherTest.fail());
    await page.getByRole("alertdialog", { name: "Игра вылетела" }).waitFor();
    await snap("failure");
    // A first visit has no saved player. It must still be possible to move
    // and close the window and to reach Play after entering a valid name.
    await page.close();
    page = await browser.newPage({ viewport: {width:860,height:600}, reducedMotion:"reduce" });
    page.setDefaultTimeout(7500);
    page.on("pageerror", e => errors.push(e.message));
    await page.addInitScript(mockLauncher, {noProfile: true, prism: true, generator: true});
    await page.goto(url);
    const signin = page.getByRole("dialog",{name:"Кто играет?"});
    await signin.waitFor();
    await signin.getByRole("button",{name:"Закрыть"}).waitFor();
    assert.equal(await page.locator(".app-frame").evaluate(el=>el.inert),true);
    const field = signin.getByRole("textbox",{name:"Никнейм"});
    await field.fill("Astra");
    await snap("signin");
    await field.press("Enter");
    await signin.waitFor({state:"detached"});
    await page.locator(".hud .play-button:enabled").waitFor();
    assert.match(await page.locator(".rail-profile").innerText(),/Astra/);
    await page.keyboard.press("4");
    const design = page.getByRole("radiogroup",{name:"Оформление лаунчера"});
    const legacy = design.getByRole("radio",{name:"Legacy"});
    const space = design.getByRole("radio",{name:"Призма"});
    await design.waitFor();
    assert.equal(await design.getByRole("radio").count(),2);
    assert.equal(await space.isChecked(),true);
    await snap("design-860");
    await legacy.click();
    await page.locator('html[data-appearance="legacy"]').waitFor({state:"attached"});
    assert.equal(await page.locator(".prism-sky").count(),0);
    assert.equal(await page.getByRole("switch",{name:"Призма в меню Minecraft"}).count(),0);
    assert.equal(await page.evaluate(()=>JSON.parse(localStorage.getItem("chelauncher.prism.v1")).prism),false);
    await page.locator(".rail .nav-list button").first().click();
    await page.locator(".hud .play-button:enabled").waitFor();
    assert.match(await page.locator(".app-frame").evaluate(el=>el.style.getPropertyValue("--world")), /vanilla-/);
    await snap("legacy-860");
    // Even if the saved game preference is on, Legacy keeps its own launch
    // progress and must not inject the Prism theme into the client.
    await page.evaluate(flightBackend);
    await page.locator(".hud .play-button:enabled").click();
    await page.waitForFunction(()=>window.launcherTest.starts.length===1);
    assert.equal(await page.evaluate(()=>window.launcherTest.starts[0].args.prism),false);
    assert.equal(await page.locator(".app-frame[data-flight],.prism-sky").count(),0);
    await page.locator('.hud .play-busy [role="progressbar"][aria-valuenow="64"]').waitFor();
    await page.locator(".hud .play-busy").click();
    await page.getByRole("button",{name:"Отменить запуск"}).click();
    await page.locator(".hud .play-button:enabled:not(.play-busy)").waitFor();
    assert.equal(await page.evaluate(()=>window.launcherTest.cancelCount),1);
    await page.keyboard.press("4");
    await legacy.focus();
    await page.keyboard.press("ArrowLeft");
    await page.locator('html[data-appearance="prism"]').waitFor({state:"attached"});
    assert.equal(await space.isChecked(),true);
    await page.locator(".prism-home").click();
    await page.locator(".hud .play-button:enabled").waitFor();
    assert.equal(await page.locator(".prism-sky").count(),1);
    // Windows display scaling must not move the controls or turn a 4K
    // window into an unbounded canvas. Check CSS and backing pixels separately.
    for (const [width,height,deviceScaleFactor] of [[860,600,1.5],[1120,700,1.25],[1920,1080,2]]) {
      await page.close();
      page = await browser.newPage({ viewport: {width,height}, deviceScaleFactor, reducedMotion:"reduce" });
      page.setDefaultTimeout(7500);
      page.on("pageerror", e => errors.push(e.message));
      await page.addInitScript({ content: '(' + mockLauncher.toString() + ')({ generator:true, prism:true });(' + flightBackend.toString() + ')();' });
      await page.goto(url);
      const start = page.locator(".hud .play-button:enabled");
      await start.waitFor();
      await viewport(width,height);
      const pixels = await page.locator(".prism-sky").evaluate(canvas=>[canvas.width,canvas.height]);
      const ratio = Math.min(deviceScaleFactor, Math.sqrt(4000000/(width*height)));
      assert.deepEqual(pixels, [Math.round(width*ratio), Math.round(height*ratio)]);
      await click(".hud .vault-trigger");
      const picker = page.locator(".vault");
      await picker.waitFor();
      assert.ok(await picker.evaluate(el=>el.scrollWidth <= el.clientWidth + 1));
      await page.keyboard.press("Escape");
      await start.click();
      const orbit = page.locator(".flight-progress");
      await orbit.waitFor();
      await page.waitForFunction(()=>window.launcherTest.animationPending===false);
      const box = await orbit.boundingBox();
      assert.ok(box && Math.abs(box.x + box.width/2 - width/2) < 2, "Progress is centered at " + deviceScaleFactor);
      assert.ok(box.y > height*.72, "Flight leaves the center clear at " + deviceScaleFactor);
      await page.getByRole("button",{name:"Отменить запуск"}).click();
      await start.waitFor();
    }
    assert.deepEqual(errors,[]);
    console.log("Prism passed 11 layouts, 3 display scales, A/B/C selection, persistence, version picker, animated covers, file counters, caption transitions, cancellation, JVM phases, delayed graphics, handoff, transfers, Legacy and Prism selection, reduced motion, background, crash and first sign-in.");
  } catch (e) {
    if (page) await page.screenshot({path:path.join(out,"check-failed.png")}).catch(()=>{});
    throw e;
  } finally { await browser.close(); server.close(); }
}

main().catch(e=>{ console.error(e); process.exitCode = 1; });
