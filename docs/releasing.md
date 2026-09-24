# Release process

1. Update the workspace and `tauri.conf.json` versions in the same change.
2. Merge only after the Windows CI job passes formatting, tests, strict Clippy and the production UI build.
3. Create and push an annotated SemVer tag such as `v0.1.0`.
4. The release workflow rebuilds from the tag, packages the bootstrapper and application separately, calculates SHA-256 and publishes `manifest.json` plus `runtime-components.json` to GitHub Releases.

The repository contains no production CurseForge key, Microsoft credential or signing private key. Windows code signing and bootstrapper manifest signing will use GitHub environment secrets once certificates and the update public-key policy are provisioned. The MVP updater must not be enabled for users until signature verification and rollback tests are complete.

