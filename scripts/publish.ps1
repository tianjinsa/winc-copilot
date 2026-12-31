[CmdletBinding()]
param(
    [Parameter(Mandatory)][long]$RunId,
    [string]$ArtifactDirectory,
    [string]$ExpectedVersion,
    [switch]$DryRun
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    $repo=(& gh repo view --json nameWithOwner --jq .nameWithOwner).Trim()
    if ($LASTEXITCODE -ne 0 -or !$repo) { throw 'Unable to resolve repository' }
    if (git status --porcelain) { throw 'Clean working tree required; commit source before publishing' }
    if ((git branch --show-current) -ne 'main') { throw 'Publish from main' }
    $head=(git rev-parse HEAD).Trim()
    $remoteMain=git ls-remote origin refs/heads/main
    if ($LASTEXITCODE -ne 0 -or ($remoteMain -split '\s+')[0] -ne $head) {throw 'Remote main changed; publish the latest source'}
    if ($ArtifactDirectory) {
        if ($env:GITHUB_ACTIONS -ne 'true' -or $env:GITHUB_WORKFLOW -ne 'Publish release' -or $env:GITHUB_SHA -ne $head -or $env:GITHUB_RUN_ID -ne "$RunId") {
            throw 'Same-run artifacts require the release workflow at its exact source commit'
        }
        $run=[pscustomobject]@{headSha=$head;url="$env:GITHUB_SERVER_URL/$repo/actions/runs/$RunId"}
        $destination=(Resolve-Path -LiteralPath $ArtifactDirectory).Path
    } else {
        $run=gh run view $RunId --repo $repo --json status,conclusion,headSha,workflowName,url | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or $run.status -ne 'completed' -or $run.conclusion -ne 'success' -or $run.workflowName -notin @('Build release binaries','Publish release')) {
            throw 'A successful build workflow is required'
        }
        git merge-base --is-ancestor $run.headSha HEAD
        if ($LASTEXITCODE -ne 0) { throw 'Build commit is not in current main history' }
        git diff --quiet $run.headSha HEAD -- src tests LICENSE LICENSE-WINC-SDK LICENSE-THIRD-PARTY plugins/copilot-suggestions/LICENSE plugins/copilot-suggestions/LICENSE-WINC-SDK plugins/copilot-suggestions/LICENSE-THIRD-PARTY Cargo.toml Cargo.lock build.rs scripts/package.ps1 scripts/package.py scripts/notices.py .github/workflows/build.yml
        if ($LASTEXITCODE -ne 0) { throw 'Build inputs have changed since the selected run' }
        $destination=Join-Path $root ('.work/release-'+$RunId+'-'+[Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Force -Path $destination | Out-Null
        $downloadArgs=@('run','download',"$RunId",'--repo',$repo,'--dir',$destination)
        foreach($key in @('windows-x64','windows-arm64','macos-x64','macos-arm64','linux-x64','linux-arm64')) {$downloadArgs += @('--name',$key)}
        & gh @downloadArgs
        if ($LASTEXITCODE -ne 0) {throw 'Artifact download failed'}
    }
    $path='plugins/copilot-suggestions/plugin.json'
    $m=Get-Content -LiteralPath $path -Encoding utf8 -Raw|ConvertFrom-Json
    $built=git show ($run.headSha+':'+$path)|Out-String|ConvertFrom-Json
    if ($m.version -ne $built.version -or ($m.contributes.settings|ConvertTo-Json -Depth 32 -Compress) -ne ($built.contributes.settings|ConvertTo-Json -Depth 32 -Compress)) {
        throw 'Version or embedded settings differ from the build input'
    }
    if ($ExpectedVersion -and $ExpectedVersion -ne $m.version) {throw "Expected version $ExpectedVersion, found $($m.version)"}
    $tag='v'+$m.version
    gh release view $tag --repo $repo 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {throw "$tag already exists (including drafts); inspect it before retrying"}
    $existingTag=git ls-remote --tags origin "refs/tags/$tag"
    if ($LASTEXITCODE -ne 0 -or $existingTag) {throw "$tag already exists or tag check failed"}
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
    [IO.File]::WriteAllText((Join-Path $destination 'plugin.json'),$json,[Text.UTF8Encoding]::new($false))
    if ($DryRun) {
        [IO.File]::WriteAllText((Join-Path $root '.work/release-manifest-preview.json'),$json,[Text.UTF8Encoding]::new($false))
        Write-Host "Verified six archives and checksums. No release, tag or commit created."
        if ($env:GITHUB_STEP_SUMMARY) {
            "### Release $tag validation passed. No publication performed." | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
        }
        return
    }
    # Verify the draft assets before modifying main or publishing a tag.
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
    & gh release create $tag @assets --repo $repo --target $head --draft --title "Copilot Suggestions $($m.version)" --notes-file $notes
    if ($LASTEXITCODE -ne 0) {throw 'Draft creation failed; inspect releases before retrying'}
    $release=gh release view $tag --repo $repo --json tagName,url,isDraft,assets | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or !$release.isDraft -or $release.assets.Count -ne $assets.Count) {throw 'Draft asset verification failed'}
    foreach($assetPath in $assets){
        $file=[IO.Path]::GetFileName($assetPath)
        $asset=$release.assets|Where-Object name -eq $file
        $hash=(Get-FileHash -LiteralPath $assetPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if (!$asset -or $asset.size -ne (Get-Item -LiteralPath $assetPath).Length -or $asset.digest -ne ('sha256:'+$hash)) {throw "Release asset mismatch: $file"}
    }
    [IO.File]::WriteAllText((Join-Path $root $path),$json,[Text.UTF8Encoding]::new($false))
    git add -- $path
    if ($LASTEXITCODE -ne 0) {throw 'Manifest staging failed'}
    git diff --cached --check
    if ($LASTEXITCODE -ne 0) {throw 'Invalid publication metadata diff'}
    if (git diff --cached --name-only) {
        git commit -m "chore: 完善 $($m.version) 发行包索引"
        if ($LASTEXITCODE -ne 0) {throw 'Commit failed'}
    }
    $commit=(git rev-parse HEAD).Trim()
    git tag $tag $commit
    if ($LASTEXITCODE -ne 0) {throw 'Tag creation failed'}
    git push --atomic origin HEAD:refs/heads/main "refs/tags/$tag"
    if ($LASTEXITCODE -ne 0) {throw 'Atomic push failed; draft remains unpublished'}
    & gh release edit $tag --repo $repo --draft=false --target $commit
    if ($LASTEXITCODE -ne 0) {throw 'Release publication failed; inspect draft and tag'}
    $release=gh release view $tag --repo $repo --json tagName,url,isDraft,assets | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $release.isDraft -or $release.assets.Count -ne $assets.Count) {throw 'Release verification failed'}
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
