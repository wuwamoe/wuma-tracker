<#
.SYNOPSIS
    Stops and deletes the WumaDisplayService kernel driver service. The
    installer (installer/WumaTracker.Setup/Installer.cs) runs this on
    uninstall; failures are ignored there, so this always exits 0.

    Keep this file ASCII and without a BOM (Windows PowerShell 5.1 reads it
    in the system code page).
#>
$ErrorActionPreference = "Continue"
$ServiceName = "WumaDisplayService"

sc.exe stop $ServiceName | Out-Null
Start-Sleep -Milliseconds 500
sc.exe delete $ServiceName | Out-Null
exit 0
