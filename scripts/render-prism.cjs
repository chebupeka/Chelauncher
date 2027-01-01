// Regenerate the original game menu backgrounds from the launch animation.
// Use the same Node 24 + Playwright setup as check-launcher-ui.cjs.
const fs = require("node:fs/promises");
const path = require("node:path");
const { chromium } = require("playwright");

const desktop = path.join(__dirname, "../apps/desktop");

async function withRenderer(run, { webgl = false } = {}) {
  const vite = require(require.resolve("vite", { paths: [desktop] }));
  const result = await vite.build({
    root: desktop, configFile: false, logLevel: "error",
    build: {
      write: false,
      lib: { entry: path.join(__dirname, "prism-renderer.mjs"), name: "prism", formats: ["iife"] },
    },
  });
  const source = (Array.isArray(result) ? result[0] : result).output.find(file => file.type === "chunk").code;
  const browser = await chromium.launch({
    channel: process.env.CHELAUNCHER_TEST_BROWSER || "msedge",
    args: webgl ? [] : ["--disable-gpu"],
  });
  try {
    const page = await browser.newPage();
    await page.addScriptTag({ content: source });
    await page.evaluate(async () => {
      await prism.loadArt();
      if (!prism.allArt.every(prism.hasArt)) throw Error("Incomplete set of illustrations");
    });
    return await run(page);
  } finally {
    await browser.close();
  }
}

async function main() {
  const out = path.join(desktop, "src-tauri/assets/prism");
  await fs.mkdir(out, { recursive: true });
  await withRenderer(async page => {
    const frames = [
      ["menu", 1920, 1080], ["vanilla", 1920, 1080], ["sky", 512, 512], ["legacy", 1024, 1024],
      ["shore", 768, 512], ["crown", 1672, 941], ["moon", 416, 260],
      ["button", 200, 20], ["button_disabled", 200, 20], ["button_highlighted", 200, 20],
      ...["A", "B"].flatMap(theme => [
        ["vanilla", 1920, 1080, theme], ["legacy", 1024, 1024, theme], ["crown", 1672, 941, theme], ["shore", 768, 512, theme],
        ["moon", 416, 260, theme], ["menu", 1920, 1080, theme],
      ]),
    ];
    for (const [file, width, height, theme = "C"] of frames) {
      const png = await page.evaluate(({ file, width, height, theme }) => {
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const { spectrum, black, starField, menuSky, menuLayer, destination } = prism;
        const layer = ["shore", "crown", "moon"].includes(file);
        const pen = canvas.getContext("2d", { alpha: layer });
        if (file.startsWith("button")) {
          const hot = file === "button_highlighted";
          pen.fillStyle = hot ? "#282828" : file === "button" ? "#191919" : "#101010";
          pen.fillRect(0, 0, width, height);
          if (hot) spectrum.forEach((color, i) => {
            pen.fillStyle = color;
            pen.fillRect(i * 25, height - 1, 25, 1);
          });
        } else if (layer) {
          pen.translate(width/2, height/2);
          menuLayer(pen, file, theme);
        } else if (file === "menu") {
          menuSky(pen, width, height, theme);
        } else if (file === "sky") {
          pen.fillStyle = black;
          pen.fillRect(0, 0, width, height);
          pen.translate(width/2, height/2);
          starField(pen, width, height, .78, 4);
        } else {
          destination(pen, width, height, 4, "panorama", theme);
        }
        return canvas.toDataURL("image/png").split(",")[1];
      }, { file, width, height, theme });
      const asset = Buffer.from(png, "base64");
      const name = theme === "C" ? file : file + "_" + theme.toLowerCase();
      await fs.writeFile(path.join(out, name + ".png"), asset);
      console.log(name, width, height, asset.length);
    }
  });
}

module.exports = { withRenderer };
if (require.main === module) main().catch((e) => { console.error(e); process.exitCode = 1; });
