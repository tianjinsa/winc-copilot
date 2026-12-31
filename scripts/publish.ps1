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
    git diff --quiet $run.headSha HEAD -- src tests server Cargo.toml Cargo.lock build.rs scripts/package.ps1 .github/workflows/build.yml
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
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $binaries=[ordered]@{}
    $assets=@()
    foreach($arch in @('x64','arm64')) {
        $folder=Join-Path $destination "windows-$arch"
        $name="copilot-suggestions-$($m.version)-windows-$arch.zip"
        $archive=Join-Path $folder $name
        $sumfile="$archive.sha256"
        if (!(Test-Path -LiteralPath $archive -PathType Leaf) -or !(Test-Path -LiteralPath $sumfile -PathType Leaf)) {throw "Missing $arch artifact"}
        $sha=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        $declared=((Get-Content -LiteralPath $sumfile -Raw).Trim() -split '\s+')[0]
        if ($declared -ne $sha) {throw "Checksum mismatch for $arch"}
        $size=(Get-Item -LiteralPath $archive).Length
        if ($size -le 0 -or $size -gt 268435456) {throw 'Artifact exceeds registry size limit'}
        $zip=[IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $names=@($zip.Entries|ForEach-Object { $_.FullName.Replace('\','/') })
            if ($names|Where-Object {$_ -match '(^/|^[A-Z a-z]:|(^|/)\.\.(/|$))'}) {throw 'Unsafe ZIP path'}
            if ($names.Count -ne @($names|Select-Object -Unique).Count) {throw 'Duplicate ZIP entry'}
            if ('server/node_modules/@github/copilot-language-server/dist/language-server.js' -notin $names) {throw 'Missing official CLS'}
            if ('server/node_modules/@github/copilot-language-server/LICENSE' -notin $names) {throw 'Missing upstream license'}
            $entry=$zip.GetEntry('copilot-suggestions.exe')
            if (!$entry) {throw 'No executable at archive root'}
            $stream=$entry.Open()
            $data=[IO.MemoryStream]::new()
            try {
                $stream.CopyTo($data)
                $reader=[IO.BinaryReader]::new($data)
                $data.Position=0
                if ($reader.ReadUInt16() -ne 0x5a4d) {throw 'Invalid executable'}
                $data.Position=0x3c
                $data.Position=$reader.ReadUInt32()
                if ($reader.ReadUInt32() -ne 0x4550) {throw 'Invalid PE signature'}
                $machine=$reader.ReadUInt16()
                $expected=if($arch -eq 'x64'){0x8664}else{0xAA64}
                if($machine -ne $expected){throw "Wrong PE architecture: $arch"}
            } finally { $stream.Dispose(); $data.Dispose() }
        } finally { $zip.Dispose() }
        $binaries["windows-$arch"]=[ordered]@{
            url="https://github.com/$repo/releases/download/$tag/$name"
            sha256=$sha
            size=$size
        }
        $assets += @($archive,$sumfile)
    }
    $m.main.binaries=[pscustomobject]$binaries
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
        '- Windows x64 and ARM64, with the pinned official Copilot Language Server.',
        '- Winc 0.4.390+ and Node.js 20.8+; GitHub Copilot account required.',
        '',
        "Build and tests: $($run.url)",
        '',
        'Install via Winc Add Plugin using the repository Git URL. The ZIP files below are platform binaries verified by the plugin manifest.'
    )|Set-Content -LiteralPath $notes -Encoding utf8NoBOM
    & gh release create $tag @assets --repo $repo --target $commit --title "Copilot Suggestions $($m.version)" --notes-file $notes
    if ($LASTEXITCODE -ne 0) {throw 'GitHub release creation failed'}
    $release=gh release view $tag --repo $repo --json tagName,url,isDraft,assets | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $release.isDraft -or $release.assets.Count -ne 4) {throw 'Release verification failed'}
    foreach($entry in $binaries.Values){
        $file=$entry.url.Split('/')[-1]
        $asset=$release.assets|Where-Object name -eq $file
        if (!$asset -or $asset.size -ne $entry.size -or ($asset.digest -and $asset.digest -ne ('sha256:'+$entry.sha256))) {throw "Release asset mismatch: $file"}
    }
    $info=gh api "repos/$repo" --jq '{repository: .full_name, owner_id: .owner.id, repository_id: .id}'|ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) {throw 'Cannot obtain repository identity'}
    $author=$repo.Split('/')[0]
    @(
        'repository = "'+$info.repository+'"',
        'owner_id = '+$info.owner_id,
        'repository_id = '+$info.repository_id,
        'path = "plugins/copilot-suggestions"',
        'version = "'+$m.version+'"',
        'commit = "'+$commit+'"',
        '',
        '[[authors]]',
        'name = "'+$author+'"',
        'github = "'+$author+'"'
    )|Set-Content -LiteralPath 'registry-submission.local.toml' -Encoding utf8NoBOM
    Write-Host "Published $($release.url)"
    Write-Host "Registry TOML: $root\registry-submission.local.toml"
    Write-Host "Build provenance: $($run.url)"
} finally {Pop-Location}
