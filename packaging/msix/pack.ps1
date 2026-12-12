#Requires -Version 5.1
<#
.SYNOPSIS
  Stage the Tauri release build and pack an unsigned MSIX for Microsoft Store upload.

.DESCRIPTION
  Builds (unless -SkipBuild), copies open-gen-studio.exe and the bundle resources listed in
  backend/tauri.conf.json (official/blueprints, official/loras) into a clean staging
  folder, applies Partner Center identity from identity.json, and runs `winapp pack`
  without a production
  certificate (the Store signs on submission).

  The package version comes from the app version (scripts/release-version.mjs --msix), so
  it always matches the build. Store packs refuse a pre-release version.

  For local sideload testing only, pass -SignLocal to generate/install a self-signed cert.

.PARAMETER SkipBuild
  Reuse an existing backend/target/release build.

.PARAMETER SignLocal
  Self-sign the MSIX for local install/testing (not for Store upload). A pre-release app
  version such as 0.3.0-beta.2 packs as 0.3.0.2.

.PARAMETER IdentityFile
  Path to JSON with name, publisher, publisherDisplayName (see identity.json.example).
#>
param(
  [switch]$SkipBuild,
  [switch]$SignLocal,
  [string]$IdentityFile = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$BackendDir = Join-Path $RepoRoot "backend"
$ReleaseDir = Join-Path $BackendDir "target\release"
$StagingDir = Join-Path $PSScriptRoot "staging"
$OutDir = Join-Path $PSScriptRoot "out"
$ManifestTemplate = Join-Path $PSScriptRoot "Package.appxmanifest"
$IconsDir = Join-Path $BackendDir "icons"

if (-not $IdentityFile) {
  $IdentityFile = Join-Path $PSScriptRoot "identity.json"
}

function Assert-Command([string]$Name) {
  if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
    throw @"
Required command '$Name' not found.
Install the winapp CLI: winget install microsoft.winappcli --source winget
"@
  }
}

function Read-MsixVersion {
  param([switch]$Store)

  # One rule for every release: scripts/release-version.mjs checks that every copy of the
  # app version agrees, then derives Major.Minor.Build.Revision from it (pre-releases too).
  $script = Join-Path $RepoRoot "scripts\release-version.mjs"
  if (Get-Command bun -ErrorAction SilentlyContinue) {
    $runner = "bun"
  } elseif (Get-Command node -ErrorAction SilentlyContinue) {
    $runner = "node"
  } else {
    throw "Need bun or node on PATH to read the app version"
  }
  $cliArgs = @($script, "--msix")
  if ($Store) { $cliArgs += "--store" }
  $out = & $runner @cliArgs
  if ($LASTEXITCODE -ne 0) {
    throw "Could not derive the MSIX version from the app version (see the message above)."
  }
  $version = ([string]$out).Trim()
  if ($version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "scripts/release-version.mjs printed '$version', not an MSIX version"
  }
  return $version
}

function Read-Identity {
  param([string]$Path)

  $identity = [ordered]@{
    name                  = $null
    publisher             = $null
    publisherDisplayName  = "Jamie Fairweather"
  }

  if (Test-Path -LiteralPath $Path) {
    $json = Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
    $props = @{}
    foreach ($p in $json.PSObject.Properties) { $props[$p.Name] = $p.Value }
    if ($props["name"]) { $identity.name = [string]$props["name"] }
    if ($props["publisher"]) { $identity.publisher = [string]$props["publisher"] }
    if ($props["publisherDisplayName"]) { $identity.publisherDisplayName = [string]$props["publisherDisplayName"] }
    if ($props.ContainsKey("version")) {
      Write-Warning "Ignoring 'version' in $Path. The package version always comes from the app version (bun run release:version)."
    }
  }

  if ($env:MSIX_IDENTITY_NAME) { $identity.name = $env:MSIX_IDENTITY_NAME }
  if ($env:MSIX_IDENTITY_PUBLISHER) { $identity.publisher = $env:MSIX_IDENTITY_PUBLISHER }
  if ($env:MSIX_PUBLISHER_DISPLAY_NAME) { $identity.publisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME }

  if (-not $identity.name -or $identity.name -like "REPLACE_*" -or $identity.name -like "YourPublisher*") {
    throw @"
Partner Center package identity Name is missing.
Copy packaging/msix/identity.json.example to packaging/msix/identity.json and fill in
values from Partner Center > Open Gen Studio > Product identity.
Or set MSIX_IDENTITY_NAME / MSIX_IDENTITY_PUBLISHER.
"@
  }
  if (-not $identity.publisher -or $identity.publisher -like "*REPLACE_*" -or $identity.publisher -like "*XXXXXXXX*") {
    throw "Partner Center Publisher (CN=...) is missing. Set it in identity.json or MSIX_IDENTITY_PUBLISHER."
  }
  if ($identity.publisher -notlike "CN=*") {
    throw "Publisher must be a certificate subject string starting with 'CN=' (from Partner Center)."
  }

  return [pscustomobject]$identity
}

