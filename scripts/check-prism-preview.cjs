// Regression check for the self-contained demo, including the actual CSS
// background after a hard reload and preservation of the in-game setting.
const path = require('node:path');
const fs = require('node:fs/promises');
const folder = process.argv[2] || path.resolve("artifacts/prism");
const preview = process.argv[3] || path.resolve("artifacts/prism/Preview.html");
const assert = require('node:assert/strict');
const {chromium} = require("playwright");
const { pathToFileURL } = require("node:url");
(async()=>{
  const browser = await chromium.launch({ channel: 'msedge' });
  const errors = [];
  const page = await browser.newPage({ viewport: {width:1280,height:800}, reducedMotion:'reduce' });
  page.on("pageerror",err=>errors.push(err.message));
  page.setDefaultTimeout(75000);
  const snap = async name=> {
    await page.waitForTimeout(500);
    await page.screenshot({path: path.join(folder,'design-'+name+'.png')});
    console.log("Captured",name);
  };
  const button = page.locator('.hud .play-button:enabled');
  const menu = page.locator('.prism-menu');
  const settings = page.locator('.rail button').filter({hasText:'Настройки'});
  const legacy = page.getByRole("radio",{name:"Legacy"});
  const space = page.getByRole("radio",{name:"Призма"});
  const game = page.getByRole("switch",{name:"Призма в меню Minecraft"});
  try {
    await fs.mkdir(folder,{recursive:true});
    await page.goto(pathToFileURL(preview).href);
    await button.waitFor();
    assert.equal(await page.locator('html').getAttribute('data-appearance'),'prism');
    assert.equal(await page.locator('html').getAttribute('data-prism-theme'),'C');
    await page.waitForTimeout(1300);
    await snap('prism');
    await menu.click();
    await settings.first().click();
    await legacy.waitFor();
    assert.ok(await space.isChecked());
    await snap('options');
    await page.locator('.design-picker').screenshot({path:path.join(folder,'designs.png')});
    await page.locator('.settings-card .theme-options [data-theme="B"]').click();
    assert.equal(await game.getAttribute('aria-checked'),'true');
    await game.click();
    await legacy.click();
    await page.locator('html[data-appearance="legacy"]').waitFor({state:'attached'});
    assert.equal(await game.count(),0);
    await page.reload();
    await button.waitFor();
    assert.equal(await menu.count(),0);
    assert.equal(await page.locator('html').getAttribute('data-appearance'),'legacy');
    assert.equal(await page.locator('.prism-sky').count(),0);
    const forest = await page.locator(".app-frame").evaluate(async el => {
      const css = getComputedStyle(el, "::before");
      const image = new Image();
      const url = /^url\("([^"]+)"\)/.exec(css.backgroundImage);
      if (!url || css.display === "none") return false;
      image.src = url[1];
      await image.decode();
      return image.naturalWidth > 0 && image.naturalHeight > 0;
    });
    assert.ok(forest, "The Legacy forest must render, including with large offline images");
    await snap('legacy');
    await settings.first().click();
    assert.ok(await legacy.isChecked());
    await space.click();
    await page.locator('html[data-appearance="prism"]').waitFor({state:'attached'});
    assert.equal(await game.getAttribute('aria-checked'),'false');
    assert.equal(await page.locator('html').getAttribute('data-prism-theme'),'B');
    await page.reload();
    await button.waitFor();
    assert.equal(await page.locator('html').getAttribute('data-appearance'),'prism');
    assert.equal(await page.locator('html').getAttribute('data-prism-theme'),'B');
    assert.deepEqual(errors,[]);
    console.log("Prism C -> B, game opt-out, reload Legacy, reload Prism B with game opt-out OK.");
  } catch(e) {await snap('design-failed');throw e}
  finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1;});
