<#
.SYNOPSIS
  Downloads a pinned LGPL build of libmpv for Windows and verifies its SHA-256.

.DESCRIPTION
  The archive comes from zhongfly/mpv-winbuild ("mpv-dev-lgpl" variant: libmpv
  under LGPL-2.1-or-later with GPL-only components disabled). Upstream keeps
  releases for about 30 days only, so the project mirrors the exact archive in
  its own GitHub release (`mirror_tag` in libmpv-pins.json) and tries the mirror first. Either source
  must match the pinned SHA-256, otherwise the script fails.

  Result: third_party/libmpv/windows-<arch>/libmpv-2.dll (+ include/, libmpv.dll.a).
  third_party/ is git-ignored.

.PARAMETER Arch
  x86_64 (default) or aarch64.

.EXAMPLE
  pwsh scripts/fetch-libmpv.ps1 -Arch x86_64
#>
param(
    [ValidateSet('x86_64', 'aarch64')]
    [string]$Arch = 'x86_64'
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# Pins live in scripts/libmpv-pins.json (shared with .github/workflows/mirror-deps.yml).
$root = Split-Path -Parent $PSScriptRoot
$pins = (Get-Content (Join-Path $PSScriptRoot 'libmpv-pins.json') -Raw | ConvertFrom-Json).windows
$pin = $pins.archives.$Arch
$Release = $pins.upstream_tag
$MirrorTag = $pins.mirror_tag
$Upstream = $pins.upstream_repo
$cache = Join-Path $root 'third_party/cache'
$dest = Join-Path $root "third_party/libmpv/windows-$Arch"
$archive = Join-Path $cache $pin.file
$marker = Join-Path $dest '.sha256'

if ((Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $pin.sha256)) {
    Write-Host "libmpv ($Arch) already present: $dest"
    exit 0
}

New-Item -ItemType Directory -Force -Path $cache | Out-Null

function Test-Archive([string]$Path, [string]$Expected) {
    if (-not (Test-Path $Path)) { return $false }
    $actual = (Get-FileHash -Algorithm SHA256 -Path $Path).Hash.ToLowerInvariant()
    return $actual -eq $Expected
}

if (-not (Test-Archive $archive $pin.sha256)) {
    $urls = @(
        "https://github.com/LisekMovieApp/LisekMovie-Desktop/releases/download/$MirrorTag/$($pin.file)",
        "https://github.com/$Upstream/releases/download/$Release/$($pin.file)"
    )
    $ok = $false
    foreach ($url in $urls) {
        Write-Host "Downloading $url"
        try {
            Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
        } catch {
            Write-Host "  failed: $($_.Exception.Message)"
            continue
        }
        if (Test-Archive $archive $pin.sha256) { $ok = $true; break }
        Write-Host '  SHA-256 mismatch, discarding'
        Remove-Item -Force $archive
    }
    if (-not $ok) { throw "Could not download a verified libmpv archive for $Arch" }
}

if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
New-Item -ItemType Directory -Force -Path $dest | Out-Null

# Prefer 7-Zip when installed (GitHub runners have it). Otherwise use the bundled
# bsdtar, which reads 7z only on Windows 11 23H2+ (not on Windows Server 2022).
$sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
if (-not $sevenZip) {
    $candidate = Join-Path $env:ProgramFiles '7-Zip/7z.exe'
    if (Test-Path $candidate) { $sevenZip = $candidate }
}
if ($sevenZip) {
    & $sevenZip x $archive "-o$dest" -y | Out-Null
} else {
    $tar = Join-Path $env:SystemRoot 'System32/tar.exe'
    & $tar -xf $archive -C $dest
}
if ($LASTEXITCODE -ne 0) { throw "Extraction failed ($LASTEXITCODE)" }
if (-not (Test-Path (Join-Path $dest 'libmpv-2.dll'))) { throw 'libmpv-2.dll missing after extraction' }

Set-Content -Path $marker -Value $pin.sha256 -NoNewline
Write-Host "libmpv ($Arch) ready: $dest"
