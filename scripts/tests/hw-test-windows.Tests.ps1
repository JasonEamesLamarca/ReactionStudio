# Checks scripts/hw-test-windows.ps1 against a stub `reactionstudio`: a recording whose camera
# failed (warnings, few frames) must be reported as FAIL, not PASS, and the script must exit 1
# (the Windows counterpart of hw-test-script.sh); a render whose automatic encoder is not the first
# usable hardware encoder must be a FAIL too (Plan 4 Task 6). Plain PowerShell 5.1, no Pester.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\tests\hw-test-windows.Tests.ps1
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("rs-hwtest-stub-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory $tmp | Out-Null
try {
  # the stub CLI: canned answers, called as `reactionstudio --json <command> ...`
  Set-Content (Join-Path $tmp 'stub.ps1') @'
$a = @($args | Select-Object -Skip 1)   # drop --json
$dir = $env:STUB_DIR
switch ("$($a[0]) $($a[1])") {
  { $_ -like 'diagnostics*' } { '{"hw_encoders":[{"name":"h264_nvenc","kind":"Nvenc","usable":true,"detail":""},{"name":"h264_amf","kind":"Amf","usable":false,"detail":"no render node"},{"name":"libx264","kind":"Software","usable":true,"detail":""}]}'; exit 0 }
  'devices list' { '{"cameras":[{"id":"Integrated Camera"}],"mics":[{"id":"Microphone Array"}],"warnings":[]}'; exit 0 }
  'project create' { New-Item -ItemType Directory -Force $a[2] | Out-Null; '{}'; exit 0 }
  'session record' { '{"session":"s1","duration_s":20.0,"live":true,"camera_frames":31,"dropped_frames":0,"warnings":["camera: unplugged"]}'; exit 0 }
  'media inspect' {
    if ($a[2] -like '*c.mp4') { '{"streams":[{"kind":"video","default":true},{"kind":"audio","default":true},{"kind":"audio","default":false},{"kind":"audio","default":false}]}' }
    else { '{"streams":[{"kind":"video","default":true},{"kind":"audio","default":true}]}' }
    exit 0
  }
  default {
    if ($a[0] -eq 'render') { ConvertTo-Json -Compress @{ session = 's1'; reaction = "$dir\r.mp4"; combined = "$dir\c.mp4"; subtitles = $false; encoder = 'libx264' }; exit 0 }
    [Console]::Error.WriteLine("stub: $args"); exit 9
  }
}
'@
  Set-Content (Join-Path $tmp 'reactionstudio.cmd') "@powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"%~dp0stub.ps1`" %*"
  Set-Content (Join-Path $tmp 'source.mp4') ''
  $env:STUB_DIR = $tmp
  $out = Join-Path $tmp 'out'
  & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $here '..\hw-test-windows.ps1') `
    -Cli (Join-Path $tmp 'reactionstudio.cmd') -Duration 20 -Source (Join-Path $tmp 'source.mp4') -Out $out
  $rc = $LASTEXITCODE
  $report = Join-Path $out 'report.md'
  if (-not (Test-Path $report)) { Write-Host 'FAIL: no report.md'; exit 1 }
  if (-not (Select-String -Path $report -SimpleMatch -Quiet '| FAIL | live recording |')) {
    Write-Host 'FAIL: camera failure not reported as FAIL'; Get-Content $report; exit 1
  }
  if ($rc -eq 0) { Write-Host 'FAIL: exit status 0 with a failed check'; exit 1 }
  if (-not (Select-String -Path $report -SimpleMatch -Quiet '| FAIL | encoder auto |')) {
    Write-Host 'FAIL: libx264 with nvenc usable not reported as FAIL'; Get-Content $report; exit 1
  }
  if (-not (Select-String -Path $report -Quiet 'hardware encoders \|.*usable: h264_nvenc')) {
    Write-Host 'FAIL: hardware encoders not reported'; Get-Content $report; exit 1
  }
  if (-not (Select-String -Path $report -SimpleMatch -Quiet '| PASS | combined audio | 3 tracks, track 1 default')) {
    Write-Host 'FAIL: mixed track first and default not accepted'; Get-Content $report; exit 1
  }
  Write-Host "PASS: failed capture reported as FAIL (exit $rc)"
  exit 0
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
