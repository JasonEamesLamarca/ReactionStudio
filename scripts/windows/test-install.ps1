# Check the Windows packages as a standard (non-administrator) user. Run it AS that user (in the
# lab VM: a desktop job, which runs as the autologon standard user; or on a test laptop). It:
#   1. refuses to run for an administrator (the point is that no elevation is needed),
#   2. checks the installer's manifest asks for no elevation (asInvoker),
#   3. installs ReactionStudio_<v>_<arch>-setup.exe silently (/S) for this user,
#   4. runs the installed `reactionstudio --json diagnostics` with PATH=C:\Windows\System32 only,
#   5. checks the installed folder holds the same files as the portable ZIP (plus the uninstaller),
#   6. runs the portable ZIP's copy the same way,
#   7. uninstalls silently and checks the program is gone.
# Prints PASS/FAIL per step and exits 1 on any FAIL. Leaves nothing installed.
#
# Usage: powershell -ExecutionPolicy Bypass -File test-install.ps1 -Setup <setup.exe> -Zip <portable.zip>
param(
  [Parameter(Mandatory)][string]$Setup,
  [Parameter(Mandatory)][string]$Zip,
  [string]$Work = (Join-Path $env:TEMP 'rs-install-test')
)
$ErrorActionPreference = 'Stop'
$fails = 0
function Result([string]$status, [string]$step, [string]$detail) {
  Write-Host "$status $step $detail"
  if ($status -eq 'FAIL') { $script:fails++ }
}

$id = [Security.Principal.WindowsIdentity]::GetCurrent()
$admin = $id.Groups | Where-Object { $_.Value -eq 'S-1-5-32-544' }
if ($admin) { Write-Host "BLOCKED $($id.Name) is in Administrators; run this as a standard user"; exit 1 }
Result 'PASS' 'standard-user' $id.Name

$bytes = [IO.File]::ReadAllBytes($Setup)
if ([Text.Encoding]::ASCII.GetString($bytes) -match 'requestedExecutionLevel\s+level="(\w+)"') {
  $lvl = $Matches[1]
  Result $(if ($lvl -eq 'asInvoker') { 'PASS' } else { 'FAIL' }) 'manifest' "requestedExecutionLevel=$lvl"
} else { Result 'FAIL' 'manifest' 'no requestedExecutionLevel found' }

if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Force $Work | Out-Null
Expand-Archive $Zip (Join-Path $Work 'portable')
$pexe = Get-ChildItem (Join-Path $Work 'portable') -Recurse -Filter reactionstudio.exe | Select-Object -First 1

# `reactionstudio --json diagnostics` with a minimal PATH: our FFmpeg, GPL with x264, ABI ok.
function Test-Diagnostics([string]$exe, [string]$name) {
  $old = $env:PATH
  $env:PATH = 'C:\Windows\System32'
  try {
    $out = & $exe --json diagnostics 2> (Join-Path $Work "$name.err")
    $rc = $LASTEXITCODE
  } finally { $env:PATH = $old }
  if ($rc -ne 0) { Result 'FAIL' "diagnostics-$name" "exit $rc $(Get-Content (Join-Path $Work "$name.err") -Raw)"; return }
  $d = ($out -join "`n") | ConvertFrom-Json
  $ff = $d.ffmpeg
  $ok = $ff.abi_check -eq 'ok' -and $ff.license -match 'GPL' -and $ff.configuration -match '--enable-libx264' -and $d.encoders.libx264
  Result $(if ($ok) { 'PASS' } else { 'FAIL' }) "diagnostics-$name" `
    "libavcodec $($ff.libavcodec), licence '$($ff.license)', abi $($ff.abi_check), libx264 $($d.encoders.libx264)"
}

$p = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
$exe = Get-ChildItem $env:LOCALAPPDATA -Recurse -Filter reactionstudio.exe -ErrorAction SilentlyContinue |
  Where-Object { $_.FullName -notlike "$Work*" } | Select-Object -First 1
Result $(if ($p.ExitCode -eq 0 -and $exe) { 'PASS' } else { 'FAIL' }) 'install' "exit $($p.ExitCode), at '$($exe.DirectoryName)'"
if ($exe) {
  Test-Diagnostics $exe.FullName 'installed'
  $want = @((Get-ChildItem $pexe.DirectoryName -File).Name | Sort-Object)
  $got = @((Get-ChildItem $exe.DirectoryName -File).Name | Where-Object { $_ -ne 'uninstall.exe' } | Sort-Object)
  $diff = @(Compare-Object $want $got | ForEach-Object { "$($_.SideIndicator)$($_.InputObject)" })
  Result $(if ($diff.Count -eq 0) { 'PASS' } else { 'FAIL' }) 'installed-files' `
    $(if ($diff.Count) { $diff -join ' ' } else { "$($want.Count) files, same as the portable ZIP" })
}
Test-Diagnostics $pexe.FullName 'portable'

if ($exe) {
  $un = Join-Path $exe.DirectoryName 'uninstall.exe'
  if (Test-Path $un) {
    $u = Start-Process $un -ArgumentList '/S' -Wait -PassThru
    # the NSIS uninstaller re-runs itself from TEMP and returns at once: wait for the files to go
    $deadline = (Get-Date).AddSeconds(60)
    while ((Test-Path $exe.FullName) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
    $left = Test-Path $exe.FullName
    Result $(if ($u.ExitCode -eq 0 -and -not $left) { 'PASS' } else { 'FAIL' }) 'uninstall' "exit $($u.ExitCode), program still there: $left"
  } else { Result 'FAIL' 'uninstall' "no uninstall.exe in $($exe.DirectoryName)" }
}
Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
if ($fails) { Write-Host "$fails FAIL"; exit 1 }
Write-Host 'all PASS'
