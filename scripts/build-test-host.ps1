# The decoder and key handler are private Winc APIs. Build a test-only module
# from an archive of the selected commit, leaving the source checkout intact.
[CmdletBinding()]
param([string]$Source = '.work/winc-dev')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$commit = & git -C $Source rev-parse --verify HEAD
if ($LASTEXITCODE -ne 0) { throw "Expected a Winc source checkout at $Source" }
$work = Join-Path $root "target/winc-host/$commit"
$src = Join-Path $work 'source'
$archive = Join-Path $work 'winc.tar'
$code = Join-Path $src 'crates/winc-app/src/app/plugins/code'
$fixture = Join-Path $code 'process/copilot_fixture.rs'
New-Item -ItemType Directory -Force -Path $src | Out-Null
if (!(Test-Path -LiteralPath $fixture)) {
    & git -C $Source archive -o $archive $commit
    if ($LASTEXITCODE -ne 0) { throw 'Could not export Winc source' }
    & tar -xf $archive -C $src
    if ($LASTEXITCODE -ne 0) { throw 'Could not unpack Winc source' }
    Add-Content -LiteralPath (Join-Path $code 'process.rs') -Value "`n#[cfg(test)]`nmod copilot_fixture;" -Encoding ascii
    Remove-Item -LiteralPath $archive
}
Copy-Item -LiteralPath (Join-Path $root 'tests/winc/host.rs') -Destination $fixture -Force
Push-Location $src
try {
    $build = & cargo test -p winc-app --locked --lib --no-run --config 'profile.test.debug=0' --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw 'Winc test host build failed' }
    $binary = $build | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.executable -and $_.target.name -eq 'winc_app' } |
        Select-Object -ExpandProperty executable -First 1
    if (!$binary) { throw 'Winc test binary not found' }
    & $binary 'plugins::code::edit_suggestion::tests' | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Winc edit suggestion tests failed' }
    return $binary
} finally {
    Pop-Location
}
