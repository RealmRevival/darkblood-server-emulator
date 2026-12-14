# Generate GitHub notes from the tag summary, Git history and package digests.
param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [string]$PackageDir = 'dist',
    [string]$Head = 'HEAD',
    [string]$Repository = 'RealmRevival/darkblood-server-emulator'
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
if ($Tag -notmatch '^v\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') { throw "Invalid release tag $Tag" }
$summary = [IO.File]::ReadAllText((Resolve-Path "docs/releases/$Tag.md")).Trim()
if (!$summary -or $summary.Contains('<!-- TODO')) { throw "Finish the summary for $Tag." }
# Keep release highlights in lists while allowing numbered migration instructions.
$listSection = $false
foreach ($line in $summary -split '\r?\n') {
    if ($line -match '^### (.+)$') {
        $listSection = $Matches[1] -in 'Added', 'Changed', 'Fixed', 'Removed', 'Known limitations'
    } elseif ($listSection -and $line.Trim() -and $line -notmatch '^- \S|^\s+') {
        throw "Use one bullet per change in docs/releases/$Tag.md: $line"
    }
}
$sums = @(Get-Content -LiteralPath (Join-Path $PackageDir 'SHA256SUMS.txt'))
$files = foreach ($line in $sums) {
    if ($line -notmatch '^[a-fA-F0-9]{64}  (DarkBlood-Emulator-[\w.-]+\.(zip|exe))$') { throw "Invalid checksum entry: $line" }
    $Matches[1]
}
$version = $Tag.Substring(1)
$legacy = $Tag -match '^v0\.[1-7]\.0-alpha$'
$zip = if ($legacy) { "DarkBlood-Emulator-$Tag-win32.zip" } else { "DarkBlood-Emulator-$version-windows-x64-portable.zip" }
$setup = "DarkBlood-Emulator-$version-windows-x64-setup.exe"
if ($zip -notin $files -or (!$legacy -and $setup -notin $files)) { throw "Missing package digest for $Tag" }

$previous = git describe --tags --match 'v[0-9]*' --abbrev=0 --always "$Head^"
if ($LASTEXITCODE -ne 0) { throw "Cannot resolve the parent of $Head." }
if ($previous -notmatch '^v') { $previous = $null }
$range = if ($previous) { "$previous..$Head" } else { $Head }
$log = @(git -c i18n.logOutputEncoding=UTF-8 log --no-merges '--format=%h%x1f%H%x1f%an%x1f%ae%x1f%s' $range)
if ($LASTEXITCODE -ne 0) { throw 'git log failed' }

$logins = @{}
function Resolve-Login([string]$sha, [string]$name, [string]$email) {
    if ($logins.ContainsKey($email)) { return $logins[$email] }
    $login = $null
    if ($email -match '^(?:\d+\+)?([^@]+)@users\.noreply\.github\.com$') {
        $login = $Matches[1]
    } else {
        try {
            $login = gh api "repos/$Repository/commits/$sha" --jq '.author.login' 2>$null
            if ($LASTEXITCODE -ne 0) { $login = $null }
        } catch { $login = $null }
    }
    $value = if ($login) { "@$login" } else { $name }
    $logins[$email] = $value
    return $value
}

$groups = [ordered]@{
    'Features' = New-Object System.Collections.Generic.List[string]
    'Bug Fixes' = New-Object System.Collections.Generic.List[string]
    'Refactoring & Performance' = New-Object System.Collections.Generic.List[string]
    'Docs, Tests & Tooling' = New-Object System.Collections.Generic.List[string]
}
$commits = @()
# Earlier releases credit this contributor even when GitHub cannot link the commit email.
$byName = @{ CristianVita = '@CristianVita' }
foreach ($line in $log) {
    $parts = $line -split [char]0x1f
    if ($parts.Count -ne 5) { continue }
    $short, $sha, $name, $email, $subject = $parts
    if ($subject -match '\[skip ci\]' -or $name -match '\[bot\]') { continue }
    # Omit binary addresses in historical subjects.
    $subject = $subject -replace '(?i)\b(?:0x00|FUN_00)[0-9a-f]{6}\b', '[address]'
    $author = Resolve-Login $sha $name $email
    if ($author.StartsWith('@')) { $byName[$name] = $author }
    $commits += , @($short, $name, $author, $subject)
}
$count = $commits.Count
foreach ($commit in $commits) {
    $short, $name, $author, $subject = $commit
    # An email not linked to GitHub takes the login the same author name resolved to.
    if (!$author.StartsWith('@') -and $byName.ContainsKey($name)) { $author = $byName[$name] }
    $group = 'Docs, Tests & Tooling'
    $text = $subject
    if ($subject -match '^(\w+)(?:\(([^)]+)\))?!?:\s*(.+)$') {
        $kind = $Matches[1].ToLower()
        $text = if ($Matches[2]) { "**$($Matches[2])**: $($Matches[3])" } else { $Matches[3] }
        switch ($kind) {
            'feat' { $group = 'Features' }
            'fix' { $group = 'Bug Fixes' }
            { $_ -in 'refactor', 'perf' } { $group = 'Refactoring & Performance' }
        }
    }
    $groups[$group].Add("- $text (``$short``, $author)")
}


$out = New-Object System.Collections.Generic.List[string]
if ($legacy) {
    $out.Add('### Quick Start (Windows x86)')
    $out.Add("1. Download and extract ``$zip``.")
    if ($Tag -eq 'v0.1.0-alpha') {
        $out.Add('2. Run `Launch_DarkBlood.bat` with Python 3.8 or later.')
    } else {
        $out.Add('2. Run `DarkBloodLauncher.exe`. Python is bundled.')
    }
    $out.Add('3. Click **Client Missing** and select your Steam `DarkBlood.exe` (build `1.6.5#0`). The launcher stages the client and installs the hook.')
    $out.Add('4. Click **Start Local Server**, then **Play Dark Blood**.')
} else {
    $out.Add('### Quick Start (Windows x64)')
    $out.Add("1. Run ``$setup`` for a per-user installation without administrator rights, or extract ``$zip`` to a writable folder.")
    $out.Add('2. Open `DarkBloodLauncher.exe` and select your Dark Blood Online Steam client folder (build `1.6.5#0`).')
    $out.Add('3. Start the local server, choose your patches and press **Play**.')
}
$out.Add('')
$out.Add('The game client is distributed separately. Expected SHA-256 for `DarkBlood.exe` is `a82ae3d71b596418c1f3593cb63d3f9746318d452143c2e88f6ebbaff339c931`.')
$out.Add('')
$out.Add($summary)
$out.Add('')
$out.Add($(if ($previous) { "### Changes since ``$previous`` ($count commits)" } else { "### Changes ($count commits)" }))
$out.Add('')
foreach ($entry in $groups.GetEnumerator()) {
    if ($entry.Value.Count -eq 0) { continue }
    $out.Add("#### $($entry.Key) ($($entry.Value.Count))")
    foreach ($bullet in $entry.Value) { $out.Add($bullet) }
    $out.Add('')
}

$out.Add('### Checksums')
$out.Add('```text')
foreach ($line in $sums) { $out.Add($line) }
$out.Add('```')
$out.Add('')
$out.Add($(if ($previous) {
    "**Full Changelog**: https://github.com/$Repository/compare/$previous...$tag"
} else {
    "**Full Changelog**: https://github.com/$Repository/commits/$tag"
}))

$output = Join-Path (Resolve-Path $PackageDir) 'notes.md'
[IO.File]::WriteAllText($output, ($out -join "`n") + "`n", [Text.UTF8Encoding]::new($false))
Write-Host "Wrote $output ($count commits)"
