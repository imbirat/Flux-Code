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

function Normalize-Remote([string]$raw) {
  if (-not $raw) { return $null }
  $value = $raw.Trim().TrimEnd('/')
  if ($value -match '^git@([^:]+):(.+?)(?:\.git)?$') {
    return "https://$($Matches[1])/$($Matches[2])"
  }
  if ($value -match '^ssh://git@([^/]+)/(.+)$') {
    $sshPath = $Matches[2] -replace '\.git$', ''
    return "https://$($Matches[1])/$sshPath"
  }
  if ($value.EndsWith(".git")) { $value = $value.Substring(0, $value.Length - 4) }
  return $value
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

# Resolve the actual configured repository remote. Never invent or guess a URL.
$sourceUrl = $env:FLUX_SOURCE_URL
if (-not $sourceUrl -and (Test-Path (Join-Path $root ".git"))) {
  $remoteText = (& git -C $root remote get-url origin 2>$null)
  if ($LASTEXITCODE -eq 0 -and $remoteText) {
    $sourceUrl = $remoteText
  }
}
$sourceUrl = Normalize-Remote $sourceUrl
if (-not $sourceUrl -or $sourceUrl -match 'OWNER|REPO' -or $sourceUrl -notmatch '^https://github\.com/[^/]+/[^/]+$') {
  throw "Could not resolve the configured GitHub repository remote. Set FLUX_SOURCE_URL to https://github.com/<owner>/<repo>."
}
$env:FLUX_SOURCE_URL = $sourceUrl

$releaseBase = $env:FLUX_RELEASE_BASE_URL
if (-not $releaseBase) {
  $releaseBase = "$sourceUrl/releases/latest/download"
}
$releaseBase = $releaseBase.TrimEnd('/')
if ($releaseBase -match 'OWNER|REPO' -or $releaseBase -notmatch '^https://') {
  throw "FLUX_RELEASE_BASE_URL must be a real https release base URL. Found '$releaseBase'."
}
$env:FLUX_RELEASE_BASE_URL = $releaseBase
$env:FLUX_UPDATER_ENDPOINT = "$releaseBase/latest.json"

$env:FLUX_COMMIT = $commit
$env:FLUX_BUILD_DATE = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
Write-Host "Flux Code $version ($commit)"
Write-Host "Source: $sourceUrl"
Write-Host "Release base: $releaseBase"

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
conf.mainBinaryName = "fluxcode";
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

$signing = $false
$tempConfig = $null

if (-not $Unsigned) {
  if ($env:TAURI_SIGNING_PRIVATE_KEY) {
    Step "Using the updater signing key from the environment"
    $signing = $true
  }
}

if (-not $signing) {
  Write-Host "No updater signing key found in the environment (or -Unsigned was passed)." -ForegroundColor Yellow
  Write-Host "Building without updater artifacts; the app and installer are still produced." -ForegroundColor Yellow
  $tempConfig = Join-Path ([System.IO.Path]::GetTempPath()) "flux-unsigned.json"
  '{"bundle":{"createUpdaterArtifacts":false}}' | Set-Content -Path $tempConfig -Encoding Ascii
}

Step "Building the app and NSIS installer"
# Never launch the built app or installer from here.
$buildArgs = @("run", "tauri", "--", "build")
if (-not $signing) {
  $buildArgs += @("--config", $tempConfig)
}
& npm.cmd @buildArgs
$buildCode = $LASTEXITCODE
if ($tempConfig -and (Test-Path $tempConfig)) { Remove-Item $tempConfig -Force }
if ($buildCode -ne 0) { throw "tauri build failed with exit code $buildCode." }

function Assert-ReleaseExecutable([string]$path, [string]$expectedVersion) {
  if (-not (Test-Path $path)) {
    throw "Expected release executable not found at $path"
  }
  $item = Get-Item $path
  if ($item.Length -le 0) {
    throw "Release executable is empty: $path"
  }
  $stream = [System.IO.File]::OpenRead($path)
  try {
    $headerBytes = New-Object byte[] 2
    [void]$stream.Read($headerBytes, 0, 2)
  } finally {
    $stream.Dispose()
  }
  if ($headerBytes[0] -ne 0x4D -or $headerBytes[1] -ne 0x5A) {
    throw "Release file is not a Windows executable (missing MZ header): $path"
  }
  $info = $item.VersionInfo
  if ($info.ProductName -ne "Flux Code") {
    throw "Release executable has unexpected ProductName '$($info.ProductName)': $path"
  }
  if ($info.FileVersion -notlike "$expectedVersion*") {
    throw "Release executable has unexpected FileVersion '$($info.FileVersion)' (expected $expectedVersion): $path"
  }
}

Step "Collecting release files into release\"
$release = Join-Path $root "release"
New-Item -ItemType Directory -Force -Path $release | Out-Null

# Remove updater outputs from a previous run so unsigned builds never leave a
# stale manifest or signature next to new binaries.
foreach ($staleName in @("fluxinstaller.exe.sig", "latest.json")) {
  $stalePath = Join-Path $release $staleName
  if (Test-Path $stalePath) { Remove-Item $stalePath -Force }
}

$appPath = Join-Path $root "src-tauri\target\release\fluxcode.exe"
if (-not (Test-Path $appPath)) {
  throw "Expected app binary not found at $appPath"
}
Copy-Item $appPath (Join-Path $release "fluxcode.exe") -Force

$nsisDir = Join-Path $root "src-tauri\target\release\bundle\nsis"
$installers = @()
if (Test-Path $nsisDir) {
  $installers = @(Get-ChildItem $nsisDir -Filter "*-setup.exe" | Sort-Object LastWriteTime -Descending)
}
if ($installers.Count -eq 0) {
  throw "No NSIS installer was produced in $nsisDir"
}
$installer = $installers[0]
Copy-Item $installer.FullName (Join-Path $release "fluxinstaller.exe") -Force
Write-Host "Installer source: $($installer.Name)"

$signaturePath = "$($installer.FullName).sig"
$releaseSignature = Join-Path $release "fluxinstaller.exe.sig"
if ($signing) {
  if (-not (Test-Path $signaturePath)) {
    throw "Updater signing key was configured but no signature was produced at $signaturePath"
  }
  Copy-Item $signaturePath $releaseSignature -Force
  $signature = (Get-Content $releaseSignature -Raw).Trim()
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
        url = "$releaseBase/fluxinstaller.exe"
      }
    }
  }
  $json = $latest | ConvertTo-Json -Depth 6
  [System.IO.File]::WriteAllText(
    (Join-Path $release "latest.json"),
    $json,
    (New-Object System.Text.UTF8Encoding($false))
  )
  Write-Host "Signed updater artifact, fluxinstaller.exe.sig and latest.json written." -ForegroundColor Green
} else {
  Write-Host "This build is unsigned; no latest.json or signature was produced." -ForegroundColor Yellow
}

