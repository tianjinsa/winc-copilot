[CmdletBinding()]
param(
    [ValidateSet('x64','arm64')][string]$Arch = 'x64',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
Push-Location $root
try {
    $manifest = Get-Content 'plugins/copilot-suggestions/plugin.json' -Encoding utf8 -Raw | ConvertFrom-Json
    $version = $manifest.version
    if (!$SkipBuild) {
        & cargo build --release --locked --target $target
        if ($LASTEXITCODE -ne 0) { throw "Cargo build failed for $target" }
    }
    $exe = Join-Path $root "target/$target/release/copilot-suggestions.exe"
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Missing $exe" }
    $stage = Join-Path $root ('.work/package-'+[Guid]::NewGuid().ToString('N'))
    $payload = Join-Path $stage 'payload'
    $server = Join-Path $payload 'server'
    New-Item -ItemType Directory -Force -Path $server | Out-Null
    Copy-Item -LiteralPath $exe -Destination $payload
    Copy-Item -LiteralPath 'server/package.json','server/package-lock.json' -Destination $server
    & npm.cmd ci --prefix $server --ignore-scripts --omit=optional --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) { throw 'Pinned language server dependency installation failed' }
    $entry = Join-Path $server 'node_modules/@github/copilot-language-server/dist/language-server.js'
    if (!(Test-Path -LiteralPath $entry -PathType Leaf)) { throw 'Missing bundled Copilot Language Server' }
    # No npm launchers or machine-specific cache / paths are part of the distribution.
    foreach ($name in @('.bin','.package-lock.json')) {
        $p = Join-Path $server "node_modules/$name"
        if (Test-Path -LiteralPath $p) {
            $full = (Resolve-Path -LiteralPath $p).Path
            if (!$full.StartsWith($server + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)) {
                throw 'Unexpected npm artifact path'
            }
            Remove-Item -LiteralPath $p -Recurse -Force
        }
    }
    if (Get-ChildItem -LiteralPath $payload -Recurse -Force | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }) {
        throw 'Archive contains a reparse point'
    }
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $archive = Join-Path $dist "copilot-suggestions-$version-windows-$Arch.zip"
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $tmpZip=Join-Path $stage 'binary.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($payload,$tmpZip,[IO.Compression.CompressionLevel]::Optimal,$false)
    $z = [IO.Compression.ZipFile]::OpenRead($tmpZip)
    try {
        $names = @($z.Entries | ForEach-Object { $_.FullName.Replace('\','/') })
        if ('copilot-suggestions.exe' -notin $names -or 'server/node_modules/@github/copilot-language-server/dist/language-server.js' -notin $names) {
            throw 'Invalid binary archive layout'
        }
        if ($names | Where-Object { $_ -match '(^/|^[A-Za-z]:|(^|/)\.\.(/|$))' }) { throw 'Unsafe archive path' }
    } finally { $z.Dispose() }
    Move-Item -LiteralPath $tmpZip -Destination $archive -Force
    $hash=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $size=(Get-Item -LiteralPath $archive).Length
    if ($size -le 0 -or $size -gt 268435456) { throw 'Archive size exceeds Winc registry limit' }
    [IO.File]::WriteAllText("$archive.sha256","$hash  $([IO.Path]::GetFileName($archive))"+[Environment]::NewLine,[Text.Encoding]::ASCII)
    Write-Host "Binary archive: $archive ($size bytes) SHA256 $hash"
    # Verify the released executable from the package payload using offline mocks.
    & node tests/integration.mjs (Join-Path $payload 'copilot-suggestions.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Mock integration failed' }
    & node tests/preview.mjs (Join-Path $payload 'copilot-suggestions.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Offline preview failed' }
    # Check the bundled official server can start without using credentials or source files.
    $v = & node $entry --version
    if ($LASTEXITCODE -ne 0 -or "$v" -notmatch [regex]::Escape((Get-Content $server/package.json -Raw | ConvertFrom-Json).dependencies.'@github/copilot-language-server')) {
        throw 'Bundled language server version check failed'
    }
} finally { Pop-Location }
