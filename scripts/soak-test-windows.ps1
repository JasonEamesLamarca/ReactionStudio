# Long-run (soak) test of a live recording on Windows (the counterpart of scripts/soak-test.sh):
# records with the barcode test camera and the test microphone for -Duration seconds while sampling
# the recorder's memory (working set), CPU and free disk, then renders the session and checks A/V
# sync. Simulated devices only (spec §20: not a hardware result). Non-destructive: it writes only
# inside its own new -Out folder.
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts\soak-test-windows.ps1 -Cli path\reactionstudio.exe
#          [-Out DIR] [-Duration S] [-Interval S] [-Warmup S] [-Source VIDEO] [-SyncCheck path\rs-sync-check.exe]
#   -Duration  recording length (default 7200); -Interval seconds between samples (default 10);
#   -Warmup    the memory baseline is the working set at this time (default 300)
#   -Source    the video to react to (default: a barcode fixture made with rs-fixture.exe next to the CLI)
# Writes soak.md and samples.csv (t,rss_mib,cpu_pct,free_disk_mib) into -Out; exit 1 when any
# check fails. Lab jobs stop after an hour: start it detached (Start-Process) and poll soak.md.
param(
  [string]$Cli = '',
  [string]$Out = ('rs-soak-' + (Get-Date -Format 'yyyyMMdd-HHmmss')),
  [double]$Duration = 7200,
  [double]$Interval = 10,
  [double]$Warmup = 300,
  [string]$Source = '',
  [string]$SyncCheck = ''
)
$ErrorActionPreference = 'Continue'
$MaxGrowthMiB = 64

if (-not $Cli) { $c = Get-Command reactionstudio.exe -ErrorAction SilentlyContinue; if ($c) { $Cli = $c.Source } }
if (-not $Cli -or -not (Test-Path $Cli)) { Write-Host 'reactionstudio.exe not found: pass -Cli'; exit 2 }
$Cli = (Resolve-Path $Cli).Path
$binDir = Split-Path $Cli
if (-not $SyncCheck) { $near = Join-Path $binDir 'rs-sync-check.exe'; if (Test-Path $near) { $SyncCheck = $near } }
if ((Test-Path $Out) -and (Get-ChildItem $Out -Force | Select-Object -First 1)) {
  Write-Host "$Out exists and is not empty: choose another -Out"; exit 2
}
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$report = Join-Path $Out 'soak.md'
$csv = Join-Path $Out 'samples.csv'
$script:failed = $false
$inv = [Globalization.CultureInfo]::InvariantCulture