$sumNames = @("fluxcode.exe", "fluxinstaller.exe")
if (Test-Path (Join-Path $release "fluxinstaller.exe.sig")) { $sumNames += "fluxinstaller.exe.sig" }
if (Test-Path (Join-Path $release "latest.json")) { $sumNames += "latest.json" }
$sums = @()
foreach ($name in $sumNames) {
  $file = Join-Path $release $name
  $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
  $size = (Get-Item $file).Length
  $sums += "$hash  $name  ($size bytes)"
}
$sumText = ($sums -join "`n") + "`n"
[System.IO.File]::WriteAllText((Join-Path $release "SHA256SUMS.txt"), $sumText, (New-Object System.Text.UTF8Encoding($false)))

Step "Verifying release outputs"
$releaseApp = Join-Path $release "fluxcode.exe"
$releaseInstaller = Join-Path $release "fluxinstaller.exe"
Assert-ReleaseExecutable $releaseApp $version
Assert-ReleaseExecutable $releaseInstaller $version
Write-Host "Verified Windows executables and product metadata." -ForegroundColor Green

Write-Host ""
Write-Host "Flux Code $version is ready in release\" -ForegroundColor Green
Write-Host "  release\fluxcode.exe"
Write-Host "  release\fluxinstaller.exe"
if (Test-Path (Join-Path $release "fluxinstaller.exe.sig")) {
  Write-Host "  release\fluxinstaller.exe.sig"
}
if (Test-Path (Join-Path $release "latest.json")) {
  Write-Host "  release\latest.json"
}
Write-Host "  release\SHA256SUMS.txt"
