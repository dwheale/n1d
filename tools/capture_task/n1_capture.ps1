# Runs elevated from the "N1Capture" scheduled task. Records only the N1 (plus devices
# that attach later, so the N1 is followed across watchdog resets) on USBPcap1.
# Output: F:\docs\Projects\n1-driver\captures\usb\current.pcap (renamed by the caller).
# To stop: create captures\usb\stop.flag (no admin needed); this script then ends the capture.
$cmd = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$dir = 'F:\docs\Projects\n1-driver\captures\usb'
$out = "$dir\current.pcap"
$log = "$dir\current.log"
$flag = "$dir\stop.flag"
$cfg = "$env:TEMP\n1_usbpcap_cfg.txt"
Remove-Item $flag -ErrorAction SilentlyContinue

# USBPcapCMD only prints the device list reliably when stdout goes to a file.
Start-Process $cmd -ArgumentList '--extcap-interface \\.\USBPcap1 --extcap-config' `
    -NoNewWindow -Wait -RedirectStandardOutput $cfg
$lines = Get-Content $cfg

# The N1: a composite device on the root hub (no parent) whose second child is the
# vendor-defined HID collection.
$addr = $null
foreach ($l in $lines) {
    if ($l -match '\{value=(\d+)\}\{display=\[\d+\] USB Composite Device\}\{enabled=true\}\s*$') {
        $n = $Matches[1]
        if ($lines -match "\{value=${n}_2\}\{display=HID-compliant vendor-defined device\}") { $addr = $n; break }
    }
}
"$(Get-Date -Format o) N1 address: $addr" | Add-Content $log
if (-not $addr) { exit 2 }

$p = Start-Process $cmd -PassThru -WindowStyle Hidden -ArgumentList `
    "-d \\.\USBPcap1 --devices $addr --capture-from-new-devices -s 65535 -b 1048576 -o `"$out`""
while (-not $p.HasExited) {
    if (Test-Path $flag) {
        Stop-Process -Id $p.Id -Force
        Remove-Item $flag -ErrorAction SilentlyContinue
        "$(Get-Date -Format o) stopped by flag" | Add-Content $log
        break
    }
    Start-Sleep -Milliseconds 500
}
