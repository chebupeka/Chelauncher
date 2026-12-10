# Releasing Chelauncher

1. Update the version in the workspace `Cargo.toml`, `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json` in the same commit. Refresh `Cargo.lock` if needed.
2. Push the checked commit to `main`. Create and push a matching annotated tag such as `v0.1.0`.
3. The Windows release workflow verifies and builds that tag, then publishes `Chelauncher-Setup.exe` and `Chelauncher-Downloader.exe` to GitHub Releases. Keep both names stable for download links.

`Chelauncher-Setup.exe` is a Windows x64 NSIS installer. It installs for the current user and can download WebView2 when Windows lacks it. `Chelauncher-Downloader.exe` requires a publicly reachable GitHub release. It verifies the size and SHA-256 from the GitHub Releases API before launching the installer. People with access to a private release can download the setup directly from their signed-in browser.

The workflow publishes to the source repository by default. To distribute downloads from a separate repository, set the source repository variable `CHELAUNCHER_RELEASE_REPOSITORY` to the destination in `owner/repo` format. Set the `CHELAUNCHER_RELEASE_TOKEN` secret to a credential with Contents write access to that destination. Update the README download links to point to the destination release.

Use the same commands as CI to build locally on Windows. The installer lands in Cargo's target directory under `release/bundle/nsis`.

```powershell
$env:CHELAUNCHER_PUBLIC_BUILD = '1'
pnpm --dir apps/desktop exec tauri build --bundles nsis --ci -- --locked
cargo build -p chelauncher-bootstrapper --release --locked
```

Distribution builds omit the local CurseForge and OpenRouter credentials. Modrinth works in these builds. Windows executable signing and in-app automatic updates are outside this release flow.

If the hosted bundler is unavailable, the standalone NSIS 3.11 compiler can package the credential-free executable built via `pnpm launcher:build` with `CHELAUNCHER_PUBLIC_BUILD=1`. From the repository root, provide absolute paths for both executables and use the exact Chelauncher version.

```powershell
makensis /INPUTCHARSET UTF8 /DPRODUCT_VERSION=0.1.0 "/DLAUNCHER_FILE=$PWD\Chelauncher.exe" "/DSETUP_FILE=$PWD\artifacts\release\Chelauncher-Setup.exe" scripts/package-windows.nsi
```
