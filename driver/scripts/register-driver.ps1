<#
.SYNOPSIS
    Registers and starts the WumaDisplayService kernel driver service.
    The installer (installer/WumaTracker.Setup/Installer.cs) runs this on
    every install and update, and it is the manual fix for a driver that
    will not load.

.DESCRIPTION
    Self-healing: if the service already exists it is stopped and deleted
    first, then created again, so a broken or stale registration is
    replaced. sc create is retried while the old service is still marked
    for deletion (1072).

    Exit codes: 0 = registered and started (or already running),
    2 = the .sys file is missing, anything else = the Win32 error of the sc.exe
    call that failed. The installer calls this non-fatally, so a non-zero code
    does not stop an install; it is there for manual runs.

    Keep this file ASCII and without a BOM: Windows PowerShell 5.1 reads a
    BOM-less file in the system code page (CP949 on Korean Windows).

.PARAMETER SysPath
    Path of the installed driver .sys file.
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$SysPath
)

$ErrorActionPreference = "Stop"
$ServiceName = "WumaDisplayService"

if (-not (Test-Path -LiteralPath $SysPath -PathType Leaf)) {
    Write-Host "Driver file not found: $SysPath"
    exit 2
}

$existing = sc.exe query $ServiceName 2>$null
if ($LASTEXITCODE -eq 0) {
    sc.exe stop $ServiceName | Out-Null

    for ($i = 0; $i -lt 20; $i++) {
        $state = (sc.exe query $ServiceName 2>$null) -join "`n"
        if ($state -match "STOPPED") { break }
        Start-Sleep -Milliseconds 500
    }

    sc.exe delete $ServiceName | Out-Null

    for ($i = 0; $i -lt 10; $i++) {
        sc.exe query $ServiceName 2>$null | Out-Null
        if ($LASTEXITCODE -ne 0) { break }
        Start-Sleep -Milliseconds 500
    }
}

$created = $false
for ($i = 0; $i -lt 10; $i++) {
    sc.exe create $ServiceName type= kernel start= demand error= normal binPath= "$SysPath" | Out-Null
    if ($LASTEXITCODE -eq 0) { $created = $true; break }
    if ($LASTEXITCODE -ne 1072) { exit $LASTEXITCODE }
    Start-Sleep -Milliseconds 500
}
if (-not $created) { exit $LASTEXITCODE }

sc.exe start $ServiceName | Out-Null
$startCode = $LASTEXITCODE
if ($startCode -eq 0 -or $startCode -eq 1056) { exit 0 }  # 1056 = already running
Write-Host "sc start failed (error $startCode)"
exit $startCode
