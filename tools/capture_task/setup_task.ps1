# One-time setup, run from an ADMIN PowerShell.
# Copies n1_capture.ps1 to an admin-only folder and registers the "N1Capture" task,
# which runs that script with highest privileges when started (never on a schedule).
# Undo: Unregister-ScheduledTask N1Capture -Confirm:$false; Remove-Item C:\ProgramData\N1Capture -Recurse
$ErrorActionPreference = 'Stop'
# End any capture still running so its file is released.
Get-Process USBPcapCMD -ErrorAction SilentlyContinue | Stop-Process -Force
$dir = 'C:\ProgramData\N1Capture'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'n1_capture.ps1') $dir -Force

# Only SYSTEM and Administrators may change the folder; users can only read it.
icacls $dir /inheritance:r /grant:r 'SYSTEM:(OI)(CI)F' 'Administrators:(OI)(CI)F' 'Users:(OI)(CI)RX' | Out-Null

$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$dir\n1_capture.ps1`""
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Hours 2) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'N1Capture' -Action $action -Principal $principal -Settings $settings -Force | Out-Null
'N1Capture task registered.'
