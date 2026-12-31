[CmdletBinding()]
param(
    [ValidateSet('x64','arm64')][string]$Arch = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant(),
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$platform = if ($IsMacOS) { 'macos' } elseif ($IsLinux) { 'linux' } else { 'windows' }
$python = if ($platform -eq 'windows') { 'python' } else { 'python3' }
$options = @("$platform-$Arch")
if ($SkipBuild) { $options += '--skip-build' }
& $python (Join-Path $PSScriptRoot 'package.py') @options
if ($LASTEXITCODE -ne 0) { throw "Failed to package $platform-$Arch" }
