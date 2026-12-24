# Signs a release on the owner's computer (docs/RELEASE_SIGNING.md, variant A).
#
#   powershell -ExecutionPolicy Bypass -File scripts\sign-release.ps1 -Tag v0.5.0 -Key D:\Keys\lisek-main.key
#
# Downloads SHA256SUMS of the draft release, checks that it lists this
# version's packages, signs it with minisign (which asks for the key's
# password), checks the signature with the public keys in this repository and
# uploads SHA256SUMS.minisig. Publishing stays a separate step.
# Needs minisign; the GitHub CLI (gh) is optional: without it, pass
# -SumsFile with the SHA256SUMS downloaded in the browser.
param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [Parameter(Mandatory = $true)][string]$Key,
    [string]$SumsFile = "",
    [string]$Repo = "LisekMovieApp/LisekMovie-Desktop"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if ($Tag -notmatch '^v\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') { throw "Unexpected tag: $Tag" }
if (-not (Test-Path -LiteralPath $Key)) { throw "Key file not found: $Key" }
$keyPath = (Resolve-Path -LiteralPath $Key).Path
if ($keyPath.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
    throw "The private key lies inside the repository folder. Move it elsewhere first."
}
if (-not (Get-Command minisign -ErrorAction SilentlyContinue)) {
    throw "minisign not found. Install it first (docs/RELEASE_SIGNING.md)."
}
$gh = [bool](Get-Command gh -ErrorAction SilentlyContinue)

$work = Join-Path ([IO.Path]::GetTempPath()) ("lisek-sign-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work | Out-Null
$sums = Join-Path $work "SHA256SUMS"
if ($SumsFile -ne "") {
    Copy-Item -LiteralPath $SumsFile -Destination $sums
} elseif ($gh) {
    gh release download $Tag --repo $Repo --pattern SHA256SUMS --dir $work
    if ($LASTEXITCODE -ne 0) { throw "Could not download SHA256SUMS of $Tag." }
} else {
    throw "Without gh, download SHA256SUMS of $Tag in the browser and pass it with -SumsFile."
}

# The version in the file names ties the signature to this release.
$version = $Tag.Substring(1)
$lines = @(Get-Content -LiteralPath $sums | Where-Object { $_ -ne "" })
$other = @($lines | Where-Object { $_ -notmatch ('^[0-9a-f]{64} [ *]lisekmovie[-_]' + [regex]::Escape($version) + '[-_]') })
if ($lines.Count -eq 0 -or $other.Count -gt 0) {
    throw "SHA256SUMS has lines that do not belong to ${version}: $($other -join '; ')"
}
Write-Host "Signing these sums:"
$lines | ForEach-Object { Write-Host "  $_" }

$signature = Join-Path $work "SHA256SUMS.minisig"
minisign -S -s $keyPath -m $sums -x $signature -t "LisekMovie Desktop $Tag"
if ($LASTEXITCODE -ne 0) { throw "Signing failed." }

$trusted = $false
# Windows PowerShell turns the "wrong key" message of minisign into an error that
# would stop the script, even with 2>$null.
$ErrorActionPreference = "Continue"
foreach ($name in "main.pub", "spare.pub") {
    $public = Join-Path $root "assets/update-keys/$name"
    minisign -V -q -p $public -m $sums -x $signature 2>$null
    if ($LASTEXITCODE -eq 0) { $trusted = $true; Write-Host "The signature matches $name."; break }
}
$ErrorActionPreference = "Stop"
if (-not $trusted) {
    throw "The signature matches neither key in assets/update-keys: installed apps would refuse it."
}

if ($gh -and $SumsFile -eq "") {
    gh release upload $Tag $signature --repo $Repo
    if ($LASTEXITCODE -ne 0) { throw "Uploading the signature failed. The file is $signature" }
    Write-Host "Uploaded. Now open the draft on GitHub and press Publish release."
} else {
    if ($SumsFile -ne "") {
        $beside = Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $SumsFile).Path) "SHA256SUMS.minisig"
        Copy-Item -LiteralPath $signature -Destination $beside
        $signature = $beside
    }
    Write-Host "Add this file to the draft release on GitHub, then press Publish release:"
    Write-Host "  $signature"
}
