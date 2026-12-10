# Authenticode-signs an installer (today the WPF setup exe from
# build-installer.ps1; the name is from the retired MSI path) with signtool,
# then regenerates its Tauri updater signature (<file>.sig) for the signed
# bytes. A .sig made before signing is invalid afterwards.
#
# 환경변수:
#   TAURI_SIGNING_PRIVATE_KEY          (필수) 업데이터 서명용 개인키
#   TAURI_SIGNING_PRIVATE_KEY_PASSWORD (선택) 개인키 비밀번호
#
# 사용법:
#   .\sign-msi.ps1 -MsiPath .\dist\WumaTracker_2.3.0_x64-setup.exe
#   (-Path works too)

param(
    [Parameter(Mandatory = $true)]
    [Alias('Path')]
    [string]$MsiPath,
    [string]$Thumbprint,
    [string]$DigestAlgorithm,
    [string]$TimestampUrl,
    [string]$SignToolPath
)

$ErrorActionPreference = "Stop"

$MsiPath = Resolve-Path $MsiPath
$RepoRoot = $PSScriptRoot

Write-Host "--- 1단계: signtool 서명 ---" -ForegroundColor Cyan
. "$RepoRoot\Sign-Authenticode.ps1"
Invoke-AuthenticodeSign -FilePath $MsiPath -Thumbprint $Thumbprint -DigestAlgorithm $DigestAlgorithm -TimestampUrl $TimestampUrl -SignToolPath $SignToolPath

Write-Host "--- 2단계: 업데이터 시그니처(.msi.sig) 재생성 ---" -ForegroundColor Cyan
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    throw "TAURI_SIGNING_PRIVATE_KEY가 설정되어 있지 않습니다."
}

$sigPath = "$MsiPath.sig"
if (Test-Path $sigPath) { Remove-Item $sigPath -Force }

Push-Location $RepoRoot
try {
    bun run tauri signer sign $MsiPath
    if ($LASTEXITCODE -ne 0) { throw "tauri signer sign failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Write-Host "`n--- 완료 ---" -ForegroundColor Green
Write-Host "서명된 MSI: $MsiPath"
Write-Host "시그니처: $sigPath"
