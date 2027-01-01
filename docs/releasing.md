# Releasing Chelauncher

1. Update the version in the workspace `Cargo.toml`, `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json` in the same commit. Refresh `Cargo.lock` if needed.
2. Push the checked commit to `main`. Create and push a matching annotated tag such as `v0.4.0`.
3. The Windows release workflow verifies and builds that tag, then publishes `Chelauncher-Setup.exe` and `Chelauncher-Downloader.exe` to GitHub Releases. Keep both names stable for download links.

`Chelauncher-Setup.exe` is a Windows x64 NSIS installer. It installs for the current user and can download WebView2 when Windows lacks it. `Chelauncher-Downloader.exe` requires a publicly reachable GitHub release. It verifies the size and SHA-256 from the GitHub Releases API before launching the installer. People with access to a private release can download the setup directly from their signed-in browser.

Run `Chelauncher-Downloader.exe --self-check` to test the embedded page and its native messaging channel without downloading anything. Run `Chelauncher-Downloader.exe --download-only <new-path>` to verify the latest public setup without opening it. This mode refuses to overwrite an existing file. In PowerShell use `Start-Process -Wait -PassThru` to inspect the exit code of this GUI program. Run `node scripts/check-downloader-ui.cjs` with Playwright and Edge for visual checks at three display scales. On machines without WebView2, the default launch offers a native download confirmation.

The workflow publishes to the source repository by default. To distribute downloads from a separate repository, set the source repository variable `CHELAUNCHER_RELEASE_REPOSITORY` to the destination in `owner/repo` format. Set the `CHELAUNCHER_RELEASE_TOKEN` secret to a credential with Contents write access to that destination. Update the README download links to point to the destination release.

After publication, run the downloader's opt-in network test. It checks the public release tag, verifies the transfer and saves a temporary data file. It never runs the downloaded installer.

```powershell
$env:CHELAUNCHER_EXPECTED_RELEASE = 'v' + (Get-Content 'apps/desktop/src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
cargo test -p chelauncher-bootstrapper --locked --release verify_public_download_without_installing -- --ignored --nocapture
```

Use the same commands as CI to build locally on Windows. The installer lands in Cargo's target directory under `release/bundle/nsis`.

```powershell
$env:CHELAUNCHER_PUBLIC_BUILD = '1'
pnpm --dir apps/desktop exec tauri build --bundles nsis --ci -- --locked
cargo build -p chelauncher-bootstrapper --release --locked
```

Distribution builds omit the local CurseForge and OpenRouter credentials. Modrinth works in these builds. The optional update manifest uses its own Ed25519 signature. Windows Authenticode signing is separate.

If the hosted bundler is unavailable, the standalone NSIS 3.11 compiler can package the public executable. Run these commands from the repository root.

```powershell
$env:CHELAUNCHER_PUBLIC_BUILD = '1'
pnpm --dir apps/desktop exec tauri build --no-bundle --ci -- --locked
if ($LASTEXITCODE) { throw 'Public build failed' }
New-Item -ItemType Directory -Force artifacts/release | Out-Null
$target = (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
$version = (Get-Content -LiteralPath 'apps/desktop/src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
makensis /INPUTCHARSET UTF8 "/DPRODUCT_VERSION=$version" "/DLAUNCHER_FILE=$target\release\chelauncher-desktop.exe" "/DSETUP_FILE=$PWD\artifacts\release\Chelauncher-Setup.exe" scripts/package-windows.nsi
```

## Signed in-app updates

Use the current repository and version for both the build and the signing step. The three release names are case-sensitive. The tag is `v<version>`, with `Chelauncher-Update.json` and `Chelauncher-Windows-x64.exe` attached to that release. The updater discovers the manifest through the [GitHub latest-release asset URL](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases) and downloads the executable from the exact version tag.

Only the public key in `apps/desktop/src-tauri/release-public.hex` belongs in the repository. Keep the matching signing material outside the checkout. The local signer accepts an absolute path in `CHELAUNCHER_SIGNING_FILE` to a blob protected using [Windows DPAPI, CurrentUser](https://learn.microsoft.com/en-us/dotnet/api/system.security.cryptography.protecteddata.protect). This blob is tied to the Windows profile. A new signing identity requires a separate trust migration for existing installations. The `init` command is for first setup only and refuses to replace an existing key.

The optional CI step uses a protected `CHELAUNCHER_SIGNING_KEY` secret containing the matching base64-encoded PKCS#8 DER private key. Never put it in a repository file, argument, log, release archive or untrusted build. Without the secret the workflow publishes the two installer assets only. Protect release tags and the signing environment. The local signer checks the embedded public-build marker and version, signs the canonical metadata and verifies its own output using [Node.js crypto](https://nodejs.org/api/crypto.html).

With the matching local signing environment already configured, build the public target as above and run the following in a fresh output directory.

```powershell
$target = (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
$version = (Get-Content -LiteralPath 'apps/desktop/src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
$env:CHELAUNCHER_SIGNED_FIXTURE = Join-Path $PWD 'artifacts/signed'
node scripts/sign-update.cjs release (Join-Path $target 'release/chelauncher-desktop.exe') $version $env:CHELAUNCHER_SIGNED_FIXTURE
if ($LASTEXITCODE) { throw 'Signing failed' }
cargo test --workspace --locked --release signed_package_self_check_and_rollback -- --ignored --test-threads=1
```

The desktop verifies the repository, target, stable version, file size, SHA-256 and [strict Ed25519 signature](https://docs.rs/ed25519-dalek/latest/ed25519_dalek/struct.VerifyingKey.html#method.verify_strict). The current or an older version cannot be offered as a new release. For offline installation, put the two assets together and select the JSON under **Обновления → Из файла**.

A maintenance process in a fixed directory beside the launcher runs a hidden startup test with an isolated data directory before and after the replacement. It preserves one local previous copy with a hash receipt. An unsuccessful post-replacement check restores the former executable. User rollback consumes the previous copy and skips that version in the automatic channel. The test above uses a real signed release for both startup probes and inert bytes in the original slot. It never replaces the running developer launcher.

The Windows release workflow runs the signed update and rollback test before publishing whenever it has prepared signed assets. An existing tag must include both update files when the workflow has a signed package. An incomplete release fails this check, leaving the published files untouched.

## Together smoke tests

The default test run uses local peers. These three optional tests open ephemeral clients through the configured relays. They share only synthetic data between processes or endpoints under test. They do not start a Minecraft game or use the player's account.

```powershell
cargo test --workspace --locked --test friends_online -- --ignored --test-threads=1
cargo test --workspace --locked public_relay_and_automatic_path -- --ignored --test-threads=1
cargo test --workspace --locked internet_session_from_desktop -- --ignored --test-threads=1
```

The contacts test covers mutual cards, presence, a request to join, the return invitation, inspection of a mod list before joining and reuse prevention. The second test exercises relayed and automatically selected paths with a synthetic game stream. The desktop test checks the room's state after changing the admission policy.
