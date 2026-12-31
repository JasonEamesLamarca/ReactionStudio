# Build the Windows packages of ReactionStudio:
#   ReactionStudio_<version>_<arch>-setup.exe   (NSIS, installs for the current user, no administrator)
#   ReactionStudio_<version>_<arch>-portable.zip
# and check them: every DLL an .exe or .dll imports is in the package or is part of Windows, every
# PE has the machine type of -Arch, and nothing is loaded from the FFmpeg build folder or PATH.
#
# Usage (lab VM, from the repository root):
#   .\scripts\package-windows.ps1 -Arch x64|arm64 [-FfmpegRoot C:\work\ffmpeg]
#   .\scripts\package-windows.ps1 -Arch x64 -CheckOnly <folder>   # only the package check
param(
  [ValidateSet('x64', 'arm64')][string]$Arch = 'x64',
  [string]$FfmpegRoot = 'C:\work\ffmpeg',
  [string]$CheckOnly
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$rustArch = @{ x64 = 'x86_64'; arm64 = 'aarch64' }[$Arch]
$target = "$rustArch-pc-windows-msvc"
$machine = @{ x64 = '8664 machine (x64)'; arm64 = 'AA64 machine (ARM64)' }[$Arch]

function Find-Dumpbin {
  $d = Get-ChildItem 'C:\BuildTools\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe', `
    "${env:ProgramFiles}\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" `
    -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $d) { throw 'dumpbin.exe not found (Visual Studio Build Tools)' }
  $d.FullName
}

# The Visual C++ runtime is not part of Windows, even where an installer put it in System32.
$notWindows = '^(vcruntime|msvcp|concrt|vccorlib|ucrtbased|libc\+\+|libunwind|av[a-z]+-|sw[a-z]+-|libx264)'

# Problems with the package in $dir (empty when it is right).
function Test-Package([string]$dir) {
  $dumpbin = Find-Dumpbin
  $local = @(Get-ChildItem $dir -Recurse -Filter *.dll | ForEach-Object { $_.Name.ToLowerInvariant() })
  $problems = @()
  $pes = @(Get-ChildItem $dir -Recurse -Include *.exe, *.dll)
  if ($pes.Count -eq 0) { return @("no .exe or .dll in $dir") }
  foreach ($pe in $pes) {
    $m = (& $dumpbin /nologo /headers $pe.FullName | Select-String 'machine \(' | Select-Object -First 1)
    if (-not $m -or -not $m.Line.Contains($machine)) { $problems += "$($pe.Name): machine '$($m.Line.Trim())', want '$machine'" }
    $deps = & $dumpbin /nologo /dependents $pe.FullName | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '^\S+\.dll$' }
    foreach ($d in $deps) {
      $l = $d.ToLowerInvariant()
      if ($local -contains $l) { continue }
      if ($l -match '^(api|ext)-ms-win-') { continue }                       # API sets
      if ($l -notmatch $notWindows -and (Test-Path (Join-Path $env:windir "System32\$d"))) { continue }
      $problems += "$($pe.Name) needs $d, which is neither in the package nor part of Windows"
    }
  }
  $problems
}

function Assert-Package([string]$dir) {
  $p = @(Test-Package $dir)
  if ($p.Count) { $p | ForEach-Object { Write-Host "  FAIL $_" }; throw "package check failed for $dir ($($p.Count) problems)" }
  Write-Host "package check OK: $dir"
}

# Run a native tool: its stderr is progress, not an error (Windows PowerShell 5.1 would stop on it
# under ErrorActionPreference=Stop); only its exit code counts.
function Invoke-Native([string]$what, [scriptblock]$cmd) {
  $old = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  try { & $cmd 2>&1 | ForEach-Object { "$_" } } finally { $ErrorActionPreference = $old }
  if ($LASTEXITCODE) { throw "$what failed (exit code $LASTEXITCODE)" }
}

if ($CheckOnly) { Assert-Package $CheckOnly; exit 0 }

$pkgArch = $Arch   # env.ps1 has its own $Arch parameter, which dot-sourcing would overwrite here
. (Join-Path $PSScriptRoot 'windows\env.ps1') -Arch $rustArch -FfmpegRoot $FfmpegRoot
$Arch = $pkgArch
$ff = Join-Path $FfmpegRoot $rustArch
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$release = Join-Path $targetDir "$target\release"
$version = (Get-Content (Join-Path $root 'apps\desktop\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version

Push-Location $root
try {
  Invoke-Native 'cargo build rs-cli' { cargo build --release -p rs-cli --target $target }

  # Files shipped next to reactionstudio-app.exe: FFmpeg + x264 DLLs (with llvm-mingw's libc++
  # and libunwind), the CLI, the licence and the FFmpeg/x264 source record (GPL).
  $extra = Join-Path $targetDir "package-windows\$Arch\extra"
  if (Test-Path $extra) { Remove-Item -Recurse -Force $extra }
  New-Item -ItemType Directory -Force $extra | Out-Null
  Copy-Item (Join-Path $ff 'bin\*.dll') $extra
  Copy-Item (Join-Path $release 'reactionstudio.exe') $extra
  Copy-Item (Join-Path $root 'LICENSE') $extra
  Copy-Item (Join-Path $ff 'ffmpeg-x264-sources.txt') $extra
  Copy-Item (Join-Path $root 'docs\third-party.md') (Join-Path $extra 'THIRD-PARTY.md')
  $overlay = Join-Path $targetDir "package-windows\$Arch\tauri.package.json"
  @{ bundle = @{ resources = @{ ($extra.Replace('\', '/') + '/') = '' } } } | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 $overlay

  Push-Location (Join-Path $root 'apps\desktop')
  try {
    Invoke-Native 'tauri build' { npx tauri build --target $target --bundles nsis -c $overlay }
  } finally { Pop-Location }

  $out = Join-Path $targetDir "package-windows\$Arch"
  $setupBuilt = Get-ChildItem (Join-Path $release 'bundle\nsis') -Filter "*_${version}_*-setup.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1
  if (-not $setupBuilt) { $setupBuilt = Get-ChildItem (Join-Path $release 'bundle\nsis') -Filter '*-setup.exe' | Sort-Object LastWriteTime | Select-Object -Last 1 }
  $setup = Join-Path $out "ReactionStudio_${version}_$Arch-setup.exe"
  Copy-Item $setupBuilt.FullName $setup -Force

  # Portable: the same files the installer puts in its folder.
  $portable = Join-Path $out 'ReactionStudio'
  if (Test-Path $portable) { Remove-Item -Recurse -Force $portable }
  New-Item -ItemType Directory -Force $portable | Out-Null
  Copy-Item (Join-Path $release 'reactionstudio-app.exe') $portable
  Copy-Item (Join-Path $extra '*') $portable
  Assert-Package $portable
  $zip = Join-Path $out "ReactionStudio_${version}_$Arch-portable.zip"
  if (Test-Path $zip) { Remove-Item -Force $zip }
  Compress-Archive -Path $portable -DestinationPath $zip

  foreach ($f in $setup, $zip) {
    $i = Get-Item $f
    $sha = [Security.Cryptography.SHA256]::Create()
    $st = [IO.File]::OpenRead($f)
    try { $hex = -join ($sha.ComputeHash($st) | ForEach-Object { $_.ToString('x2') }) } finally { $st.Dispose() }
    Write-Host ("{0}  {1} bytes" -f $i.Name, $i.Length)
    Write-Host "  sha256 $hex"
  }
} finally { Pop-Location }
