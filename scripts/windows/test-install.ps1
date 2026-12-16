# Lab check of the Windows packages as a standard (non-administrator) user, run as an administrator
# in the lab VM. For the local test user `rstest` (created if missing; its password is a random
# throwaway, reset on every run and never shown), it:
#   1. installs ReactionStudio_<v>_<arch>-setup.exe silently (a per-user installer needs no elevation;
#      one that asked for it would fail here, because a standard user cannot elevate),
#   2. runs the installed `reactionstudio --json diagnostics` with PATH=C:\Windows\System32 only,
#   3. does the same with the portable ZIP's copy,
#   4. uninstalls silently and checks the install folder is gone.
# Prints PASS/FAIL per step and exits 1 on any FAIL. Results: <Work>\result-*.json.
#
# Usage: .\scripts\windows\test-install.ps1 -Setup <setup.exe> -Zip <portable.zip>
param(
  [Parameter(Mandatory)][string]$Setup,
  [Parameter(Mandatory)][string]$Zip,
  [string]$User = 'rstest',
  [string]$Work = 'C:\Users\Public\rs\install-test'
)
$ErrorActionPreference = 'Stop'
$fails = 0
function Result([string]$status, [string]$step, [string]$detail) {
  Write-Host "$status $step $detail"
  if ($status -eq 'FAIL') { $script:fails++ }
}

# The installer must not ask for elevation: its manifest says asInvoker.
$manifest = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Setup))
if ($manifest -match 'requestedExecutionLevel\s+level="(\w+)"') {
  $lvl = $Matches[1]
  Result $(if ($lvl -eq 'asInvoker') { 'PASS' } else { 'FAIL' }) 'manifest' "requestedExecutionLevel=$lvl"
} else { Result 'FAIL' 'manifest' 'no requestedExecutionLevel found' }

# A fresh throwaway password, never printed or stored.
$bytes = New-Object byte[] 24
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$pw = ConvertTo-SecureString ('Rs!' + [Convert]::ToBase64String($bytes)) -AsPlainText -Force
if (Get-LocalUser -Name $User -ErrorAction SilentlyContinue) { Set-LocalUser -Name $User -Password $pw }
else { New-LocalUser -Name $User -Password $pw -AccountNeverExpires -Description 'ReactionStudio install test (standard user)' | Out-Null }
$admins = Get-LocalGroupMember -SID 'S-1-5-32-544' | Where-Object { $_.Name -match "\\$User$" }
if ($admins) { throw "$User is an administrator; the test needs a standard user" }
Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $User -ErrorAction SilentlyContinue   # Users
$cred = New-Object Management.Automation.PSCredential ("$env:COMPUTERNAME\$User", $pw)

if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Force $Work | Out-Null
Copy-Item $Setup (Join-Path $Work 'setup.exe')
Expand-Archive $Zip (Join-Path $Work 'portable')
$acl = Get-Acl $Work
$acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule($User, 'Modify', 'ContainerInherit,ObjectInherit', 'None', 'Allow')))
Set-Acl $Work $acl

# What rstest runs: everything with a minimal PATH, results to files.
$inner = @'
$ErrorActionPreference = 'Continue'
$w = $args[0]
$env:PATH = 'C:\Windows\System32'
function Diag([string]$exe, [string]$name) {
  if (-not (Test-Path $exe)) { "missing $exe" | Set-Content "$w\result-$name.err"; return }
  & $exe --json diagnostics > "$w\result-$name.json" 2> "$w\result-$name.err"
  "$LASTEXITCODE" | Set-Content "$w\result-$name.rc"
}
$p = Start-Process "$w\setup.exe" -ArgumentList '/S' -Wait -PassThru
"$($p.ExitCode)" | Set-Content "$w\install.rc"
$exe = Get-ChildItem $env:LOCALAPPDATA -Recurse -Filter reactionstudio.exe -ErrorAction SilentlyContinue | Select-Object -First 1
"$($exe.FullName)" | Set-Content "$w\installed.path"
if ($exe) {
  Diag $exe.FullName 'installed'
  (Get-ChildItem $exe.DirectoryName -File).Name | Sort-Object | Set-Content "$w\installed.files"
}
$pexe = Get-ChildItem "$w\portable" -Recurse -Filter reactionstudio.exe | Select-Object -First 1
Diag $pexe.FullName 'portable'
if ($exe) {
  $un = Join-Path $exe.DirectoryName 'uninstall.exe'
  "$(Test-Path $un)" | Set-Content "$w\uninstaller.found"
  if (Test-Path $un) { $u = Start-Process $un -ArgumentList '/S' -Wait -PassThru; "$($u.ExitCode)" | Set-Content "$w\uninstall.rc" }
  Start-Sleep 5   # the NSIS uninstaller finishes from a copy in TEMP
  "$(Test-Path $exe.FullName)" | Set-Content "$w\after-uninstall.exists"
}
'@
Set-Content (Join-Path $Work 'as-user.ps1') $inner
# A one-shot scheduled task as the user (Start-Process -Credential fails with 0xC0000142 from a
# non-interactive session such as SSH).
$task = 'rs-install-test'
Unregister-ScheduledTask -TaskName $task -Confirm:$false -ErrorAction SilentlyContinue
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -WorkingDirectory $Work `
  -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $Work 'as-user.ps1')`" `"$Work`""
Register-ScheduledTask -TaskName $task -Action $action -User "$env:COMPUTERNAME\$User" `
  -Password $cred.GetNetworkCredential().Password -RunLevel Limited | Out-Null
