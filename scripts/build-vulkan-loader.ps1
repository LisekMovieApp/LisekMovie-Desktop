<#
.SYNOPSIS
  Builds the Khronos Vulkan loader (vulkan-1.dll) from a pinned tag.

.DESCRIPTION
  libmpv-2.dll imports vulkan-1.dll. GPU drivers install it, but VMs and old
  machines may not have it, and then libmpv cannot load. The package ships this
  loader in vulkan/ next to libmpv; the app loads it only when the system has
  none (lisek-player::mpv_lib). See docs/ADR-002-libmpv-distribution.md.

  Needs git, CMake 3.22+, Python 3 and Visual Studio 2022 C++ tools. The loader
  links the CRT statically (its default), so no VC++ Redistributable is needed.
  The checked-out commit must match the pin, otherwise the script fails.

  Result: third_party/vulkan-loader/windows-<arch>/vulkan-1.dll and LICENSE.txt.

.PARAMETER Arch
  x86_64 (default) or aarch64.
#>
param(
    [ValidateSet('x86_64', 'aarch64')]
    [string]$Arch = 'x86_64'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$pin = Get-Content (Join-Path $PSScriptRoot 'vulkan-loader-pins.json') -Raw | ConvertFrom-Json
$dest = Join-Path $root "third_party/vulkan-loader/windows-$Arch"
$marker = Join-Path $dest '.commit'

if ((Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $pin.commit)) {
    Write-Host "Vulkan loader ($Arch) already built: $dest"
    exit 0
}

$work = Join-Path $root "third_party/build/vulkan-loader-$Arch"
$src = Join-Path $work 'src'
$build = Join-Path $work 'build'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force -Path $work | Out-Null

git -c advice.detachedHead=false clone --quiet --depth 1 --branch $pin.tag $pin.repo $src
if ($LASTEXITCODE -ne 0) { throw 'git clone failed' }
$head = (git -C $src rev-parse HEAD).Trim()
if ($head -ne $pin.commit) { throw "tag $($pin.tag) points to $head, expected $($pin.commit)" }

$platform = if ($Arch -eq 'aarch64') { 'ARM64' } else { 'x64' }
cmake -S $src -B $build -A $platform -D UPDATE_DEPS=ON -D BUILD_TESTS=OFF -D CMAKE_BUILD_TYPE=Release
if ($LASTEXITCODE -ne 0) { throw 'cmake configure failed' }
cmake --build $build --config Release --target vulkan --parallel
if ($LASTEXITCODE -ne 0) { throw 'cmake build failed' }

$dll = Get-ChildItem -Path $build -Recurse -Filter 'vulkan-1.dll' | Select-Object -First 1
if (-not $dll) { throw 'vulkan-1.dll not produced' }
if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item $dll.FullName $dest
Copy-Item (Join-Path $src 'LICENSE.txt') (Join-Path $dest 'LICENSE.txt')
Set-Content -Path $marker -Value $pin.commit -NoNewline
Write-Host "Vulkan loader ($Arch) ready: $dest"
