# Local Windows release: build, EV-sign, updater-sign, and assemble the
# release assets in one fresh folder. CI (main.yml) cannot sign with the EV
# certificate, so signed releases are made here.
#
# Order matters: Authenticode changes the setup exe's bytes, so the updater
# signature (.sig) is made after it (sign-msi.ps1 does both, in that order).
#
# Usage (from the repo root, in pwsh):
#   ./scripts/release-local.ps1             # full signed release
#   ./scripts/release-local.ps1 -SkipSign   # dry run: unsigned build only
#
# Afterwards, by hand: create the GitHub release v<version> with the files in
# dist/release-<version>/, then run the macos-attach workflow for the dmg.

param(
    [switch]$SkipSign
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path $PSScriptRoot -Parent
$Version = (Get-Content (Join-Path $RepoRoot "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json).version
$SetupName = "WumaTracker_${Version}_x64-setup.exe"
$SetupPath = Join-Path $RepoRoot "dist\$SetupName"

Push-Location $RepoRoot
try {
    if ($SkipSign) {
        & (Join-Path $RepoRoot "build-installer.ps1") -SkipSign
        if (-not (Test-Path $SetupPath)) { throw "Expected setup exe not found: $SetupPath" }
        Write-Host "Dry run done: $SetupName (unsigned). Nothing assembled." -ForegroundColor Yellow
        return
    }

    # 1. Updater signing key into this shell.
    . (Join-Path $RepoRoot "set-signing-env.ps1")
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY) { throw "TAURI_SIGNING_PRIVATE_KEY is not set." }

    # 2. Build (signs the app exe inside the installer).
    & (Join-Path $RepoRoot "build-installer.ps1")
    if (-not (Test-Path $SetupPath)) { throw "Expected setup exe not found: $SetupPath" }

    # 3. Authenticode-sign the setup exe, then make its .sig.
    & (Join-Path $RepoRoot "sign-msi.ps1") -MsiPath $SetupPath

    # 4. A fresh folder holding exactly this release's setup exe and .sig.
    #    build-latest-json.mjs takes the first .exe it finds (WUMA-83).
    $ReleaseDir = Join-Path $RepoRoot "dist\release-$Version"
    if (Test-Path $ReleaseDir) { Remove-Item $ReleaseDir -Recurse -Force }
    New-Item -ItemType Directory -Path $ReleaseDir | Out-Null
    Copy-Item $SetupPath, "$SetupPath.sig" $ReleaseDir

    # 5. Exactly one .exe, or latest.json could point at the wrong file.
    $exes = @(Get-ChildItem $ReleaseDir -Filter *.exe)
    if ($exes.Count -ne 1) { throw "Expected one .exe in $ReleaseDir, found $($exes.Count)" }

    # 6. latest.json for the updater; the generator writes it to the repo root.
    node scripts/build-latest-json.mjs $ReleaseDir
    if ($LASTEXITCODE -ne 0) { throw "build-latest-json.mjs failed with exit code $LASTEXITCODE" }
    Move-Item (Join-Path $RepoRoot "latest.json") (Join-Path $ReleaseDir "latest.json") -Force

    # 7. What is left.
    Write-Host "`nRelease assets in $ReleaseDir" -ForegroundColor Green
    Get-ChildItem $ReleaseDir | ForEach-Object { Write-Host "  $($_.Name)" }
    Write-Host "Next: gh release create v$Version (as draft) with these files, then run the macos-attach workflow." -ForegroundColor Cyan
} finally {
    Pop-Location
}
