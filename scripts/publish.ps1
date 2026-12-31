[CmdletBinding()]
param([Parameter(Mandatory)][long]$RunId)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    $repo=(& gh repo view --json nameWithOwner --jq .nameWithOwner).Trim()
    if ($LASTEXITCODE -ne 0 -or !$repo) { throw 'Unable to resolve repository' }
    if (git status --porcelain) { throw 'Clean working tree required; commit source before publishing' }
    if ((git branch --show-current) -ne 'main') { throw 'Publish from main' }
    $run=gh run view $RunId --repo $repo --json status,conclusion,headSha,workflowName,url | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $run.status -ne 'completed' -or $run.conclusion -ne 'success' -or $run.workflowName -ne 'Build release binaries') {
        throw 'A successful Build release binaries workflow is required'
    }
    git merge-base --is-ancestor $run.headSha HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Build commit is not in current main history' }
    git diff --quiet $run.headSha HEAD -- src tests LICENSE LICENSE-WINC-SDK Cargo.toml Cargo.lock build.rs scripts/package.ps1 scripts/package.py .github/workflows/build.yml
    if ($LASTEXITCODE -ne 0) { throw 'Build inputs have changed since the selected run' }
    $path='plugins/copilot-suggestions/plugin.json'
    $m=Get-Content -LiteralPath $path -Encoding utf8 -Raw|ConvertFrom-Json
    $built=git show ($run.headSha+':'+$path)|Out-String|ConvertFrom-Json
    if ($m.version -ne $built.version -or ($m.contributes.settings|ConvertTo-Json -Depth 32 -Compress) -ne ($built.contributes.settings|ConvertTo-Json -Depth 32 -Compress)) {
        throw 'Version or embedded settings differ from the build input'
    }
    $tag='v'+$m.version
    gh release view $tag --repo $repo 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) { throw "$tag already exists; do not overwrite a published release" }
    $destination=Join-Path $root ('.work/release-'+$RunId+'-'+[Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    & gh run download $RunId --repo $repo --dir $destination
    if ($LASTEXITCODE -ne 0) { throw 'Artifact download failed' }
    $python = if ($IsWindows) { 'python' } else { 'python3' }
    $binaries=[ordered]@{}
    $assets=@()
    foreach($key in @('windows-x64','windows-arm64','macos-x64','macos-arm64','linux-x64','linux-arm64')) {
        $folder=Join-Path $destination "$key"
        $name="copilot-suggestions-$($m.version)-$key.zip"
        $archive=Join-Path $folder $name
        $sumfile="$archive.sha256"
        if (!(Test-Path -LiteralPath $archive -PathType Leaf) -or !(Test-Path -LiteralPath $sumfile -PathType Leaf)) {throw "Missing $key artifact"}
        $sha=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        $declared=((Get-Content -LiteralPath $sumfile -Raw).Trim() -split '\s+')[0]
        if ($declared -ne $sha) {throw "Checksum mismatch for $key"}
        $size=(Get-Item -LiteralPath $archive).Length
        if ($size -le 0 -or $size -gt 268435456) {throw 'Artifact exceeds registry size limit'}
        & $python scripts/package.py $key --verify $archive
        if ($LASTEXITCODE -ne 0) { throw "Invalid platform archive: $key" }
        $binaries["$key"]=[ordered]@{
            url="https://github.com/$repo/releases/download/$tag/$name"
            sha256=$sha
            size=$size
        }
        $assets += @($archive,$sumfile)
    }
    $m.main | Add-Member -NotePropertyName binaries -NotePropertyValue ([pscustomobject]$binaries) -Force
    $json=($m|ConvertTo-Json -Depth 32).TrimEnd()+[char]10
    [IO.File]::WriteAllText((Join-Path $root $path),$json,[Text.UTF8Encoding]::new($false))
    git add -- $path
    git diff --cached --check
    if ($LASTEXITCODE -ne 0) {throw 'Invalid publication metadata diff'}
    if (git diff --cached --name-only) {
        git commit -m "chore: 完善 $($m.version) 发行包索引"
        if ($LASTEXITCODE -ne 0) {throw 'Commit failed'}
        git push origin main
        if ($LASTEXITCODE -ne 0) {throw 'Push failed'}
    }
    $commit=(git rev-parse HEAD).Trim()
    $notes=Join-Path $destination 'release-notes.md'
    @(
        "# Copilot Suggestions $($m.version)",
        '',
        '- Native inline completions and Next Edit Suggestions in Winc.',
        '- Windows, macOS and Linux on x64 and ARM64. Install or select the official Copilot Language Server in Winc.',
        '- Winc 0.4.390+ and a GitHub Copilot account. The npm installation requires Node.js and npm.',
        '',
        "Build and tests: $($run.url)",
        '',
        'Install via Winc Add Plugin using the repository Git URL. The ZIP files below are platform binaries verified by the plugin manifest.'
    )|Set-Content -LiteralPath $notes -Encoding utf8NoBOM
    & gh release create $tag @assets --repo $repo --target $commit --title "Copilot Suggestions $($m.version)" --notes-file $notes
    if ($LASTEXITCODE -ne 0) {throw 'GitHub release creation failed'}
    $release=gh release view $tag --repo $repo --json tagName,url,isDraft,assets | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $release.isDraft -or $release.assets.Count -ne 12) {throw 'Release verification failed'}
    foreach($entry in $binaries.Values){
        $file=$entry.url.Split('/')[-1]
        $asset=$release.assets|Where-Object name -eq $file
        if (!$asset -or $asset.size -ne $entry.size -or ($asset.digest -and $asset.digest -ne ('sha256:'+$entry.sha256))) {throw "Release asset mismatch: $file"}
    }
    $info=gh api "repos/$repo" --jq '{repository: .full_name, owner_id: .owner.id, repository_id: .id}'|ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) {throw 'Cannot obtain repository identity'}
    $author=$repo.Split('/')[0]
    $registration=@"
repository = "$($info.repository)"
owner_id = $($info.owner_id)
repository_id = $($info.repository_id)
path = "plugins/copilot-suggestions"
version = "$($m.version)"
commit = "$commit"

[[authors]]
name = "$author"
github = "$author"
"@
    [IO.File]::WriteAllText((Join-Path $root 'registry-submission.local.toml'),$registration+[char]10,[Text.UTF8Encoding]::new($false))
    Write-Host "Published $($release.url)"
    Write-Host "Registry TOML: $root\registry-submission.local.toml"
    Write-Host "Build provenance: $($run.url)"
} finally {Pop-Location}
