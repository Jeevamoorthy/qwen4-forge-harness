param(
    [int]$Port = 8080,
    [int]$CtxSize = 32768,
    [string]$KvType = "q4_0",
    [int]$ReasoningBudget = 512,
    [switch]$NoVision,
    [switch]$ReasoningOff
)

$ErrorActionPreference = "Stop"
$server = Join-Path $PSScriptRoot "bin\llama-b13097\llama-server.exe"
$model = Join-Path $PSScriptRoot "fara-9b-heretic-uncensored.Q5_K_M.gguf"
$mmproj = Join-Path $PSScriptRoot "fara-9b-heretic-uncensored.mmproj-Q8_0.gguf"

$serverArgs = @(
    "-m", $model,
    "--alias", "fara-9b",
    "--host", "127.0.0.1",
    "--port", "$Port",
    "-np", "1",
    "-ngl", "99",
    "-fa", "on",
    "--cache-type-k", $KvType,
    "--cache-type-v", $KvType,
    "-c", "$CtxSize",
    "-n", "4096",
    "--jinja"
)
if (-not $NoVision -and (Test-Path $mmproj)) {
    $serverArgs += @("--mmproj", $mmproj)
}
if ($ReasoningOff) {
    $serverArgs += @("--reasoning", "off")
} else {
    $serverArgs += @("--reasoning-budget", "$ReasoningBudget")
}

Write-Host "[FARA-9B] http://127.0.0.1:$Port/v1 | ctx=$CtxSize | kv=$KvType | vision=$(-not $NoVision)"
& $server @serverArgs
