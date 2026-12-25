# Launch Qwen4 Forge as a standalone chromeless desktop app window.
$ErrorActionPreference = "SilentlyContinue"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

function Test-PortOpen([int]$Port) {
    try {
        $c = New-Object System.Net.Sockets.TcpClient
        $c.Connect("127.0.0.1", $Port)
        $c.Close()
        return $true
    } catch {
        return $false
    }
}

# Start qwen4 proxy silently if port 8080 is not listening yet.
if (-not (Test-PortOpen 8080)) {
    $exe = Join-Path $root "target\release\qwen4-workbench.exe"
    if (Test-Path $exe) {
        $env:QWEN4_ROOT = $root
        Start-Process -FilePath $exe -ArgumentList "proxy" -WorkingDirectory $root -WindowStyle Hidden | Out-Null
        for ($i = 0; $i -lt 40; $i++) {
            Start-Sleep -Milliseconds 150
            if (Test-PortOpen 8080) { break }
        }
    }
}

$url = "http://127.0.0.1:8080"
$browser = @(
    "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
    "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($browser) {
    Start-Process -FilePath $browser -ArgumentList "--app=$url", "--window-size=1440,900", "--new-window" | Out-Null
} else {
    Start-Process $url | Out-Null
}
