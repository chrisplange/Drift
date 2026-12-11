# Demo recorder

Real-time footage of the real Drift, played from a story file. Drift is started with its UI
control channel on (`drift --control PORT`, see `crates/drift-app/src/control/mod.rs`), a
story drives it the way a person would (the pointer glides to a control and clicks it, values
are typed), and ffmpeg records the screen; the finished video has captions, a drawn pointer
and click ripples, and the idle stretches cut. Nothing goes through the operating system's
input: the screen's own pointer never moves, and the take's Drift keeps its own settings and
data, so your own Drift and its session are never touched.

```powershell
scripts\demo\record.ps1 scripts\demo\stories\room.json
```

Needs ffmpeg 7.0 or later (`winget install Gyan.FFmpeg`) and Python 3 on the PATH, and builds
`target\release\drift.exe` if it isn't there (`-Drift` picks another). The take goes to
`target\demo\<story>\`.

During a take the window sits at the screen's top-left, 1920 x 1080 drawing pixels
(`-Width`, `-Height`), above other windows. ffmpeg records that part of the screen, so leave
it uncovered and keep the screen awake until the take is done. A screen smaller than the
window can't be recorded.

## Files

- `record.ps1`: one take, start to finish.
- `story.py`: `prepare` sizes the window; `play` plays a story and writes the log of captions
  and pointer events.
- `control.py`: the control channel's client (`Control(port).call(method, params)`).
- `stories/`: the stories. `room.json` is the README demo.

## Stories

A story is JSON: `{"title", "steps": [...]}`. Each step does one thing and may carry a
`caption` (shown from that step until the next caption), a `pause` (seconds after it) and a
`glide` (seconds the pointer takes to get there):

| Step | Does |
|---|---|
| `{"click": T}` | moves to T and clicks (`double`, `right` too) |
| `{"move": T}` | moves to T |
| `{"drag": [T, T]}` | presses at the first, moves to the second, lets go |
| `{"scroll": T, "dy": -120}` | turns the wheel at T (points; negative zooms out on the canvas) |
| `{"key": "Enter", "modifiers": ["ctrl"]}` | presses a key (egui's key names) |
| `{"type": "12'", "enter": true}` | types text one character at a time, then Enter |
| `{"wait": 1.5}` | waits |
| `{"still": "name.png"}` | saves a still of the window next to the log |

A target `T` is a control's name as the accessibility tree has it (`"Rectangle"`,
`"New sketch"`), `{"contains": "..."}`, `{"value": "144 in"}` (a field holding that text),
`{"world": [x, y]}` (a drawing point in mm), `{"canvas": [fx, fy]}` or `{"window": [fx, fy]}`
(fractions from the top-left) or `{"at": [x, y]}` (window points). Aim at names and drawing
points rather than pixels, so a story keeps working when the layout moves.

To find names, ask a running window:

```powershell
python -c "import sys; sys.path.insert(0, 'scripts/demo'); from control import Control; print(Control(7979).call('ui.inspect', {'contains': 'Scale'}))"
```

## Post-production

After the take, `record.ps1` makes the finished video (`-RawOnly` skips this):

- `overlay.py` turns the log into an ASS caption file, a pointer sprite and click ripples,
  moved by ffmpeg `sendcmd`; ffmpeg draws them over `raw.mp4` (`real-time.mp4`).
- `trim_idle.py` cuts the stretches where nothing on screen changes and can speed the rest up
  (`-Rate`; label a sped-up video with its rate when publishing it): `<story>.mp4`.
- a palette-optimised GIF for the README (`-GifWidth`, `-GifFps`): `<story>.gif`.

## Credits

`control.py`, `story.py`, `record.ps1`, `overlay.py` and `trim_idle.py` are adapted from
SolidCraft's `examples/demo` (Copyright (c) 2026 SolidCraft contributors, Apache License 2.0);
each file's header says what changed, and THIRD-PARTY-NOTICES.txt lists them.