function Result([string]$status, [string]$check, [string]$detail) {
  Add-Content -Encoding UTF8 $report "| $status | $check | $detail |"
  Write-Host ('{0,-13} {1}: {2}' -f $status, $check, $detail)
  if ($status -eq 'FAIL') { $script:failed = $true }
}
function Quote([string[]]$a) { $a | ForEach-Object { if ($_ -match '\s') { "`"$_`"" } else { $_ } } }
function Invoke-Cli([string]$name, [string[]]$cliArgs) {
  $o = Join-Path $Out "$name.json"; $e = Join-Path $Out "$name.err"
  $p = Start-Process -FilePath $Cli -ArgumentList (Quote (@('--json') + $cliArgs)) -NoNewWindow -Wait -PassThru `
    -RedirectStandardOutput $o -RedirectStandardError $e
  $p.ExitCode
}
function Read-Json([string]$name) { Get-Content -Raw (Join-Path $Out "$name.json") | ConvertFrom-Json }
function F([double]$v, [int]$digits = 1) { [Math]::Round($v, $digits).ToString($inv) }

$os = Get-CimInstance Win32_OperatingSystem
$cs = Get-CimInstance Win32_ComputerSystem
@(
  '# ReactionStudio soak test (Windows)', '',
  "- Date: $(Get-Date -Format o)",
  "- Host: $($os.Caption) $($os.Version), $env:PROCESSOR_ARCHITECTURE, $($cs.NumberOfLogicalProcessors) CPUs, $(F ($cs.TotalPhysicalMemory / 1GB)) GiB RAM",
  "- CLI: $Cli",
  "- Duration: $Duration s, a sample every $Interval s, memory baseline at $Warmup s",
  '- Devices: barcode test camera and test microphone (simulated: not a hardware result, spec §20)',
  '', '| Result | Check | Detail |', '|---|---|---|'
) | Set-Content -Encoding UTF8 $report

if (-not $Source) {
  $fixture = Join-Path $binDir 'rs-fixture.exe'
  $Source = Join-Path $Out 'source.mp4'
  $p = Start-Process -FilePath $fixture -ArgumentList (Quote @($Source, [string]([int]$Duration + 30))) -NoNewWindow -Wait -PassThru `
    -RedirectStandardOutput (Join-Path $Out 'fixture.log') -RedirectStandardError (Join-Path $Out 'fixture.err')
  if ($p.ExitCode -ne 0) { Result 'FAIL' 'source video' 'rs-fixture failed (fixture.err)'; exit 1 }
}
$proj = Join-Path $Out 'project'
if ((Invoke-Cli 'create' @('project', 'create', $proj, '--source', $Source, '--name', 'Soak')) -ne 0) {
  Result 'FAIL' 'project' 'project create failed (create.err)'; exit 1
}

# record in the background and sample the recorder
't,rss_mib,cpu_pct,free_disk_mib' | Set-Content -Encoding ASCII $csv
# two 3 s pauses of the video (at 50 % and 90 %), so rs-sync-check has play and freeze segments
$ns = { param([double]$x) [int64]($x * 1e9) }
$ev = @(@{ t = 0; ev = @{ Play = @{ src = 0 } } })
foreach ($f in 0.5, 0.9) {
  $p = $Duration * $f
  $ev += @{ t = (& $ns $p); ev = @{ Pause = @{ src = (& $ns $p) } } }
  $ev += @{ t = (& $ns ($p + 3)); ev = @{ Play = @{ src = (& $ns $p) } } }
}
$events = Join-Path $Out 'events.json'
ConvertTo-Json -Depth 6 -Compress @{ end = (& $ns $Duration); events = $ev } | Set-Content -Encoding ASCII $events
$env:RS_TEST_DEVICES = '1'
$rec = Start-Process -FilePath $Cli -PassThru -NoNewWindow `
  -ArgumentList (Quote @('--json', 'session', 'record', $proj, '--live', '--camera', 'test-barcode', '--mic', 'test', '--script', $events, '--duration', $Duration.ToString($inv))) `
  -RedirectStandardOutput (Join-Path $Out 'record.json') -RedirectStandardError (Join-Path $Out 'record.err')
$null = $rec.Handle  # keeps the exit code readable after the process ends
$drive = (Get-Item $Out).PSDrive.Name
$t0 = Get-Date
$prevCpu = $null; $prevT = $null
$rows = New-Object System.Collections.Generic.List[object]
while (-not $rec.HasExited) {
  try {
    $rec.Refresh()
    $now = Get-Date
    $t = ($now - $t0).TotalSeconds
    $ws = $rec.WorkingSet64 / 1MB
    $cpuTotal = $rec.TotalProcessorTime.TotalSeconds
    $cpu = 0.0
    if ($null -ne $prevCpu) { $cpu = 100 * ($cpuTotal - $prevCpu) / [Math]::Max($t - $prevT, 1e-6) }
    $free = [int64]((Get-PSDrive $drive).Free / 1MB)
    "$(F $t),$(F $ws),$(F $cpu),$free" | Add-Content -Encoding ASCII $csv
    $rows.Add([pscustomobject]@{ t = $t; rss = $ws; cpu = $cpu })
    $prevCpu = $cpuTotal; $prevT = $t
  } catch { }
  Start-Sleep -Milliseconds ([int]($Interval * 1000))
}
$rec.WaitForExit()
$recRc = $rec.ExitCode

# memory bounded
if ($rows.Count -lt 2) {
  Result 'FAIL' 'memory bounded' "only $($rows.Count) samples"
} else {
  $after = @($rows | Where-Object { $_.t -ge $Warmup }); if ($after.Count -eq 0) { $after = @($rows[$rows.Count - 1]) }
  $base = $after[0].rss; $peak = ($after | Measure-Object rss -Maximum).Maximum; $grow = $peak - $base
  $msg = "working set $(F $base) MiB at $Warmup s, peak $(F $peak) MiB (+$(F $grow) MiB), $($rows.Count) samples"
  if ($grow -lt $MaxGrowthMiB) { Result 'PASS' 'memory bounded' "$msg < $MaxGrowthMiB" } else { Result 'FAIL' 'memory bounded' "$msg >= $MaxGrowthMiB" }
  Result 'INFO' 'peak CPU' "$(F ($rows | Measure-Object cpu -Maximum).Maximum) % of one core (recorder process)"
}

# frames
$recS = 0.0; $sid = ''
if ($recRc -ne 0) {
  Result 'FAIL' 'recording' "exit $recRc (record.err)"
} else {
  $r = Read-Json 'record'
  $sid = $r.session; $recS = [double]$r.duration_s
  $want = [int][Math]::Floor(30 * $recS)
  $warn = ($r.warnings -join '; ')
  if ($r.camera_frames -ge 0.995 * $want -and $r.dropped_frames -eq 0 -and -not $warn) {
    Result 'PASS' 'frames' "$($r.camera_frames) of $want expected (30 fps x $(F $recS 2) s), 0 dropped, no warnings"
  } else {
    Result 'FAIL' 'frames' "$($r.camera_frames) of $want expected, $($r.dropped_frames) dropped, warnings: $(if ($warn) { $warn } else { 'none' })"
  }
}

# file durations and mic drift
$sdir = Join-Path $proj "sessions\$sid"
$ffprobe = Get-Command ffprobe.exe -ErrorAction SilentlyContinue
if (-not $ffprobe) {
  Result 'NOT EXECUTED' 'sizes' 'no ffprobe on PATH'
} elseif (-not $sid -or -not (Test-Path (Join-Path $sdir 'camera.mkv')) -or -not (Test-Path (Join-Path $sdir 'mic.mkv'))) {
  Result 'FAIL' 'sizes' "session files missing ($sdir)"
} else {
  function Dur([string]$f) { [double]::Parse((& $ffprobe.Source -v error -show_entries format=duration -of csv=p=0 $f), $inv) }
  $camS = Dur (Join-Path $sdir 'camera.mkv'); $micS = Dur (Join-Path $sdir 'mic.mkv')
  if ([Math]::Abs($camS - $recS) -le 0.5 -and [Math]::Abs($micS - $recS) -le 0.5) {
    Result 'PASS' 'sizes' "camera $(F $camS 3) s, mic $(F $micS 3) s for $(F $recS 3) s recorded"
  } else {
    Result 'FAIL' 'sizes' "camera $(F $camS 3) s, mic $(F $micS 3) s for $(F $recS 3) s recorded (limit 0.5 s)"
  }
  Result 'INFO' 'mic drift' "$(F (($micS - $recS) / $recS * 1e6) 0) ppm (mic file duration against the recorded time)"
}

# render and sync
if ((Invoke-Cli 'render' @('render', $proj, '--preset', 'veryfast')) -eq 0) {
  Result 'PASS' 'render' 'exports\combined.mp4 and exports\reaction.mp4'
  if (-not $SyncCheck) {
    Result 'NOT EXECUTED' 'sync' 'rs-sync-check.exe not found (pass -SyncCheck)'
  } else {
    $p = Start-Process -FilePath $SyncCheck -NoNewWindow -Wait -PassThru `
      -ArgumentList (Quote @($sdir, (Join-Path $proj 'exports\combined.mp4'), (Join-Path $proj 'exports\reaction.mp4'))) `
      -RedirectStandardOutput (Join-Path $Out 'sync.json') -RedirectStandardError (Join-Path $Out 'sync.err')
    if ($p.ExitCode -eq 0) { Result 'PASS' 'sync' 'rs-sync-check (sync.json)' } else { Result 'FAIL' 'sync' 'rs-sync-check failed (sync.json, sync.err)' }
  }
} else {
  Result 'FAIL' 'render' 'render failed (render.err)'
  Result 'NOT EXECUTED' 'sync' 'no render'
}

Write-Host "report: $report"
if ($script:failed) { exit 1 } else { exit 0 }
