param(
  [switch]$SkipInstall,
  [switch]$Unsigned
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

function Step($text) {
  Write-Host ""
  Write-Host "==> $text" -ForegroundColor White
}

function Require-Command($name) {
  $command = Get-Command $name -ErrorAction SilentlyContinue
  if (-not $command) {
    throw "Required command '$name' was not found on PATH."
  }
}

Step "Checking the toolchain"
Require-Command "node"
Require-Command "npm.cmd"
Require-Command "cargo"

$majorMinor = (Get-Content (Join-Path $root "VERSION") -Raw).Trim()
if ($majorMinor -notmatch '^\d+\.\d+$') {
  throw "VERSION must contain MAJOR.MINOR with numbers only. Found '$majorMinor'."
}

$buildNumber = 0
$commit = "dev"
if (Test-Path (Join-Path $root ".git")) {
  $countText = (& git -C $root rev-list --count HEAD 2>$null)
  if ($LASTEXITCODE -eq 0 -and $countText -match '^\d+$') {
    $buildNumber = [int]$countText
  }
  $commitText = (& git -C $root rev-parse --short=12 HEAD 2>$null)
  if ($LASTEXITCODE -eq 0 -and $commitText) {
    $commit = $commitText.Trim()
  }
}
if ($env:FLUX_BUILD_NUMBER -match '^\d+$') {
  $buildNumber = [int]$env:FLUX_BUILD_NUMBER
}

$version = "$majorMinor.$buildNumber"
if ($env:FLUX_VERSION) {
  if ($env:FLUX_VERSION -notmatch '^\d+\.\d+\.\d+$') {
    throw "FLUX_VERSION must use MAJOR.MINOR.BUILD. Found '$($env:FLUX_VERSION)'."
  }
  $version = $env:FLUX_VERSION
}

$env:FLUX_COMMIT = $commit
$env:FLUX_BUILD_DATE = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
Write-Host "Flux Code $version ($commit)"

if (-not $env:FLUX_RELEASE_BASE_URL -and $env:FLUX_SOURCE_URL) {
  $env:FLUX_RELEASE_BASE_URL = "$($env:FLUX_SOURCE_URL.TrimEnd('/'))/releases/latest/download"
}
if ($env:FLUX_SOURCE_URL -match '^https://github\.com/[^/]+/[^/]+$') {
  $env:FLUX_UPDATER_ENDPOINT = "$($env:FLUX_SOURCE_URL.TrimEnd('/'))/releases/latest/download/latest.json"
}

Step "Syncing the version into package.json, Cargo.toml and tauri.conf.json"
$syncScript = @'
const fs = require("fs");
const version = process.env.FLUX_VERSION_RESOLVED;
if (!version) throw new Error("FLUX_VERSION_RESOLVED is missing");
const pkg = JSON.parse(fs.readFileSync("package.json", "utf8"));
pkg.version = version;
fs.writeFileSync("package.json", JSON.stringify(pkg, null, 2) + "\n");
const conf = JSON.parse(fs.readFileSync("src-tauri/tauri.conf.json", "utf8"));
conf.version = version;
const endpoint = process.env.FLUX_UPDATER_ENDPOINT;
if (endpoint) {
  conf.plugins.updater.endpoints = [endpoint];
}
fs.writeFileSync("src-tauri/tauri.conf.json", JSON.stringify(conf, null, 2) + "\n");
const cargoPath = "src-tauri/Cargo.toml";
const cargo = fs.readFileSync(cargoPath, "utf8");
const updated = cargo.replace(/^version = ".*"$/m, `version = "${version}"`);
if (updated === cargo && !cargo.includes(`version = "${version}"`)) {
  throw new Error("Could not update the package version in Cargo.toml");
}
fs.writeFileSync(cargoPath, updated);
'@
$syncPath = Join-Path ([System.IO.Path]::GetTempPath()) "flux-sync-version.cjs"
[System.IO.File]::WriteAllText($syncPath, $syncScript, (New-Object System.Text.UTF8Encoding($false)))
$env:FLUX_VERSION_RESOLVED = $version
& node $syncPath
if ($LASTEXITCODE -ne 0) { throw "Version sync failed." }
Remove-Item $syncPath -Force

if (-not (Test-Path (Join-Path $root "node_modules"))) {
  if ($SkipInstall) { throw "node_modules is missing and -SkipInstall was passed." }
  Step "Installing frontend dependencies"
  & npm.cmd install --no-audit --no-fund
  if ($LASTEXITCODE -ne 0) { throw "npm install failed." }
}

Step "Generating installer artwork when missing"
$header = Join-Path $root "src-tauri\installer\header.bmp"
$sidebar = Join-Path $root "src-tauri\installer\sidebar.bmp"
if (-not (Test-Path $header) -or -not (Test-Path $sidebar)) {
  & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root "src-tauri\installer\make-assets.ps1")
  if ($LASTEXITCODE -ne 0) { throw "Installer artwork generation failed." }
}

$keyPath = Join-Path $root ".secrets\updater.key"
$passwordPath = Join-Path $root ".secrets\updater.password"
$signing = $false
$tempConfig = $null

