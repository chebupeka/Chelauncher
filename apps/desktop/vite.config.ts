import { readFileSync } from "node:fs";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Share the agent's exact release list without shipping a second copy of its class hashes.
const profiles = readFileSync(new URL("../../mods/vanilla-optimizer/profiles.txt", import.meta.url), "utf8");
const supportedVersions = [...profiles.matchAll(/^game (\S+) /gm)].map(match => match[1]);

export default defineConfig({
  plugins: [react()],
  define: { __VANILLA_AGENT_VERSIONS__: JSON.stringify(supportedVersions) },
  clearScreen: false,
  server: {
    // Tauri waits on IPv4; on Windows "localhost" alone may bind only to ::1.
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});

