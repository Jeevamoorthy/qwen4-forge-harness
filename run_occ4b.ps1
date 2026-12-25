param(
    [int]$Port = 8080,
    [int]$CtxSize = 131072,
    [string]$KvType = "q4_0",
    [int]$ReasoningBudget = 2048,
    [switch]$NoVision,
    [switch]$ReasoningOff
)

$ErrorActionPreference = "Stop"
$server = Join-Path $PSScriptRoot "bin\llama-b13097\llama-server.exe"
$model = Join-Path $PSScriptRoot "OCC-4B-Q4_K_M.gguf"
$mmproj = Join-Path $PSScriptRoot "mmproj-OCC-4B-F16.gguf"

$serverArgs = @(
    "-m", $model,
    "--alias", "occ-4b",
    "--host", "127.0.0.1",
    "--port", "$Port",
    "-np", "1",
    "-ngl", "99",
    "-fa", "on",
    "--cache-type-k", $KvType,
    "--cache-type-v", $KvType,
    "-c", "$CtxSize",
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

Write-Host "[OCC-4B] http://127.0.0.1:$Port/v1 | ctx=$CtxSize | kv=$KvType | vision=$(-not $NoVision)"
& $server @serverArgs
