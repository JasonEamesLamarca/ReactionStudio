# Hardware test of the Windows build, CLI part (docs/testing/hardware-test-jasonyoga.md, step 3).
#
# Runs from the portable ZIP: no installation and no administrator rights needed. Non-destructive:
# it writes only inside its own new report folder and never deletes anything. Each check is PASS,
# FAIL or NOT EXECUTED in report.md; the JSON outputs sit next to it. Exit status 1 on any FAIL.
#
# Usage (PowerShell, from the unpacked portable folder or anywhere):
#   powershell -ExecutionPolicy Bypass -File hw-test-windows.ps1 -Source C:\path\video.mp4
#     [-Out DIR] [-Duration S] [-Camera ID] [-Mic ID] [-Cli path\reactionstudio.exe] [-TestDevices]
#   -Source        the video to react to (any MP4; without it, one is made with ffmpeg if ffmpeg is
#                  on PATH)
#   -TestDevices   the test-pattern camera and the software test microphone (lab check of the
#                  script itself; proves nothing about hardware)
#   -Cli           default: reactionstudio.exe next to this script, then on PATH
param(
  [string]$Out = ('rs-hwtest-' + (Get-Date -Format 'yyyyMMdd-HHmmss')),
  [int]$Duration = 60,
  [string]$Camera = '',
  [string]$Mic = '',
  [string]$Source = '',
  [string]$Cli = '',
  [switch]$TestDevices
)
$ErrorActionPreference = 'Continue'

if (-not $Cli) {
  $near = Join-Path $PSScriptRoot 'reactionstudio.exe'
  if (Test-Path $near) { $Cli = $near }
  else { $c = Get-Command reactionstudio.exe -ErrorAction SilentlyContinue; if ($c) { $Cli = $c.Source } }
}
if (-not $Cli -or -not (Test-Path $Cli)) { Write-Host 'reactionstudio.exe not found: run from the portable folder or pass -Cli'; exit 2 }
if ((Test-Path $Out) -and (Get-ChildItem $Out -Force | Select-Object -First 1)) {
  Write-Host "$Out exists and is not empty: choose another -Out"; exit 2
}
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$report = Join-Path $Out 'report.md'
$script:failed = $false

