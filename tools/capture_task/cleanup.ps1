# Clean-up after the VSD Craft capture. Run from an ADMIN PowerShell.
# Removes VSD Craft, its firewall rules, its user data, and the N1Capture task.
# Wireshark and USBPcap are kept unless -RemoveWireshark is given.
param([switch]$RemoveWireshark)

Get-Process | Where-Object { $_.Path -like '*VSD Craft*' } | Stop-Process -Force
Get-Process USBPcapCMD -ErrorAction SilentlyContinue | Stop-Process -Force

# VSD Craft (ProductCode from its MSI)
$p = Start-Process msiexec.exe -ArgumentList '/x {AB8EC89A-3B6D-4FEB-998E-A1343E35B211} /qn /norestart' -Wait -PassThru
"VSD Craft uninstall exit code: $($p.ExitCode)"
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'VSD Craft' -ErrorAction SilentlyContinue
Remove-Item "$env:APPDATA\HotSpot" -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item 'C:\Program Files (x86)\VSD Craft' -Recurse -Force -ErrorAction SilentlyContinue

Get-NetFirewallRule -Group 'N1 capture - VSD Craft block' -ErrorAction SilentlyContinue | Remove-NetFirewallRule
"Firewall rules left: $(@(Get-NetFirewallRule -Group 'N1 capture - VSD Craft block' -ErrorAction SilentlyContinue).Count)"

Unregister-ScheduledTask N1Capture -Confirm:$false -ErrorAction SilentlyContinue
Remove-Item 'C:\ProgramData\N1Capture' -Recurse -Force -ErrorAction SilentlyContinue
"N1Capture task present: $([bool](Get-ScheduledTask N1Capture -ErrorAction SilentlyContinue))"

if ($RemoveWireshark) {
    winget uninstall --id WiresharkFoundation.Wireshark --exact --silent
    winget uninstall --id desowin.USBPcap --exact --silent
    'Wireshark and USBPcap removed; reboot to unload the USBPcap driver.'
}
