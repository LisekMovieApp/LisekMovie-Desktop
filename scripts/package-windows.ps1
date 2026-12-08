<#
.SYNOPSIS
  Builds the portable Windows package: dist/lisekmovie-<version>-windows-<arch>-portable.zip

.DESCRIPTION
  Expects `cargo build --release --target <Target>`, scripts/fetch-libmpv.ps1 and
  scripts/build-vulkan-loader.ps1 to have run. The zip contains everything needed
  to run after unpacking: lisekmovie.exe (static CRT), libmpv-2.dll,
  vulkan/vulkan-1.dll (fallback loader, used only when Windows has none), licenses. The script fails if the
  executable imports the Visual C++ runtime (VCRUNTIME*/MSVCP*), which would
  require the VC++ Redistributable on the user's machine.
#>
param(
    [Parameter(Mandatory)] [string]$Target,
    [ValidateSet('x86_64', 'aarch64')] [string]$MpvArch = 'x86_64'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target/$Target/release/lisekmovie.exe"
$mpv = Join-Path $root "third_party/libmpv/windows-$MpvArch/libmpv-2.dll"
$vkDir = Join-Path $root "third_party/vulkan-loader/windows-$MpvArch"
$vk = Join-Path $vkDir 'vulkan-1.dll'
foreach ($f in @($exe, $mpv, $vk)) { if (-not (Test-Path $f)) { throw "missing $f" } }

# --- dependency check (dumpbin from the installed Visual Studio) -------------
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$dumpbin = Get-ChildItem -Path (Join-Path $vs 'VC/Tools/MSVC') -Recurse -Filter dumpbin.exe |
    Where-Object { $_.FullName -match 'Hostx64\\x64' } | Select-Object -First 1
if (-not $dumpbin) { throw 'dumpbin.exe not found' }
foreach ($bin in @($exe, $mpv, $vk)) {
    $deps = & $dumpbin.FullName /nologo /dependents $bin | Where-Object { $_ -match '^\s+\S+\.dll\s*$' } | ForEach-Object { $_.Trim() }
    Write-Host "$(Split-Path -Leaf $bin) imports: $($deps -join ', ')"
    # api-ms-win-crt-* is the Universal CRT, part of Windows 10+: allowed.
    $crt = $deps | Where-Object { $_ -match '^(vcruntime|msvcp|ucrtbased|libc\+\+|libunwind|libgcc|libstdc\+\+|libwinpthread)' }
    if ($crt) { throw "$(Split-Path -Leaf $bin) depends on a runtime that is not part of Windows: $($crt -join ', ')" }
}

# --- package -------------------------------------------------------------------
# Release builds use the GUI subsystem (no console output), so read the version from Cargo.toml.
$version = ((Get-Content (Join-Path $root 'Cargo.toml')) -match '^version\s*=' | Select-Object -First 1).Split('"')[1]
$name = "lisekmovie-$version-windows-$MpvArch-portable"
$stage = Join-Path $root "dist/$name"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item $exe, $mpv $stage
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'vulkan') | Out-Null
Copy-Item $vk, (Join-Path $vkDir 'LICENSE.txt') (Join-Path $stage 'vulkan')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE.txt')
Copy-Item (Join-Path $root 'THIRD_PARTY_LICENSES.md') $stage
# Portable mode: settings, sessions list and caches stay in .\data.
Set-Content -Path (Join-Path $stage 'lisekmovie.portable') -Value 'Keep all LisekMovie data in the data folder next to this file. Delete this file to use the user profile instead.'

$zip = Join-Path $root "dist/$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage/*" -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
Set-Content -Path "$zip.sha256" -Value "$hash  $name.zip" -NoNewline
Write-Host "Packaged $zip ($hash)"
