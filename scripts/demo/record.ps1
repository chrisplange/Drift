# Adapted from SolidCraft's examples/demo/record_ui.sh
# (https://github.com/tangency-labs/solidcraft, commit 8601611d), Copyright (c) 2026
# SolidCraft contributors, used under the Apache License, Version 2.0 (see
# THIRD-PARTY-NOTICES.txt and scripts/upstream/SolidCraft-LICENSE-APACHE.txt).
# Changed for Drift: PowerShell on Windows; an isolated Drift started here; gdigrab or ddagrab
# capture of the window's part of the screen; the start time from ffmpeg's progress.

<#
.SYNOPSIS
Record a demo story: a real, isolated Drift plays it while ffmpeg captures the screen.

.DESCRIPTION
  scripts\demo\record.ps1 scripts\demo\stories\room.json
  scripts\demo\record.ps1 scripts\demo\stories\sideboard.json -Open scripts\demo\stories\sideboard.drift `
      -Setup scripts\demo\stories\sideboard-setup.json

Starts its own Drift with the UI control channel on (drift --control PORT), which keeps its
own settings (app ID DriftControl) and, here, its own data folder (LOCALAPPDATA points into
the take's folder), so the person's own Drift, its session and its settings are never
touched. The window is sized to -Width x -Height drawing pixels at the screen's top-left and
kept above other windows; ffmpeg records that part of the screen at 30 fps without the
screen's own pointer (-draw_mouse 0), and story.py plays the story through the control
channel (egui input, never the operating system's). The screen's pointer never moves, so
nothing lands in another program, but the take records the screen: leave the window
uncovered (it stays on top) and the screen awake until it's done.

What it writes, in -Out\<story>\:
  <story>.mp4  the finished video: captions, a drawn pointer and click ripples, idle cut
  <story>.gif  the same, as a palette-optimised GIF for the README
  real-time.mp4  the recording with the overlays, before cutting
  raw.mp4      the real-time recording
  steps.log    the story's captions and pointer events (wall-clock seconds, window pixels)
  start.txt    when the recording's first frame was taken (wall-clock seconds)
  ffmpeg.log, drift.log

Needs ffmpeg 7.0+ (with gdigrab, or ddagrab with -Capture ddagrab) and Python 3 on the PATH.
#>
param(
    [Parameter(Mandatory = $true, Position = 0)][string]$Story,
    # Where takes go: one folder per story.
    [string]$Out = "target\demo",
    # Drift to record; by default target\release\drift.exe (built if it isn't there).
    [string]$Drift = "",
    # A drawing for the take's Drift to open first (a story that starts from a finished drawing).
    [string]$Open = "",
    # A story played before the recording starts: view switches and the like, kept out of the
    # video. A take starts from fresh settings, so this is where its look is set.
    [string]$Setup = "",
    [int]$Port = 7979,
    [int]$Width = 1920,
    [int]$Height = 1080,
    # Scales every pause in the story.
    [double]$Pause = 1.0,
    # Seconds the finished drawing stays on screen at the end.
    [double]$Hold = 1.5,
    # gdigrab (GDI, any ffmpeg on Windows) or ddagrab (Desktop Duplication, ffmpeg 6.1+).
    [ValidateSet("gdigrab", "ddagrab")][string]$Capture = "gdigrab",
    # The finished video plays this many times faster than real time (idle stretches are cut
    # either way); label a sped-up video with its rate when publishing it.
    [double]$Rate = 1.0,
    [int]$GifWidth = 960,
    [int]$GifFps = 12,
    # Only record (raw.mp4 and steps.log): no captions, pointer, cutting or GIF.
    [switch]$RawOnly
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Resolve-Path (Join-Path $here "..\..")

foreach ($tool in @("ffmpeg", "python")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "$tool isn't on the PATH (winget install Gyan.FFmpeg / Python.Python.3.12)"
    }
}
$storyPath = (Resolve-Path $Story).Path
$name = [IO.Path]::GetFileNameWithoutExtension($storyPath)
$take = Join-Path (New-Item -ItemType Directory -Force $Out).FullName $name
if (Test-Path $take) { Remove-Item -Recurse -Force $take }
New-Item -ItemType Directory -Force $take | Out-Null

if (-not $Drift) {
    $Drift = Join-Path $repo "target\release\drift.exe"
    if (-not (Test-Path $Drift)) {
        Write-Host "Building Drift (release)..."
        cargo build --release -p drift --manifest-path (Join-Path $repo "Cargo.toml")
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    }
}
$Drift = (Resolve-Path $Drift).Path
$driftArgs = @("--control", "$Port")
if ($Open) { $driftArgs += '"' + (Resolve-Path $Open).Path + '"' }

# The take's Drift starts from nothing: no settings of its own from a previous take (eframe
# keeps them under the app ID, DriftControl, in the roaming application data; never the
# person's own Drift folder), and its data folder (session, recovery, logs) inside the take.
$roaming = [Environment]::GetFolderPath("ApplicationData")
$settings = Join-Path $roaming "DriftControl"
if ((Split-Path -Leaf $settings) -ne "DriftControl") { throw "unexpected settings folder $settings" }
if (Test-Path $settings) { Remove-Item -Recurse -Force $settings }
$saved = @{ LOCALAPPDATA = $env:LOCALAPPDATA; DRIFT_CONTROL_DIR = $env:DRIFT_CONTROL_DIR }
$env:LOCALAPPDATA = Join-Path $take "localappdata"
$env:DRIFT_CONTROL_DIR = Join-Path $take "control"
New-Item -ItemType Directory -Force $env:LOCALAPPDATA | Out-Null

# Post-production (overlay.py, trim_idle.py): the overlays drawn over the recording, the
# idle stretches cut, and the GIF. Run in the take's folder, so ffmpeg's filter arguments
# need no Windows paths.
function Finish-Take {
    Push-Location $take
    try {
        $start = (Get-Content "start.txt").Trim()
        python (Join-Path $here "overlay.py") "steps.log" $start "." --width $Width --height $Height
        if ($LASTEXITCODE -ne 0) { throw "overlay.py failed" }
        $cursor = (Get-Content "cursor.start").Trim().Split(" ")
        $enable = (Get-Content "ripple.enable").Trim()
        $graph = "[0:v]ass=captions.ass[v0];" +
            "[v0][2:v]overlay@rip=x=-100:y=-100:enable='$enable':shortest=1[v1];" +
            "[v1][1:v]overlay@cur=x=$($cursor[0]):y=$($cursor[1]):shortest=1,sendcmd=f=cursor.cmd[v]"
        [IO.File]::WriteAllText((Join-Path $take "overlay.graph"), $graph)
        ffmpeg -hide_banner -loglevel error -y -i raw.mp4 -loop 1 -i cursor.png -loop 1 -i ripple.png `
            -/filter_complex overlay.graph -map "[v]" `
            -c:v libx264 -preset slow -crf 20 -pix_fmt yuv420p -movflags +faststart real-time.mp4
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg couldn't draw the overlays" }
        python (Join-Path $here "trim_idle.py") real-time.mp4 "$name.mp4" --rate $Rate
        if ($LASTEXITCODE -ne 0) { throw "trim_idle.py failed" }
        $palette = "fps=$GifFps,scale=${GifWidth}:-1:flags=lanczos,split[a][b];" +
            "[a]palettegen=max_colors=96:stats_mode=diff[p];" +
            "[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"
        ffmpeg -hide_banner -loglevel error -y -i "$name.mp4" -vf $palette "$name.gif"
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg couldn't make the GIF" }
        Get-Item "$name.mp4", "$name.gif" | ForEach-Object { Write-Host ("{0}  {1:N1} MB" -f $_.FullName, ($_.Length / 1MB)) }
    } finally {
        Pop-Location
    }
}

$app = $null
$ffmpeg = $null
try {
    $app = Start-Process -FilePath $Drift -ArgumentList $driftArgs -PassThru `
        -RedirectStandardError (Join-Path $take "drift.log") -RedirectStandardOutput (Join-Path $take "drift.out")
    $rect = python (Join-Path $here "story.py") prepare --port $Port --size "${Width}x${Height}" | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "couldn't size the window" }
    if ($Setup) {
        python (Join-Path $here "story.py") play (Resolve-Path $Setup).Path --port $Port --pause 0.3
        if ($LASTEXITCODE -ne 0) { throw "the setup story stopped (see above)" }
    }
    Write-Host "Recording ${Width}x${Height} at $($rect.x),$($rect.y)"

    $progress = Join-Path $take "progress.txt"
    if ($Capture -eq "gdigrab") {
        $capIn = @("-f", "gdigrab", "-draw_mouse", "0", "-framerate", "30",
            "-offset_x", "$($rect.x)", "-offset_y", "$($rect.y)", "-video_size", "${Width}x${Height}", "-i", "desktop")
        $filter = @()
    } else {
        $capIn = @("-f", "lavfi", "-i",
            "ddagrab=framerate=30:draw_mouse=0:offset_x=$($rect.x):offset_y=$($rect.y):video_size=${Width}x${Height}")
        $filter = @("-vf", "hwdownload,format=bgra")
    }
    $ffArgs = @("-hide_banner", "-loglevel", "info", "-y", "-progress", $progress, "-stats_period", "0.1") + $capIn + $filter +
        @("-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-crf", "16", "-pix_fmt", "yuv420p",
            (Join-Path $take "raw.mp4"))
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Get-Command ffmpeg).Source
    $psi.Arguments = ($ffArgs | ForEach-Object { if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ } }) -join " "
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardError = $true
    $ffmpeg = [System.Diagnostics.Process]::Start($psi)
    $ffLog = Join-Path $take "ffmpeg.log"
    $errTask = $ffmpeg.StandardError.ReadToEndAsync()

    # When the first frame was taken: the wall clock now, less how far into the recording
    # ffmpeg says it is (zerolatency: what's written is what was captured).
    $start = $null
    for ($i = 0; $i -lt 200 -and -not $start; $i++) {
        Start-Sleep -Milliseconds 50
        if ($ffmpeg.HasExited) { throw "ffmpeg stopped: $($errTask.Result)" }
        if (Test-Path $progress) {
            $last = (Get-Content $progress -ErrorAction SilentlyContinue | Select-String "^out_time_us=(\d+)" | Select-Object -Last 1)
            if ($last) {
                $us = [double]$last.Matches[0].Groups[1].Value
                if ($us -gt 300000) {
                    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() / 1000.0
                    $start = $now - $us / 1e6
                }
            }
        }
    }
    if (-not $start) { throw "ffmpeg didn't start recording" }
    Set-Content -Encoding ascii (Join-Path $take "start.txt") ("{0:F3}" -f $start)

    python (Join-Path $here "story.py") play $storyPath --port $Port --log (Join-Path $take "steps.log") --pause $Pause
    $played = $LASTEXITCODE
    Start-Sleep -Milliseconds ([int]($Hold * 1000))
    # q ends the recording cleanly (the MP4's index is written).
    $ffmpeg.StandardInput.Write("q")
    $ffmpeg.StandardInput.Close()
    if (-not $ffmpeg.WaitForExit(30000)) { $ffmpeg.Kill() }
    Set-Content -Encoding utf8 $ffLog $errTask.Result
    $ffmpeg = $null
    if ($played -ne 0) { throw "the story stopped (see above); the take so far is in $take\raw.mp4" }
    Write-Host "Recorded $take\raw.mp4"
    if (-not $RawOnly) { Finish-Take }
} finally {
    if ($ffmpeg -and -not $ffmpeg.HasExited) {
        try { $ffmpeg.StandardInput.Write("q"); $ffmpeg.StandardInput.Close() } catch {}
        if (-not $ffmpeg.WaitForExit(15000)) { $ffmpeg.Kill() }
    }
    # The take's own Drift (started above, by its process id): its drawing isn't kept.
    if ($app -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
}