function Result([string]$status, [string]$check, [string]$detail) {
  Add-Content -Encoding UTF8 $report "| $status | $check | $detail |"
  Write-Host ('{0,-13} {1}: {2}' -f $status, $check, $detail)
  if ($status -eq 'FAIL') { $script:failed = $true }
}
# Run the CLI with --json; stdout to <name>.json, stderr to <name>.err; returns the exit code.
function Invoke-Cli([string]$name, [string[]]$cliArgs) {
  $o = Join-Path $Out "$name.json"; $e = Join-Path $Out "$name.err"
  $p = Start-Process -FilePath $Cli -ArgumentList (@('--json') + ($cliArgs | ForEach-Object { if ($_ -match '\s') { "`"$_`"" } else { $_ } })) `
    -NoNewWindow -Wait -PassThru -RedirectStandardOutput $o -RedirectStandardError $e
  $p.ExitCode
}
function Read-Json([string]$name) { Get-Content -Raw (Join-Path $Out "$name.json") | ConvertFrom-Json }

$os = Get-CimInstance Win32_OperatingSystem
@(
  '# ReactionStudio hardware test (CLI, Windows)', '',
  "- Date: $(Get-Date -Format o)",
  "- Host: $env:COMPUTERNAME, $($os.Caption) $($os.Version), $env:PROCESSOR_ARCHITECTURE",
  "- CLI: $Cli",
  "- Test devices: $(if ($TestDevices) { 'yes (script check only, not a hardware result)' } else { 'no' })",
  '', '| Result | Check | Detail |', '|---|---|---|'
) | Set-Content -Encoding UTF8 $report

# 1. diagnostics, with the video encoders the build can use here
$firstHw = 'libx264'
$rc = Invoke-Cli 'diagnostics' @('diagnostics')
if ($rc -eq 0) {
  Result 'PASS' 'diagnostics' 'diagnostics.json'
  $encs = @((Read-Json 'diagnostics').hw_encoders)
  $usable = @($encs | Where-Object { $_ -and $_.usable } | ForEach-Object { $_.name })
  $unusable = @($encs | Where-Object { $_ -and -not $_.usable } | ForEach-Object { "$($_.name) ($($_.detail))" })
  $hw = @($encs | Where-Object { $_ -and $_.usable -and $_.kind -ne 'Software' } | Select-Object -First 1)
  if ($hw.Count -gt 0) { $firstHw = $hw[0].name }
  Result 'INFO' 'hardware encoders' ("usable: {0}; not usable: {1}" -f $(if ($usable) { $usable -join ', ' } else { 'none' }), $(if ($unusable) { $unusable -join ', ' } else { 'none' }))
} else { Result 'FAIL' 'diagnostics' "exit $rc (diagnostics.err)" }

# 2. devices
$rc = Invoke-Cli 'devices' @('devices', 'list')
if ($rc -eq 0) {
  $dev = Read-Json 'devices'
  $ncam = @($dev.cameras).Count; $nmic = @($dev.mics).Count
  if ($TestDevices) {
    if (-not $Camera) { $Camera = 'test' }
    if (-not $Mic) { $Mic = 'test' }
    Result 'PASS' 'devices' "$ncam camera(s), $nmic microphone(s); test camera and test microphone used"
  } elseif ($ncam -ge 1 -and $nmic -ge 1) {
    Result 'PASS' 'devices' "$ncam camera(s), $nmic microphone(s)"
  } else {
    Result 'FAIL' 'devices' "$ncam camera(s), $nmic microphone(s): need at least one of each (camera/microphone privacy settings?)"
  }
} else { Result 'FAIL' 'devices' "exit $rc (devices.err)" }

# 3. source video
if (-not $Source) {
  $ff = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue
  if ($ff) {
    $Source = Join-Path $Out 'source.mp4'
    & $ff.Source -nostdin -loglevel error -f lavfi -i 'testsrc2=size=1280x720:rate=30' -f lavfi `
      -i 'sine=frequency=440:sample_rate=48000' -t 120 -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest $Source 2> (Join-Path $Out 'source.err')
    if ($LASTEXITCODE -eq 0) { Result 'PASS' 'source video' '120 s test video made with ffmpeg' }
    else { Result 'FAIL' 'source video' 'ffmpeg failed (source.err)'; $Source = '' }
  } else {
    Result 'FAIL' 'source video' 'no -Source given and no ffmpeg to make one (record a short clip with the Camera app and pass it)'
  }
} elseif (Test-Path $Source) { Result 'PASS' 'source video' $Source }
else { Result 'FAIL' 'source video' "$Source not found"; $Source = '' }

# 4. project, 5. live recording, 6. render, 7. outputs
$project = Join-Path $Out 'project'
if ($Source) {
  $rc = Invoke-Cli 'project' @('project', 'create', $project, '--source', $Source, '--name', 'hw-test')
  if ($rc -ne 0) { Result 'FAIL' 'project create' "exit $rc (project.err)" }
}
if ($Source -and $rc -eq 0) {
  Result 'PASS' 'project create' $project
  $recArgs = @('session', 'record', $project, '--live', '--duration', "$Duration")
  if ($Camera) { $recArgs += @('--camera', $Camera) }
  if ($Mic) { $recArgs += @('--mic', $Mic) }
  $rc = Invoke-Cli 'record' $recArgs
  if ($rc -eq 0) {
    $rec = Read-Json 'record'
    $summary = '{0:N1} s, {1} frames, {2} dropped' -f $rec.duration_s, $rec.camera_frames, $rec.dropped_frames
    $sdir = Join-Path $project "sessions\$($rec.session)"
    $warnings = @($rec.warnings) -join '; '
    if ($warnings) { Result 'FAIL' 'live recording' "$summary; capture failed: $warnings" }
    elseif (-not (Test-Path (Join-Path $sdir 'session.json'))) { Result 'FAIL' 'live recording' "$summary; no session.json" }
    else {
      Copy-Item (Join-Path $sdir 'session.json') $Out
      Copy-Item (Join-Path $sdir 'journal.jsonl') $Out -ErrorAction SilentlyContinue
      # frames expected from the recorded time and the camera's rate; device start lags after
      # SessionStart (the first journal entry)
      $meta = Get-Content -Raw (Join-Path $sdir 'session.json') | ConvertFrom-Json
      $first = (Get-Content (Join-Path $sdir 'journal.jsonl') -TotalCount 1 | ConvertFrom-Json).t
      $want = $rec.duration_s * $meta.camera[2] / $meta.camera[3]
      $lag = 'camera started {0:N2} s, mic {1:N2} s after SessionStart' -f (($meta.camera_start - $first) / 1e9), (($meta.mic_start - $first) / 1e9)
      $detail = '{0}; {1} of ~{2:N0} frames expected; {3}' -f $summary, $rec.camera_frames, $want, $lag
      if ($rec.camera_frames -ge 0.9 * $want -and $rec.dropped_frames -eq 0) { Result 'PASS' 'live recording' $detail }
      else { Result 'FAIL' 'live recording' $detail }
    }
    $t0 = Get-Date
    $rc = Invoke-Cli 'render' @('render', $project, '--encoder', 'auto')
    if ($rc -eq 0) {
      Result 'PASS' 'render' ('{0:N0} s' -f ((Get-Date) - $t0).TotalSeconds)
      $r = Read-Json 'render'
      # the automatic choice is the first usable hardware encoder (libx264 when there is none)
      $rw = (@($r.warnings) | Where-Object { $_ }) -join '; '
      $rwText = $(if ($rw) { "; warnings: $rw" } else { '' })
      if ($r.encoder -eq $firstHw) { Result 'PASS' 'encoder auto' "$($r.encoder)$rwText" }
      else { Result 'FAIL' 'encoder auto' "used $(if ($r.encoder) { $r.encoder } else { 'none reported' }), expected $firstHw$rwText" }
      Invoke-Cli 'combined' @('media', 'inspect', $r.combined) | Out-Null
      Invoke-Cli 'reaction' @('media', 'inspect', $r.reaction) | Out-Null
      $flags = @((Read-Json 'combined').streams | Where-Object { $_.kind -eq 'audio' } | ForEach-Object { [bool]$_.default })
      if (($flags -join ',') -eq 'False,False,True') { Result 'PASS' 'combined audio' '3 tracks, track 3 default' }
      else { Result 'FAIL' 'combined audio' "audio default flags [$($flags -join ', ')] (want [False, False, True])" }
      $kinds = @((Read-Json 'reaction').streams | ForEach-Object { $_.kind } | Sort-Object)
      if ($kinds -contains 'audio' -and $kinds -contains 'video') { Result 'PASS' 'reaction streams' ($kinds -join ', ') }
      else { Result 'FAIL' 'reaction streams' ($kinds -join ', ') }
      if (Get-Command ffprobe.exe -ErrorAction SilentlyContinue) {
        $ok = $true
        foreach ($f in $r.combined, $r.reaction) {
          & ffprobe.exe -v error -show_format -show_streams -of json $f > (Join-Path $Out ("ffprobe-" + (Split-Path $f -Leaf) + '.json')) 2>&1
          if ($LASTEXITCODE -ne 0) { $ok = $false }
        }
        if ($ok) { Result 'PASS' 'ffprobe' 'ffprobe-*.json' } else { Result 'FAIL' 'ffprobe' 'ffprobe could not read an output (ffprobe-*.json)' }
      } else { Result 'NOT EXECUTED' 'ffprobe' 'ffprobe not installed; media inspect outputs kept' }
    } else { Result 'FAIL' 'render' "exit $rc (render.err)" }
  } else { Result 'FAIL' 'live recording' "exit $rc (record.err)" }
}

Result 'NOT EXECUTED' 'A/V sync' 'manual clap test in the app (hardware-test-jasonyoga.md, step 6)'
Write-Host ''
Write-Host "report: $report"
if ($script:failed) { exit 1 }
exit 0
