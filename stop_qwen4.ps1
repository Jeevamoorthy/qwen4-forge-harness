Get-Process -Name "llama-server","qwen4","qwen4-pane","qwen4-workbench" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name='powershell.exe' AND CommandLine LIKE '%run_qwen4_supervisor%'" -ErrorAction SilentlyContinue | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
Write-Host "Stopped Qwen4 model, proxy, and supervisor. RAM & VRAM released." -ForegroundColor Green