if (-not $Unsigned) {
  if ($env:TAURI_SIGNING_PRIVATE_KEY) {
    Step "Using the updater signing key from the environment"
    $signing = $true
  } elseif (Test-Path $keyPath) {
    Step "Using the local updater signing key"
    $signing = $true
    $env:TAURI_SIGNING_PRIVATE_KEY = $keyPath
    if (Test-Path $passwordPath) {
      $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = (Get-Content $passwordPath -Raw).Trim()
    } else {
      $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
    }
  }
}

if (-not $signing) {
  Write-Host "No updater signing key found (or -Unsigned was passed)." -ForegroundColor Yellow
  Write-Host "Building without updater artifacts; the app and installer are still produced." -ForegroundColor Yellow
  $tempConfig = Join-Path ([System.IO.Path]::GetTempPath()) "flux-unsigned.json"
  '{"bundle":{"createUpdaterArtifacts":false}}' | Set-Content -Path $tempConfig -Encoding Ascii
}

Step "Building the app and NSIS installer"
$buildArgs = @("run", "tauri", "build")
if (-not $signing) {
  $buildArgs += @("--", "--config", $tempConfig)
}
$buildProcess = Start-Process -FilePath "npm.cmd" -ArgumentList $buildArgs -NoNewWindow -Wait -PassThru
$buildCode = $buildProcess.ExitCode
if ($tempConfig -and (Test-Path $tempConfig)) { Remove-Item $tempConfig -Force }
if ($buildCode -ne 0) { throw "tauri build failed with exit code $buildCode." }

Step "Collecting release files into dist"
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$appPath = Join-Path $root "src-tauri\target\release\Flux.exe"
if (-not (Test-Path $appPath)) {
  throw "Expected app binary not found at $appPath"
}
Copy-Item $appPath (Join-Path $dist "Flux.exe") -Force

$nsisDir = Join-Path $root "src-tauri\target\release\bundle\nsis"
$installers = @()
if (Test-Path $nsisDir) {
  $installers = @(Get-ChildItem $nsisDir -Filter "*-setup.exe" | Sort-Object LastWriteTime -Descending)
}
if ($installers.Count -eq 0) {
  throw "No NSIS installer was produced in $nsisDir"
}
$installer = $installers[0]
Copy-Item $installer.FullName (Join-Path $dist "Installer.exe") -Force
Write-Host "Installer source: $($installer.Name)"

$signaturePath = "$($installer.FullName).sig"
$distSignature = Join-Path $dist "Installer.exe.sig"
if (Test-Path $signaturePath) {
  Copy-Item $signaturePath $distSignature -Force
  $signature = (Get-Content $signaturePath -Raw).Trim()
  $releaseBase = $env:FLUX_RELEASE_BASE_URL
  if (-not $releaseBase) {
    $releaseBase = "https://github.com/OWNER/REPO/releases/latest/download"
  }
  $releaseBase = $releaseBase.TrimEnd("/")
  $notes = $env:FLUX_RELEASE_NOTES
  if (-not $notes -and $env:FLUX_RELEASE_NOTES_FILE -and (Test-Path $env:FLUX_RELEASE_NOTES_FILE)) {
    $notes = (Get-Content $env:FLUX_RELEASE_NOTES_FILE -Raw).Trim()
  }
  if (-not $notes) { $notes = "Flux Code $version" }
  $latest = [ordered]@{
    version = $version
    notes = $notes
    pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
      "windows-x86_64" = [ordered]@{
        signature = $signature
        url = "$releaseBase/Installer.exe"
      }
    }
  }
  $json = $latest | ConvertTo-Json -Depth 6
  [System.IO.File]::WriteAllText(
    (Join-Path $dist "latest.json"),
    $json,
    (New-Object System.Text.UTF8Encoding($false))
  )
  Write-Host "Signed updater artifact and latest.json written." -ForegroundColor Green
} else {
  if (Test-Path $distSignature) { Remove-Item $distSignature -Force }
  if (Test-Path (Join-Path $dist "latest.json")) { Remove-Item (Join-Path $dist "latest.json") -Force }
  Write-Host "This build is unsigned; no latest.json was produced." -ForegroundColor Yellow
}

$sums = @()
foreach ($name in @("Flux.exe", "Installer.exe")) {
  $file = Join-Path $dist $name
  $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
  $size = (Get-Item $file).Length
  $sums += "$hash  $name  ($size bytes)"
}
$sumText = ($sums -join "`n") + "`n"
[System.IO.File]::WriteAllText((Join-Path $dist "SHA256SUMS.txt"), $sumText, (New-Object System.Text.UTF8Encoding($false)))

Write-Host ""
Write-Host "Flux Code $version is ready in dist\" -ForegroundColor Green
Write-Host "  dist\Flux.exe"
Write-Host "  dist\Installer.exe"
if (Test-Path (Join-Path $dist "latest.json")) {
  Write-Host "  dist\latest.json"
  Write-Host "  dist\Installer.exe.sig"
}
Write-Host "  dist\SHA256SUMS.txt"
