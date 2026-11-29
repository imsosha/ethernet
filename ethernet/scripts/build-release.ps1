param(
  [string]$Version = "3.0.0",
  [string]$Channel = "stable",
  [string]$Variant = "standard",
  [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$ClientDir = Join-Path $RootDir "client"
$TauriDir = Join-Path $RootDir "telegram-tauri\src-tauri"
$InstallerDir = Join-Path $RootDir "ethernet-installer\src-tauri"
$ReleaseOutDir = Join-Path $RootDir "release"
$StageDir = Join-Path $ReleaseOutDir ".stage"

$cleanVersion = $Version.Trim().TrimStart('v', 'V')
if ([string]::IsNullOrWhiteSpace($cleanVersion)) {
  throw "Version must not be empty."
}

$cleanVariant = ($Variant.Trim().ToLowerInvariant() -replace '[^a-z0-9_-]', '')
if ([string]::IsNullOrWhiteSpace($cleanVariant)) {
  $cleanVariant = "standard"
}

if (-not $SkipBuild) {
  Write-Host "[1/4] Building client frontend bundle..." -ForegroundColor Cyan
  Push-Location $ClientDir
  try {
    & npm.cmd run app:build
    if ($LASTEXITCODE -ne 0) {
      throw "npm run app:build failed with exit code $LASTEXITCODE"
    }
  } finally {
    Pop-Location
  }

  Write-Host "[2/4] Building Tauri release binary..." -ForegroundColor Cyan
  Push-Location $TauriDir
  try {
    & cargo build --release
    if ($LASTEXITCODE -ne 0) {
      throw "cargo build --release failed with exit code $LASTEXITCODE"
    }
  } finally {
    Pop-Location
  }
} else {
  Write-Host "[1-2/4] Skipping builds (-SkipBuild)." -ForegroundColor Yellow
}

$TargetExe = Join-Path $TauriDir "target\release\ethernet.exe"
if (-not (Test-Path -LiteralPath $TargetExe)) {
  $RootExe = Join-Path $RootDir "ethernet.exe"
  if (Test-Path -LiteralPath $RootExe) {
    $TargetExe = $RootExe
  } else {
    throw "Release binary not found at $TargetExe"
  }
}

$DistDir = Join-Path $ClientDir "dist"
if (-not (Test-Path -LiteralPath (Join-Path $DistDir "index.html"))) {
  throw "Built frontend dist/index.html not found at $DistDir. Run without -SkipBuild first."
}

Write-Host "[3/4] Staging ethernet-release-v1 layout..." -ForegroundColor Cyan
if (Test-Path -LiteralPath $StageDir) {
  Remove-Item -LiteralPath $StageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "client\dist") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "client\electron") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "themes") | Out-Null

Copy-Item -Force -LiteralPath $TargetExe -Destination (Join-Path $StageDir "ethernet.exe")
Copy-Item -Force -Recurse -Path (Join-Path $DistDir "*") -Destination (Join-Path $StageDir "client\dist")

$ElectronFiles = @(
  "loader.js",
  "notifications.html",
  "notifications.js",
  "tray-menu.html",
  "tray-menu.js"
)
foreach ($ef in $ElectronFiles) {
  $src = Join-Path $ClientDir "electron\$ef"
  if (Test-Path -LiteralPath $src) {
    Copy-Item -Force -LiteralPath $src -Destination (Join-Path $StageDir "client\electron\$ef")
  }
}

$ThemesDir = Join-Path $RootDir "themes"
if (Test-Path -LiteralPath $ThemesDir) {
  Get-ChildItem -LiteralPath $ThemesDir -Filter "*.css" -File | ForEach-Object {
    Copy-Item -Force -LiteralPath $_.FullName -Destination (Join-Path $StageDir "themes\$($_.Name)")
  }
}

$ArchiveName = if ($cleanVariant -eq "standard") {
  "ethernet-v$cleanVersion-windows-x64.zip"
} else {
  "ethernet-v$cleanVersion-windows-x64-$cleanVariant.zip"
}
$ArchivePath = Join-Path $ReleaseOutDir $ArchiveName
if (Test-Path -LiteralPath $ArchivePath) {
  Remove-Item -LiteralPath $ArchivePath -Force
}

