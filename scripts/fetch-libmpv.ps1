<#
.SYNOPSIS
  Downloads a pinned LGPL build of libmpv for Windows and verifies its SHA-256.

.DESCRIPTION
  The archive comes from zhongfly/mpv-winbuild ("mpv-dev-lgpl" variant: libmpv
  under LGPL-2.1-or-later with GPL-only components disabled). Upstream keeps
  releases for about 30 days only, so the project mirrors the exact archive in
  its own GitHub release (tag below) and tries the mirror first. Either source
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

# ---- Pinned version -------------------------------------------------------
$Release = '2026-12-07-afd386480c'          # upstream release tag (mpv commit afd386480c)
$MirrorTag = 'deps-libmpv-2026-12-07'       # this repository's mirror release
$Pins = @{
    'x86_64'  = @{
        File   = 'mpv-dev-lgpl-x86_64-20261207-git-afd386480c.7z'
        Sha256 = '9be6211ccbe3eb44a1debcfe88de46f02976b142b152a0c661cc42f9b551d6a0'
    }
    'aarch64' = @{
        File   = 'mpv-dev-lgpl-aarch64-20261207-git-afd386480c.7z'
        Sha256 = '97028025353fa2702be16b4d479379313f1a4e70d6305fd954f63f1043b57773'
    }
}
# ---------------------------------------------------------------------------

$pin = $Pins[$Arch]
$root = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $root 'third_party/cache'
$dest = Join-Path $root "third_party/libmpv/windows-$Arch"
$archive = Join-Path $cache $pin.File
$marker = Join-Path $dest '.sha256'

if ((Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $pin.Sha256)) {
    Write-Host "libmpv ($Arch) already present: $dest"
    exit 0
}

New-Item -ItemType Directory -Force -Path $cache | Out-Null

function Test-Archive([string]$Path, [string]$Expected) {
    if (-not (Test-Path $Path)) { return $false }
    $actual = (Get-FileHash -Algorithm SHA256 -Path $Path).Hash.ToLowerInvariant()
    return $actual -eq $Expected
}

if (-not (Test-Archive $archive $pin.Sha256)) {
    $urls = @(
        "https://github.com/LisekMovieApp/LisekMovie-Desktop/releases/download/$MirrorTag/$($pin.File)",
        "https://github.com/zhongfly/mpv-winbuild/releases/download/$Release/$($pin.File)"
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
        if (Test-Archive $archive $pin.Sha256) { $ok = $true; break }
        Write-Host '  SHA-256 mismatch, discarding'
        Remove-Item -Force $archive
    }
    if (-not $ok) { throw "Could not download a verified libmpv archive for $Arch" }
}

if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
New-Item -ItemType Directory -Force -Path $dest | Out-Null

# Windows 10+ ships bsdtar (tar.exe), which reads 7z archives.
$tar = Join-Path $env:SystemRoot 'System32/tar.exe'
& $tar -xf $archive -C $dest
if ($LASTEXITCODE -ne 0) { throw "Extraction failed ($LASTEXITCODE)" }
if (-not (Test-Path (Join-Path $dest 'libmpv-2.dll'))) { throw 'libmpv-2.dll missing after extraction' }

Set-Content -Path $marker -Value $pin.Sha256 -NoNewline
Write-Host "libmpv ($Arch) ready: $dest"
