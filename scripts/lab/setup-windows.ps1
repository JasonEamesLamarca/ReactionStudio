# Idempotent setup of a lab-host lab `windows` environment (template windows-dev) for ReactionStudio.
# Run as an administrator, from the repository root. The template already has Visual Studio Build
# Tools (C:\BuildTools), the Windows SDK, Rust, Node, CMake, Python, LLVM (libclang, clang-cl),
# Ninja and the WebView2 Runtime; this adds what the build and the tests need on top. Every
# download is pinned and its SHA-256 or Authenticode signature checked.
#
#   1. MSVC ARM64 build tools (VS component Microsoft.VisualStudio.Component.VC.Tools.ARM64)
#   2. Rust targets x86_64-pc-windows-msvc and aarch64-pc-windows-msvc
#   3. eSpeak NG 1.52.0 (test-only: synthesised speech for the transcription tests; never shipped)
#   4. tauri-driver, and Microsoft Edge WebDriver of exactly the installed WebView2 version
#      (C:\Users\Public\rs\tools, readable by the desktop test user)
#   5. checks: FFmpeg for both architectures in -FfmpegRoot (cross-built on Linux with
#      scripts/build-ffmpeg-windows.sh, ADR-0007), and `npm ci` in apps/desktop
param([string]$FfmpegRoot = 'C:\work\ffmpeg')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
function Step([string]$m) { Write-Host "== $m" }
function Native([string]$what, [scriptblock]$cmd) {
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  try { & $cmd 2>&1 | ForEach-Object { "  $_" } } finally { $ErrorActionPreference = $old }
  if ($LASTEXITCODE) { throw "$what failed (exit $LASTEXITCODE)" }
}

Step 'MSVC ARM64 build tools'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$arm = & $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.ARM64 -property installationPath
if (-not $arm) {
  $setup = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\setup.exe"
  $p = Start-Process -FilePath $setup -Wait -PassThru -ArgumentList 'modify', '--installPath', 'C:\BuildTools',
    '--add', 'Microsoft.VisualStudio.Component.VC.Tools.ARM64', '--quiet', '--norestart', '--nocache'
  if ($p.ExitCode -ne 0) { throw "VS installer modify exit $($p.ExitCode)" }
}
Write-Host "  ARM64 tools: $(& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.ARM64 -property installationPath)"

Step 'Rust targets'
Native 'rustup target add' { rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc }

Step 'eSpeak NG 1.52.0 (tests only)'
if (-not (Test-Path 'C:\Program Files\eSpeak NG\espeak-ng.exe')) {
  $msi = Join-Path $env:TEMP 'espeak-ng-1.52.0.msi'
  Invoke-WebRequest -UseBasicParsing -OutFile $msi -Uri 'https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi'
  # the release MSI is not Authenticode-signed: the pinned hash is the check
  $h = (Get-FileHash $msi -Algorithm SHA256).Hash
  if ($h -ne '7F673C709EA5DD579D3B5EBB98688CC575328A6AB7438D2BC405B88CEDAEAFB9') { throw "eSpeak NG MSI hash $h does not match the pin" }
  $p = Start-Process msiexec.exe -ArgumentList '/i', $msi, '/qn', '/norestart' -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "msiexec exit $($p.ExitCode)" }
  Remove-Item $msi
}
Write-Host "  $(& 'C:\Program Files\eSpeak NG\espeak-ng.exe' --version)"

Step 'tauri-driver and Edge WebDriver'
$tools = 'C:\Users\Public\rs\tools'
New-Item -ItemType Directory -Force $tools | Out-Null
$cargoBin = Join-Path $(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }) 'bin'
if (-not (Test-Path "$cargoBin\tauri-driver.exe")) { Native 'cargo install tauri-driver' { cargo install tauri-driver --locked } }
Copy-Item "$cargoBin\tauri-driver.exe" $tools -Force
$wv = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}').pv
$drv = Join-Path $tools "edgedriver-$wv\msedgedriver.exe"
if (-not (Test-Path $drv)) {
  $zip = Join-Path $tools "edgedriver_win64_$wv.zip"
  Invoke-WebRequest -UseBasicParsing -OutFile $zip -Uri "https://msedgedriver.microsoft.com/$wv/edgedriver_win64.zip"
  Expand-Archive $zip (Join-Path $tools "edgedriver-$wv") -Force
  $sig = Get-AuthenticodeSignature $drv
  if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
    Remove-Item -Recurse -Force (Join-Path $tools "edgedriver-$wv")
    throw "msedgedriver signature: $($sig.Status) $($sig.SignerCertificate.Subject)"
  }
}
Write-Host "  WebView2 $wv; MSEDGEDRIVER=$drv; TAURI_DRIVER=$tools\tauri-driver.exe"

Step 'FFmpeg builds and the frontend'
foreach ($a in 'x86_64', 'aarch64') {
  $lib = Join-Path $FfmpegRoot "$a\lib\avcodec.lib"
  if (Test-Path $lib) { Write-Host "  FFmpeg $a ok" }
  else { Write-Host "  FFmpeg $a MISSING: unpack scripts/build-ffmpeg-windows.sh output to $FfmpegRoot\$a" }
}
Push-Location (Join-Path $root 'apps\desktop')
try { Native 'npm ci' { npm ci --no-audit --no-fund } } finally { Pop-Location }
Write-Host 'done. Build environment: . .\scripts\windows\env.ps1 -Arch x86_64|aarch64'
