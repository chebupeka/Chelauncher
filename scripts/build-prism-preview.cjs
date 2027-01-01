// Produce an offline review of the production UI. Only the simulator is included
// here. The launcher never imports this file or the fixture data.
const fs = require("node:fs/promises");
const path = require("node:path");
const { mockLauncher } = require("./check-launcher-ui.cjs");

const desktop = path.join(__dirname, "../apps/desktop");
const output = path.join(__dirname, "../artifacts/prism/Preview.html");
const vite = require(require.resolve("vite", { paths: [desktop] }));

// The offline page remembers its own appearance only, never launcher data.
function simulate(mock) {
  // The long preview adds exactly one orbit before the client's graphics
  // signal. Only the simulator owns a timetable. The launcher waits for Java.
  const extra = location.hash === "#long" ? 24000 : 0;
  const values = new Map([["chelauncher.minecraftVersion", "fabric:1.20.1"]]);
  const appearance = "chelauncher.prism.v1";
  const storageKey = "chelauncher.demo.appearance";
  let storage;
  try {
    storage = window.localStorage;
    const saved = storage.getItem(storageKey);
    if (saved) values.set(appearance, saved);
    else values.set(appearance, JSON.stringify({theme:storage.getItem("chelauncher.demo.theme")}));
  } catch { /* local file storage is optional */ }
  Object.defineProperty(window, "localStorage", {
    value: {
      getItem: key => values.get(key) ?? null,
      setItem: (key, value) => {
        values.set(key, String(value));
        if (key === appearance) {
          try { storage?.setItem(storageKey, String(value)); } catch { /* session only */ }
        }
      },
      removeItem: key => values.delete(key),
      clear: () => values.clear(),
    },
  });
  mock({ prism: true });
  const { instances } = window.launcherTest;
  const names = ["Затмение", "Орбита", "Ванильный мир"];
  instances.forEach((instance, index) => { instance.displayName = names[index] ?? instance.displayName; });

  let active;
  const invoke = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (command, args = {}) => {
    if (command === "launch_version" || command === "launch_instance") {
      const instance = instances.find(item => item.id === args.instanceId);
      const loader = args.loaderType ?? instance?.loader.loaderType;
      const version = args.minecraftVersion ?? instance?.minecraftVersion;
      const mod = args.prism && version === "1.20.1" && loader !== "VANILLA";
      let scene = args.prism ? "panorama" : "menu";
      if (mod) scene = ["FABRIC", "QUILT"].includes(loader) ? "intro" : "menu";
      return new Promise(resolve => {
        const finish = () => {
          active = null;
          resolve({ success: true, code: 0 });
        };
        active = { start: performance.now(), scene, mod, finish, timeout: setTimeout(finish, 15600 + extra) };
      });
    }
    if (command === "cancel_launch") {
      if (active) {
        clearTimeout(active.timeout);
        active.finish();
      }
      return;
    }
    if (command === "launch_progress") {
      const ms = active ? performance.now() - active.start : 0;
      // Honour the same bounded wait as the launcher. The demo has no
      // process in the background. Settle its promise before Play fades
      // back in, so it never briefly tells the viewer they are in a game.
      const ready = ms >= 13970 + extra && (!args.animationPending || ms >= 15550 + extra);
      if (ready && active) {
        clearTimeout(active.timeout);
        active.timeout = setTimeout(active.finish, 32);
      }
      const ratio = Math.max(0, Math.min(1, (ms - 930) / 4830));
      const count = Math.floor(5000 * ratio * (1.55 - 0.55 * ratio));
      return {
        scene: active?.scene, filesDone: count, filesPlanned: 5000, bytesReceived: count * 83000,
        stage: ms < 990 ? "MINECRAFT" : ms < 6090 ? "RESOURCES" : "STARTING",
        running: ms >= 7260, opening: ms >= 7260 && !ready, windowVisible: ms >= 13550 + extra,
        boot: ms < 8110 ? "java" : ms < 9130 && active?.mod ? "loader"
          : ms < 11050 + extra && active?.mod ? "mods" : ms < 11740 + extra ? "client" : "graphics",
      };
    }
    if (command === "list_profiles") return [{ profileId: "profile", nickname: "Astra", skinModel: "CLASSIC" }];
    if (command === "transfer_center") return { paused: false, perSecond: 0, count: 0, rows: [], completed: [] };
    if (command === "keep_launcher_visible" || command === "open_folder" || command.startsWith("plugin:")) return;
    return invoke(command, args);
  };
}

// Legacy passes the scene through a CSS custom property. Multi-megabyte
// data URLs can exceed the browser's substitution limit and leave it blank.
// Only the one-file demo needs a short, document-local URL for these PNGs.
const inlineWorlds = {
  name: "offline-worlds",
  enforce: "pre",
  async load(id) {
    if (!/\/src\/assets\/scenes\/(vanilla|hero|nether|winter)\.png$/.test(id.replaceAll("\\", "/"))) return;
    const data = await fs.readFile(id, "base64");
    return `const data = "${data}";
      const bytes = Uint8Array.fromBase64 ? Uint8Array.fromBase64(data) :
        Uint8Array.from(atob(data), c => c.charCodeAt(0));
      export default URL.createObjectURL(new Blob([bytes], {type:"image/png"}));`;
  },
};

async function buildPreview(destination = output) {
  const { output: files } = await vite.build({
    root: desktop,
    configFile: path.join(desktop, "vite.config.ts"),
    base: "./",
    logLevel: "error",
    plugins: [inlineWorlds],
    build: {
      write: false, cssCodeSplit: false, assetsInlineLimit: 10_000_000, modulePreload: false,
      rolldownOptions: { output: { codeSplitting: false } },
    },
  });
  const chunks = files.filter(file => file.type === "chunk");
  if (chunks.length !== 1) throw new Error("Offline preview requires a single JS chunk");
  const styles = files.filter(file => file.fileName.endsWith(".css"));
  const css = styles.map(style => {
    let text = style.source.toString();
    for (const font of files.filter(file => file.fileName.endsWith(".woff2"))) {
      // Vite resolves a CSS URL relative to the emitted stylesheet.
      const location = path.posix.relative(path.posix.dirname(style.fileName), font.fileName);
      const data = "data:font/woff2;base64," + Buffer.from(font.source).toString("base64");
      text = text.replaceAll("./" + location, data).replaceAll(location, data);
    }
    return text;
  }).join("\n");
  if (!css || /url\(\s*["']?(?!data:|["']|#)/i.test(css)) throw new Error("Missing inline CSS asset");
  const script = source => source.replace(/<\/script/gi, "<\\/script");
  const init = "(" + simulate.toString() + ")(" + mockLauncher.toString() + ");";
  const csp = "default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:; script-src 'unsafe-inline'; connect-src 'none'";
  const page = [
    '<!doctype html><html lang="ru"><head><meta charset="utf-8">',
    "<title>Chelauncher · Демонстрация «Призмы»</title>",
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
    '<meta http-equiv="Content-Security-Policy" content="' + csp + '">',
    "<style>" + css.replace(/<\/style/gi, "<\\/style") + "</style></head>",
    '<body><div id="root"></div><script>' + script(init) + "</script>",
    '<script type="module">' + script(chunks[0].code) + "</script></body></html>",
  ].join("\n");
  await fs.mkdir(path.dirname(destination), { recursive: true });
  await fs.writeFile(destination, page);
  console.log("Created", destination);
}

module.exports = { buildPreview };
if (require.main === module) buildPreview().catch(error => { console.error(error); process.exitCode = 1; });
