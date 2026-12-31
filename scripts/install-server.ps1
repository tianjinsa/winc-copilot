# Install exactly the JS server pinned in server/package-lock.json, locally.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$server = Join-Path $root 'server'
$entry = Join-Path $server 'node_modules/@github/copilot-language-server/dist/language-server.js'
$npm = (Get-Command npm.cmd -CommandType Application -TotalCount 1 -ErrorAction Stop).Source
$node = (Get-Command node.exe -CommandType Application -TotalCount 1 -ErrorAction Stop).Source
$version = & $node -p 'process.versions.node'
if ($LASTEXITCODE -ne 0 -or [version]$version -lt [version]'20.8.0') {
    throw 'GitHub Copilot Language Server requires Node.js 20.8 or later.'
}
Push-Location $server
try {
    & $npm ci --prefix $server --cache (Join-Path $server '.npm') --ignore-scripts --omit=optional --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) { throw 'npm ci failed. Check the registry and network.' }
    $expected = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).dependencies.'@github/copilot-language-server'
    $actual = & $node $entry --version
    if ($LASTEXITCODE -ne 0 -or "$actual" -notmatch [regex]::Escape($expected)) {
        throw "Could not verify Copilot Language Server $expected"
    }
    Write-Host "GitHub Copilot Language Server $expected (Node $version)"
    Write-Host $entry
} finally {
    Pop-Location
}