function Write-StagedManifest {
  param(
    [string]$TemplatePath,
    [string]$DestinationPath,
    $Identity,
    [string]$Version
  )

  [xml]$xml = Get-Content -LiteralPath $TemplatePath -Raw -Encoding UTF8
  $ns = New-Object System.Xml.XmlNamespaceManager($xml.NameTable)
  $ns.AddNamespace("def", "http://schemas.microsoft.com/appx/manifest/foundation/windows10")

  $idNode = $xml.SelectSingleNode("//def:Identity", $ns)
  if (-not $idNode) { throw "Identity node not found in Package.appxmanifest" }
  $idNode.SetAttribute("Name", $Identity.name)
  $idNode.SetAttribute("Publisher", $Identity.publisher)
  $idNode.SetAttribute("Version", $Version)

  $props = $xml.SelectSingleNode("//def:Properties", $ns)
  $pubDisplay = $props.SelectSingleNode("def:PublisherDisplayName", $ns)
  if ($pubDisplay) { $pubDisplay.InnerText = $Identity.publisherDisplayName }

  $settings = New-Object System.Xml.XmlWriterSettings
  $settings.Indent = $true
  $settings.Encoding = New-Object System.Text.UTF8Encoding($false)
  $writer = [System.Xml.XmlWriter]::Create($DestinationPath, $settings)
  try {
    $xml.Save($writer)
  } finally {
    $writer.Dispose()
  }
}

function Copy-DirectoryContents {
  param([string]$Source, [string]$Destination)
  if (-not (Test-Path -LiteralPath $Source)) {
    throw "Required directory not found: $Source"
  }
  New-Item -ItemType Directory -Force -Path $Destination | Out-Null
  # Use Get-ChildItem + Copy-Item (not Copy-Item -LiteralPath ...\*):
  # -LiteralPath treats "*" as a literal filename, so staging used to ship empty folders.
  Get-ChildItem -LiteralPath $Source -Force | Copy-Item -Destination $Destination -Recurse -Force
}

function Assert-StagedCatalog {
  param(
    [string]$Dir,
    [string]$Label,
    [string]$Filter = "manifest.json"
  )
  $count = @(
    Get-ChildItem -LiteralPath $Dir -Recurse -Filter $Filter -File -ErrorAction SilentlyContinue
  ).Count
  if ($count -lt 1) {
    throw @"
Staged $Label has no $Filter files under $Dir.
The Store package would open with an empty catalog (cert failure 10.1.2.10).
Fix the copy step and re-pack.
"@
  }
  Write-Host "    $Label`: $count $Filter file(s)"
}

function Copy-BundleResources {
  param([string]$Destination)

  # Stage exactly what `tauri build` bundles, straight from the sources tauri.conf.json
  # names. target/release keeps every file an earlier build copied there (a deleted or
  # renamed Blueprint stays), so it is never a source for the package.
  $confPath = Join-Path $BackendDir "tauri.conf.json"
  $conf = Get-Content -LiteralPath $confPath -Raw -Encoding UTF8 | ConvertFrom-Json
  $resources = $conf.bundle.resources
  if (-not $resources -or $resources -isnot [System.Management.Automation.PSCustomObject]) {
    throw "tauri.conf.json bundle.resources must be a { source: target } map"
  }
  foreach ($entry in $resources.PSObject.Properties) {
    $source = Join-Path $BackendDir $entry.Name
    $target = Join-Path $Destination ([string]$entry.Value)
    if (Test-Path -LiteralPath $source -PathType Container) {
      Write-Host "    $($entry.Name) -> $($entry.Value)"
      Copy-DirectoryContents -Source $source -Destination $target
    } elseif (Test-Path -LiteralPath $source -PathType Leaf) {
      Write-Host "    $($entry.Name) -> $($entry.Value)"
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
      Copy-Item -LiteralPath $source -Destination $target -Force
    } else {
      throw "Bundle resource from tauri.conf.json not found: $source"
    }
  }
}

