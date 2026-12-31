[CmdletBinding()]
param(
    [switch]$OfficialSmoke,
    [switch]$WincHost,
    [string]$WincSource = '.work/winc-dev',
    [string]$Binary
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ($Binary) { $Binary = (Resolve-Path -LiteralPath $Binary).Path }
Push-Location $root
try {
    & cargo fmt --check
    if ($LASTEXITCODE -ne 0) { throw 'cargo fmt failed' }
    & cargo clippy --locked --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }
    & cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
    if (-not $Binary) {
        & cargo build --locked
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
        $Binary = Join-Path $root ('target/debug/copilot-suggestions' + $(if ($IsWindows) { '.exe' }))
    }
    $testArgs = @($Binary)
    if ($WincHost) {
        & rustfmt --edition 2024 --check tests/winc/host.rs
        if ($LASTEXITCODE -ne 0) { throw 'Winc fixture formatting failed' }
        $testArgs += (& ./scripts/build-test-host.ps1 -Source $WincSource)
    }
    & node tests/discovery.mjs $Binary
    if ($LASTEXITCODE -ne 0) { throw 'Discovery and installation recovery failed' }
    & node tests/integration.mjs @testArgs
    if ($LASTEXITCODE -ne 0) { throw 'Mock integration failed' }
    & node tests/preview.mjs @testArgs
    if ($LASTEXITCODE -ne 0) { throw 'Offline preview failed' }
    if ($OfficialSmoke) {
        & node tests/official-smoke.mjs $Binary
        if ($LASTEXITCODE -ne 0) { throw 'Official server initialization failed' }
    }
} finally {
    Pop-Location
}
