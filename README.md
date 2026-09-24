# Chelauncher

Chelauncher is a desktop Minecraft launcher and isolated instance manager. The project is being built as a native Rust core with a small Tauri UI. The UI only calls application services; Minecraft installation, dependency resolution, downloads, storage and launch planning live outside the frontend.

The current repository is the architecture foundation and the first vertical slice: offline identity, instance manifests, safe paths, official Minecraft version discovery, launch plans and persistent SQLite state.

## Development

Prerequisites:

- Rust stable (1.88 or newer)
- Node.js 22 or newer
- pnpm 10 or newer
- Windows WebView2 (preinstalled on Windows 11)

Commands:

```powershell
cargo test --workspace
pnpm install
pnpm dev
```

Architecture and milestone decisions are documented in [`docs/architecture.md`](docs/architecture.md).

## Credentials

CurseForge credentials are never committed. During development, set `CHELAUNCHER_CURSEFORGE_API_KEY` in the process environment. Production distribution must inject an approved key during packaging or use an owned credential broker; a desktop-embedded key is always extractable and is never treated as a secret.