function Ensure-WideLogo {
  param([string]$SourcePng, [string]$DestPng)

  Add-Type -AssemblyName System.Drawing
  $src = [System.Drawing.Image]::FromFile($SourcePng)
  try {
    $bmp = New-Object System.Drawing.Bitmap 310, 150
    try {
      $g = [System.Drawing.Graphics]::FromImage($bmp)
      try {
        $g.Clear([System.Drawing.Color]::FromArgb(255, 18, 18, 20))
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $scale = [Math]::Min(310.0 / $src.Width, 150.0 / $src.Height)
        $w = [int]($src.Width * $scale)
        $h = [int]($src.Height * $scale)
        $x = [int]((310 - $w) / 2)
        $y = [int]((150 - $h) / 2)
        $g.DrawImage($src, $x, $y, $w, $h)
      } finally {
        $g.Dispose()
      }
      $bmp.Save($DestPng, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
      $bmp.Dispose()
    }
  } finally {
    $src.Dispose()
  }
}

function Stage-Assets {
  param([string]$AssetsDest)

  New-Item -ItemType Directory -Force -Path $AssetsDest | Out-Null
  $required = @(
    "StoreLogo.png",
    "Square44x44Logo.png",
    "Square150x150Logo.png",
    "Square310x310Logo.png"
  )
  foreach ($name in $required) {
    $src = Join-Path $IconsDir $name
    if (-not (Test-Path -LiteralPath $src)) {
      throw "Missing Store icon: $src (regenerate with: bunx tauri icon backend/icons/icon.png)"
    }
    Copy-Item -LiteralPath $src -Destination (Join-Path $AssetsDest $name) -Force
  }

  $iconPng = Join-Path $IconsDir "icon.png"
  if (-not (Test-Path -LiteralPath $iconPng)) {
    $iconPng = Join-Path $IconsDir "Square310x310Logo.png"
  }
  Ensure-WideLogo -SourcePng $iconPng -DestPng (Join-Path $AssetsDest "Wide310x150Logo.png")
}

Write-Host "==> Open Gen Studio MSIX pack"

$version = Read-MsixVersion -Store:(-not $SignLocal)
$identity = Read-Identity -Path $IdentityFile
Write-Host "    Identity: $($identity.name)"
Write-Host "    Publisher: $($identity.publisher)"
Write-Host "    Version: $version"

Assert-Command "winapp"

if (-not $SkipBuild) {
  # The Store updates MSIX installs, so this build makes no signed updater files and needs
  # no updater signing key (packaging/tauri.unsigned.conf.json).
  Write-Host "==> tauri build (NSIS target from tauri.conf.json, no updater files)"
  Push-Location $RepoRoot
  try {
    if (Get-Command bun -ErrorAction SilentlyContinue) {
      & bun run desktop:build:unsigned
    } elseif (Get-Command npm -ErrorAction SilentlyContinue) {
      & npm run desktop:build:unsigned
    } else {
      throw "Need bun or npm on PATH to run desktop:build:unsigned"
    }
    if ($LASTEXITCODE -ne 0) { throw "desktop:build:unsigned failed with exit code $LASTEXITCODE" }
  } finally {
    Pop-Location
  }
} else {
  Write-Host "==> Skipping build (-SkipBuild)"
}

$exePath = Join-Path $ReleaseDir "open-gen-studio.exe"
if (-not (Test-Path -LiteralPath $exePath)) {
  throw "Release binary not found: $exePath (run without -SkipBuild, or build first)"
}

Write-Host "==> Staging package contents"
if (Test-Path -LiteralPath $StagingDir) {
  Remove-Item -LiteralPath $StagingDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StagingDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Copy-Item -LiteralPath $exePath -Destination (Join-Path $StagingDir "open-gen-studio.exe") -Force

Copy-BundleResources -Destination $StagingDir

Write-Host "==> Validating staged catalogs"
Assert-StagedCatalog -Dir (Join-Path $StagingDir "official\blueprints") -Label "official/blueprints"
Assert-StagedCatalog -Dir (Join-Path $StagingDir "official\loras") -Label "official/loras"

Stage-Assets -AssetsDest (Join-Path $StagingDir "Assets")
Write-StagedManifest -TemplatePath $ManifestTemplate -DestinationPath (Join-Path $StagingDir "Package.appxmanifest") -Identity $identity -Version $version

$outName = "OpenGenStudio_$($version)_x64.msix"
$outPath = Join-Path $OutDir $outName

Write-Host "==> winapp pack"
$packArgs = @(
  "pack", $StagingDir,
  "--manifest", (Join-Path $StagingDir "Package.appxmanifest"),
  "--output", $outPath,
  "--executable", "open-gen-studio.exe"
)

if ($SignLocal) {
  $certPath = Join-Path $PSScriptRoot "devcert.pfx"
  Write-Host "    Local self-sign mode (not for Store upload)"
  & winapp cert generate --manifest (Join-Path $StagingDir "Package.appxmanifest") --output $certPath --if-exists Skip
  if ($LASTEXITCODE -ne 0) { throw "winapp cert generate failed" }
  $packArgs += @("--cert", $certPath)
} else {
  Write-Host "    Unsigned package for Microsoft Store (Store will sign on submission)"
}

& winapp @packArgs
if ($LASTEXITCODE -ne 0) { throw "winapp pack failed with exit code $LASTEXITCODE" }

if (-not (Test-Path -LiteralPath $outPath)) {
  # winapp may place the artifact next to CWD or alter the name; surface whatever landed in out/
  $found = Get-ChildItem -LiteralPath $OutDir -Filter "*.msix" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if ($found) {
    $outPath = $found.FullName
  } else {
    throw "MSIX was not produced at $outPath"
  }
}

Write-Host ""
Write-Host "Done: $outPath"
if (-not $SignLocal) {
  Write-Host "Upload this unsigned .msix in Partner Center → Packages. Do not code-sign it yourself."
} else {
  Write-Host "Sideload test: winapp cert install `"$(Join-Path $PSScriptRoot 'devcert.pfx')`" then Add-AppxPackage `"$outPath`""
}