$ManifestObj = [ordered]@{
  format = "ethernet-release-v1"
  version = $cleanVersion
  channel = $Channel
  variant = $cleanVariant
  publishedAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  preservePaths = @(
    "ethernet-settings.json",
    "wallpapers/",
    "plugins/",
    "themes/",
    "translations/",
    "transcriptions/"
  )
}
$ManifestJson = $ManifestObj | ConvertTo-Json -Depth 5
Set-Content -LiteralPath (Join-Path $StageDir "release-manifest.json") -Value $ManifestJson -Encoding UTF8

Write-Host "[4/4] Compressing $ArchiveName and generating checksums..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $ReleaseOutDir | Out-Null
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
  $StageDir,
  $ArchivePath,
  [System.IO.Compression.CompressionLevel]::Optimal,
  $false
)
Remove-Item -LiteralPath $StageDir -Recurse -Force

$StandaloneName = "Ethernet-Windows-x64.exe"
$StandalonePath = Join-Path $ReleaseOutDir $StandaloneName
Copy-Item -Force -LiteralPath $TargetExe -Destination $StandalonePath

$InstallerExe = Join-Path $InstallerDir "target\release\ethernet-installer.exe"
if (-not (Test-Path -LiteralPath $InstallerExe)) {
  $InstallerExe = Join-Path $RootDir "ethernet-installer.exe"
}
$InstallerName = "ethernet-installer.exe"
$InstallerOutPath = Join-Path $ReleaseOutDir $InstallerName
$hasInstaller = Test-Path -LiteralPath $InstallerExe
if ($hasInstaller) {
  Copy-Item -Force -LiteralPath $InstallerExe -Destination $InstallerOutPath
}

$HashHex = (Get-FileHash -Algorithm SHA256 -LiteralPath $ArchivePath).Hash.ToLowerInvariant()
$StandaloneHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $StandalonePath).Hash.ToLowerInvariant()
$FileSize = (Get-Item -LiteralPath $ArchivePath).Length
$ChecksumsPath = Join-Path $ReleaseOutDir "checksums.sha256"

$checksumEntries = [ordered]@{}
if (Test-Path -LiteralPath $ChecksumsPath) {
  Get-Content -LiteralPath $ChecksumsPath | ForEach-Object {
    if ($_ -match '^\s*([0-9a-fA-F]{64})\s+(.+?)\s*$') {
      $checksumEntries[$matches[2]] = $matches[1].ToLowerInvariant()
    }
  }
}
$checksumEntries[$ArchiveName] = $HashHex
$checksumEntries[$StandaloneName] = $StandaloneHash
if ($hasInstaller) {
  $checksumEntries[$InstallerName] = (Get-FileHash -Algorithm SHA256 -LiteralPath $InstallerOutPath).Hash.ToLowerInvariant()
}

$checksumLines = foreach ($entry in $checksumEntries.GetEnumerator()) {
  "$($entry.Value)  $($entry.Key)"
}
Set-Content -LiteralPath $ChecksumsPath -Value ($checksumLines -join "`n") -Encoding ASCII

$ReleaseManifestTop = [ordered]@{
  format = "ethernet-release-v1"
  version = $cleanVersion
  channel = $Channel
  publishedAt = $ManifestObj.publishedAt
  preservePaths = $ManifestObj.preservePaths
  variants = @(
    [ordered]@{
      id = "$cleanVariant-win64"
      label = if ($cleanVariant -eq "standard") { "Windows x64 (Standard)" } else { "Windows x64 ($cleanVariant)" }
      file = $ArchiveName
      sha256 = $HashHex
      size = $FileSize
    }
  )
}
Set-Content -LiteralPath (Join-Path $ReleaseOutDir "release-manifest.json") -Value ($ReleaseManifestTop | ConvertTo-Json -Depth 6) -Encoding UTF8

Write-Host ""
Write-Host "Release package ready:" -ForegroundColor Green
Write-Host "  Archive    : $ArchivePath ($([math]::Round($FileSize / 1MB, 2)) MB)"
Write-Host "  Standalone : $StandalonePath"
if ($hasInstaller) {
  Write-Host "  Installer  : $InstallerOutPath"
}
Write-Host "  SHA-256    : $HashHex"
Write-Host "  Checksums  : $ChecksumsPath"
