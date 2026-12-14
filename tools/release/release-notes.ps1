# Generate GitHub notes from the tag summary, Git history and package digests
# using the shared RealmRevival/.github renderer.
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

$header = if ($legacy) {
    @(
        '### Quick Start (Windows x86)',
        "1. Download and extract ``$zip``.",
        $(if ($Tag -eq 'v0.1.0-alpha') { '2. Run `Launch_DarkBlood.bat` with Python 3.8 or later.' } else { '2. Run `DarkBloodLauncher.exe`. Python is bundled.' }),
        '3. Click **Client Missing** and select your Steam `DarkBlood.exe` (build `1.6.5#0`). The launcher stages the client and installs the hook.',
        '4. Click **Start Local Server**, then **Play Dark Blood**.',
        '',
        'The game client is distributed separately. Expected SHA-256 for `DarkBlood.exe` is `a82ae3d71b596418c1f3593cb63d3f9746318d452143c2e88f6ebbaff339c931`.'
    )
} else {
    @(
        '### Quick Start (Windows x64)',
        "1. Run ``$setup`` for a per-user installation without administrator rights, or extract ``$zip`` to a writable folder.",
        '2. Open `DarkBloodLauncher.exe` and select your Dark Blood Online Steam client folder (build `1.6.5#0`).',
        '3. Start the local server, choose your patches and press **Play**.',
        '',
        'The game client is distributed separately. Expected SHA-256 for `DarkBlood.exe` is `a82ae3d71b596418c1f3593cb63d3f9746318d452143c2e88f6ebbaff339c931`.'
    )
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$shared = @(
    (Join-Path $repoRoot '.github-shared/scripts/render-release-notes.ps1'),
    (Join-Path (Split-Path $repoRoot -Parent) 'RealmRevival.github/scripts/render-release-notes.ps1')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (!$shared) {
    throw 'Missing shared render-release-notes.ps1 (clone RealmRevival/.github as sibling RealmRevival.github or .github-shared).'
}

$output = Join-Path (Resolve-Path $PackageDir) 'notes.md'
& $shared -Tag $Tag -Repository $Repository -HeaderLines $header -Summary $summary -Output $output -ChecksumLines $sums -Head $Head -AuthorAliases @{ CristianVita = '@CristianVita' } -RedactHexAddresses
