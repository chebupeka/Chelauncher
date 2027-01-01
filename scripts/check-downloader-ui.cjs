// Run with Playwright and Microsoft Edge, just like check-prism-ui.cjs.
const fs = require("node:fs/promises");
const path = require("node:path");
const assert = require("node:assert/strict");
const { chromium } = require("playwright");

(async () => {
  const root = path.join(__dirname, "..");
  const out = process.argv[2] || path.join(root, "artifacts/downloader");
  await fs.mkdir(out, { recursive: true });
  const html = (await fs.readFile(path.join(root, "apps/bootstrapper/src/window.html"), "utf8"))
    .replace("__ORBIT__", await fs.readFile(path.join(root, "apps/desktop/src/assets/prism/orbit.png"), "base64"));
  assert.ok(Buffer.byteLength(html) < 2 * 1024 * 1024);
  const browser = await chromium.launch({ channel: "msedge" });
  try {
    for (const scale of [1, 1.25, 2]) {
      const page = await browser.newPage({ viewport: { width: 520, height: 360 }, deviceScaleFactor: scale,
        reducedMotion: scale === 2 ? "reduce" : "no-preference" });
      const errors = [];
      page.on("pageerror", e => errors.push(e.message));
      page.on("request", r => { if (!r.url().startsWith("data:")) errors.push("external request") });
      await page.evaluate(() => {
        window.sent = [];
        window.ipc = { postMessage: message => window.sent.push(message) };
      });
      await page.setContent(html);
      const render = data => page.evaluate(update => window.render(update), data);
      const progress = page.getByRole("progressbar");
      const snap = async name => {
        const problem = await page.evaluate(() => {
          const elements = [...document.querySelectorAll("body,main,header,section,footer,button,#status,#error")];
          return elements.filter(el => el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1 ||
            el.getBoundingClientRect().bottom > innerHeight + 1).map(el => el.id || el.nodeName);
        });
        assert.deepEqual(problem, []);
        if (scale === 1 || scale === 2) await page.screenshot({path: path.join(out, name + "-" + scale + ".png")});
      };
      assert.deepEqual(await page.evaluate(() => window.sent), ["ready"]);
      assert.equal(await progress.getAttribute("aria-valuenow"), null);
      await snap("checking");
      const transfer = {step:"download", version:"v0.4.0", total: 72 * 1048576};
      await render({...transfer, done: 0});
      assert.equal(await progress.getAttribute("aria-valuenow"), "0");
      await render({...transfer, done: 54 * 1048576});
      await page.evaluate(() => window.selfCheck());
      assert.equal(await page.locator("#bytes").textContent(), "54,0 / 72,0 МБ");
      await page.waitForTimeout(180);
      await snap("downloader");
      await render({...transfer, done: transfer.total});
      assert.equal(await progress.getAttribute("aria-valuenow"), "100");
      await render({step:"verifying"});
      await snap("verifying");
      await render({step:"installing"});
      await snap("installing");
      await render({step:"error", message:"Не удалось сохранить или открыть файл. Проверьте место на диске и права доступа."});
      await snap("error");
      assert.equal(await progress.count(), 0);
      assert.equal(await page.evaluate(() => document.activeElement.id), "retry");
      await page.keyboard.press("Enter");
      await page.getByRole("button", {name: "Открыть GitHub"}).click();
      await render({step:"checking"});
      assert.equal(await page.locator("#releases").isVisible(), false);
      assert.equal(await progress.getAttribute("aria-valuenow"), null);
      assert.equal(await page.locator("#bytes").textContent(), "");
      await page.locator("#minimize").click();
      await page.locator("#close").click();
      await page.keyboard.press("Escape");
      assert.deepEqual(await page.evaluate(() => window.sent), ["ready", "checked", "retry", "releases", "minimize", "close", "close"]);
      assert.deepEqual(errors, []);
      await page.close();
      console.log("Downloader passed at " + scale * 100 + "%");
    }
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
