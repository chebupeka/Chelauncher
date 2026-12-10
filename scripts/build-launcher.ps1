$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$projectRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
# Ask cargo, because .cargo/config.toml can move the target directory off the project.
$targetDir = (& cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $projectRoot 'Cargo.toml') | ConvertFrom-Json).target_directory
$builtExe = Join-Path $targetDir 'release\chelauncher-desktop.exe'
$publishedExe = Join-Path $projectRoot 'Chelauncher.exe'
$stagedExe = Join-Path $projectRoot 'Chelauncher.exe.new'
$backupExe = Join-Path $projectRoot 'Chelauncher.exe.bak'

Push-Location -LiteralPath $projectRoot
try {
    # Windows PowerShell drops a bare -- for native commands; quoted, --locked reaches cargo.
    & pnpm --dir apps/desktop exec tauri build --no-bundle --ci '--' --locked
    if ($LASTEXITCODE -ne 0) { throw 'Launcher build failed.' }

    Copy-Item -LiteralPath $builtExe -Destination $stagedExe -Force
    if (Test-Path -LiteralPath $publishedExe) {
        [System.IO.File]::Replace($stagedExe, $publishedExe, $backupExe)
    } else {
        [System.IO.File]::Move($stagedExe, $publishedExe)
    }
    # The replaced file keeps its path, so Explorer would keep showing the previous icon from its cache.
    $iconCache = Join-Path $env:WINDIR 'System32\ie4uinit.exe'
    if (Test-Path -LiteralPath $iconCache) { & $iconCache -show }

    foreach ($oldExe in @(
        (Join-Path $projectRoot 'Chelauncher-working.exe'),
        (Join-Path $projectRoot 'artifacts\Chelauncher.exe'),
        (Join-Path $projectRoot 'artifacts\Chelauncher-designed.exe')
    )) {
        if (Test-Path -LiteralPath $oldExe) {
            Remove-Item -LiteralPath $oldExe -Force
        }
    }

    $artifactsDir = Join-Path $projectRoot 'artifacts'
    if ((Test-Path -LiteralPath $artifactsDir) -and
        -not (Get-ChildItem -LiteralPath $artifactsDir -Force | Select-Object -First 1)) {
        Remove-Item -LiteralPath $artifactsDir
    }

    Write-Host "Current launcher: $publishedExe"
} finally {
    if (Test-Path -LiteralPath $stagedExe) {
        Remove-Item -LiteralPath $stagedExe -Force
    }
    if (Test-Path -LiteralPath $backupExe) {
        Remove-Item -LiteralPath $backupExe -Force
    }
    Pop-Location
}