Remove-Variable pw, cred
Start-ScheduledTask -TaskName $task
$deadline = (Get-Date).AddMinutes(10)
do { Start-Sleep 2; $t = Get-ScheduledTask -TaskName $task } while ($t.State -eq 'Running' -or ((Get-Date) -lt $deadline -and $t.State -eq 'Queued'))
$code = (Get-ScheduledTaskInfo -TaskName $task).LastTaskResult
Unregister-ScheduledTask -TaskName $task -Confirm:$false
Result $(if ($code -eq 0) { 'PASS' } else { 'FAIL' }) 'run-as-user' "exit $code"

function Read-Or([string]$f, [string]$d = '') { if (Test-Path (Join-Path $Work $f)) { (Get-Content (Join-Path $Work $f) -Raw).Trim() } else { $d } }
$irc = Read-Or 'install.rc' 'none'
Result $(if ($irc -eq '0') { 'PASS' } else { 'FAIL' }) 'install' "exit $irc, installed at '$(Read-Or 'installed.path')'"
foreach ($n in 'installed', 'portable') {
  $rc = Read-Or "result-$n.rc" 'none'
  $json = Read-Or "result-$n.json"
  $ok = $false; $detail = "exit $rc"
  if ($rc -eq '0' -and $json) {
    $d = $json | ConvertFrom-Json
    $ff = $d.ffmpeg
    $ok = $ff.abi_check -eq 'ok' -and $ff.license -match 'GPL' -and $ff.configuration -match '--enable-libx264' -and $d.encoders.libx264
    $detail = "libavcodec $($ff.libavcodec), licence '$($ff.license)', abi $($ff.abi_check), libx264 $($d.encoders.libx264)"
  } else { $detail += ' ' + (Read-Or "result-$n.err") }
  Result $(if ($ok) { 'PASS' } else { 'FAIL' }) "diagnostics-$n" $detail
}
# the installer puts the same files in its folder as the portable ZIP (plus its uninstaller)
$pdir = (Get-ChildItem (Join-Path $Work 'portable') -Recurse -Filter reactionstudio.exe | Select-Object -First 1).DirectoryName
$want = @((Get-ChildItem $pdir -File).Name | Sort-Object)
$got = @(if (Test-Path (Join-Path $Work 'installed.files')) { Get-Content (Join-Path $Work 'installed.files') | Where-Object { $_ -ne 'uninstall.exe' } })
$diff = @(Compare-Object $want $got | ForEach-Object { "$($_.SideIndicator)$($_.InputObject)" })
Result $(if ($diff.Count -eq 0) { 'PASS' } else { 'FAIL' }) 'installed-files' $(if ($diff.Count) { $diff -join ' ' } else { "$($want.Count) files, same as portable" })
$urc = Read-Or 'uninstall.rc' 'none'; $left = Read-Or 'after-uninstall.exists' 'unknown'
Result $(if ($urc -eq '0' -and $left -eq 'False') { 'PASS' } else { 'FAIL' }) 'uninstall' "exit $urc, exe still there: $left"
if ($fails) { Write-Host "$fails FAIL"; exit 1 }
Write-Host 'all PASS'
