#!/usr/bin/env python3
# Adapted from SolidCraft's examples/demo/enclosure_ui_mcp.py
# (https://github.com/tangency-labs/solidcraft, commit 8601611d), Copyright (c) 2026
# SolidCraft contributors, used under the Apache License, Version 2.0 (see
# THIRD-PARTY-NOTICES.txt and scripts/upstream/SolidCraft-LICENSE-APACHE.txt).
# Changed for Drift: its pointer glide, caption timing and log, kept; the story is a steps file
# (JSON) aimed at Drift's widgets by name or at drawing points, and `prepare` sizes the window.

"""Play a demo story in a Drift window started with `--control PORT`, as a person would.

    python scripts/demo/story.py prepare --port 7979 --size 1920x1080
    python scripts/demo/story.py play scripts/demo/stories/room.json --port 7979 --log steps.log

`prepare` sizes the window (its drawing area, in pixels) and puts it at the screen's top-left,
waits until it has, and prints the window's drawing area on screen as JSON
(`{"x", "y", "width", "height"}` in screen pixels) for the screen recorder.

`play` runs the story's steps. The pointer glides to a control or a drawing point and clicks
it, keys are pressed and values typed, all through the control channel (egui input, never
the operating system's: the screen's own pointer doesn't move). With --log it writes one JSON
line per caption and pointer event, in window pixels and wall-clock seconds, which overlay.py
turns into captions, a drawn pointer and click ripples.

A story is JSON: {"title": ..., "steps": [step, ...]}. Each step is an object with one action
and optional "caption" (shown from this step until the next caption), "pause" (seconds after
it, times --pause) and "glide" (seconds the pointer takes to get there):

    {"click": TARGET}               move there and click (also "double", "right")
    {"move": TARGET}                move there
    {"drag": [TARGET, TARGET]}      press at the first, move to the second, let go
    {"scroll": TARGET, "dy": -120}  scroll the wheel there (points; negative zooms in)
    {"key": "Enter", "modifiers": ["ctrl"]}
    {"type": "4 m", "enter": true}  type text (one character at a time), then Enter
    {"wait": 1.5}                   just wait
    {"still": "name.png"}           save a still of the window (next to the log)

A TARGET is a widget's name ("Rectangle", as the accessibility tree has it), {"name": ...},
{"contains": ...}, {"value": ...} (a field holding that text; "index" picks among several), {"world": [x, y]} (a drawing point in mm), {"canvas": [fx, fy]} (a fraction
of the canvas, 0..1 from its top-left), {"window": [fx, fy]} (the same, of the window) or
{"at": [x, y]} (window points).
"""

import argparse
import json
import math
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from control import Control, ControlError  # noqa: E402

# Seconds a caption stays up at least.
MIN_CAPTION = 1.6
# Pointer updates a second while gliding.
GLIDE_RATE = 60


class Player:
    def __init__(self, ui, log=None, pause=1.0, minimum_caption=MIN_CAPTION, out=None):
        self.ui, self.log, self.pause = ui, log, pause
        self.minimum_caption = minimum_caption
        self.out = Path(out) if out else Path(".")
        self.pos = None
        self.shown_at = 0.0
        info = ui.call("ui.inspect", {"name": "\u0000"})
        self.ppp = info["pixels_per_point"]

    # -- the log ------------------------------------------------------------------------------
    def mark(self, **k):
        if self.log:
            self.log.write(json.dumps({"t": time.time(), **k}) + "\n")
            self.log.flush()

    def px(self, p):
        """Window points to window pixels (what the recording sees)."""
        return [round(p[0] * self.ppp, 1), round(p[1] * self.ppp, 1)]

    def caption(self, text):
        # Every caption stays up long enough to read.
        shown = time.time() - self.shown_at
        if self.shown_at and shown < self.minimum_caption:
            time.sleep(self.minimum_caption - shown)
        self.shown_at = time.time()
        print(f"  {text}", file=sys.stderr)
        self.mark(caption=text)

    def wait(self, s):
        if s > 0:
            time.sleep(s * self.pause)

    # -- where things are ---------------------------------------------------------------------
    def where(self, target):
        if isinstance(target, str):
            target = {"name": target}
        if "at" in target:
            return tuple(target["at"])
        if "world" in target:
            found = self.ui.call("ui.inspect", {"name": "\u0000", "world": [target["world"]]})
            p = found["screen"][0]
            if p is None:
                raise ControlError(f"no canvas for {target}")
            return (p[0], p[1])
        if "window" in target:
            w, h = self.ui.call("ui.inspect", {"name": "\u0000"})["window"]["size"]
            fx, fy = target["window"]
            return (w * fx, h * fy)
        if "canvas" in target:
            r = self.ui.call("ui.inspect", {"name": "\u0000"})["canvas"]
            fx, fy = target["canvas"]
            return (r[0] + r[2] * fx, r[1] + r[3] * fy)
        query = {k: target[k] for k in ("name", "contains", "value") if k in target}
        # A control that has just appeared (a menu, a dialog) may take a frame or two.
        for _ in range(30):
            widgets = self.ui.call("ui.inspect", query)["widgets"]
            if widgets:
                r = widgets[target.get("index", 0)]["rect"]
                return (r[0] + r[2] / 2, r[1] + r[3] / 2)
            time.sleep(0.1)
        raise ControlError(f"no widget {query} in the window")

    # -- the pointer --------------------------------------------------------------------------
    def glide(self, to, dur=0.45):
        """Move the pointer to `to` along an eased path; the app sees every step, so hover
        highlights and snap markers follow it."""
        frm = self.pos or to
        dist = math.hypot(to[0] - frm[0], to[1] - frm[1])
        n = max(1, int(dur * GLIDE_RATE)) if dist > 1 else 1
        start = time.time()
        for i in range(1, n + 1):
            t = i / n
            e = t * t * (3 - 2 * t)
            p = (frm[0] + (to[0] - frm[0]) * e, frm[1] + (to[1] - frm[1]) * e)
            self.ui.call("ui.pointer", {"action": "move", "x": p[0], "y": p[1]})
            self.mark(cursor=self.px(p))
            ahead = start + dur * t - time.time()
            if ahead > 0:
                time.sleep(ahead)
        self.pos = to

    def click(self, to, dur, action="click", button="primary"):
        self.glide(to, dur)
        self.ui.call("ui.pointer", {"action": action, "x": to[0], "y": to[1], "button": button})
        self.mark(cursor=self.px(to), click=True)

    def drag(self, frm, to, dur):
        self.glide(frm, dur)
        self.ui.call("ui.pointer", {"action": "down", "x": frm[0], "y": frm[1]})
        self.mark(cursor=self.px(frm), click=True)
        self.glide(to, max(dur, 0.6))
        self.ui.call("ui.pointer", {"action": "up", "x": to[0], "y": to[1]})

    # -- steps --------------------------------------------------------------------------------
    def step(self, s):
        if s.get("caption") is not None:
            self.caption(s["caption"])
        glide = s.get("glide", 0.45)
        if "click" in s:
            self.click(self.where(s["click"]), glide)
            self.wait(s.get("pause", 0.35))
        elif "double" in s:
            self.click(self.where(s["double"]), glide, action="double")
            self.wait(s.get("pause", 0.35))
        elif "right" in s:
            self.click(self.where(s["right"]), glide, button="secondary")
            self.wait(s.get("pause", 0.35))
        elif "move" in s:
            self.glide(self.where(s["move"]), glide)
            self.wait(s.get("pause", 0.2))
        elif "drag" in s:
            a, b = s["drag"]
            self.drag(self.where(a), self.where(b), glide)
            self.wait(s.get("pause", 0.35))
        elif "scroll" in s:
            p = self.where(s["scroll"])
            self.glide(p, glide)
            # In notches, as a wheel turns.
            dy, dx = s.get("dy", 0), s.get("dx", 0)
            notches = max(1, int(max(abs(dx), abs(dy)) // 40))
            for _ in range(notches):
                self.ui.call("ui.pointer", {"action": "scroll", "x": p[0], "y": p[1], "dx": dx / notches, "dy": dy / notches})
                time.sleep(0.03)
            self.wait(s.get("pause", 0.3))
        elif "key" in s:
            self.ui.call("ui.key", {"key": s["key"], "modifiers": s.get("modifiers", [])})
            self.wait(s.get("pause", 0.3))
        elif "type" in s:
            for ch in s["type"]:
                self.ui.call("ui.type", {"text": ch})
                time.sleep(s.get("per_char", 0.07))
            if s.get("enter"):
                time.sleep(0.15)
                self.ui.call("ui.key", {"key": "Enter"})
            self.wait(s.get("pause", 0.5))
        elif "wait" in s:
            self.wait(s["wait"])
        elif "still" in s:
            self.ui.render(self.out / s["still"])
        elif "caption" not in s:
            raise ControlError(f"a step with nothing to do: {s}")

    def play(self, story):
        # The pointer starts in the middle of the window.
        if self.pos is None:
            w, h = self.ui.call("ui.inspect", {"name": "\u0000"})["window"]["size"]
            self.pos = (w / 2, h / 2)
            self.ui.call("ui.pointer", {"action": "move", "x": self.pos[0], "y": self.pos[1]})
            self.mark(cursor=self.px(self.pos))
        for i, s in enumerate(story["steps"]):
            try:
                self.step(s)
            except ControlError as e:
                raise ControlError(f"step {i + 1} {json.dumps(s)}: {e}") from e
        self.mark(caption="")


def prepare(ui, width, height):
    """Size the window's drawing area to width × height pixels at the screen's top-left, and
    give back where it is on screen (pixels)."""
    ui.call("ui.resize", {"width": width, "height": height, "x": 0, "y": 0})
    for _ in range(100):
        info = ui.call("ui.inspect", {"name": "\u0000"})
        w, h = info["window"]["pixels"]
        if abs(w - width) <= 1 and abs(h - height) <= 1 and info["window"]["inner"]:
            npp = info["window"]["native_pixels_per_point"]
            x, y = info["window"]["inner"][:2]
            return {"x": round(x * npp), "y": round(y * npp), "width": width, "height": height}
        time.sleep(0.1)
    raise ControlError(f"the window didn't take the size {width}x{height} (it is {w}x{h}: is the screen big enough?)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="what", required=True)
    p = sub.add_parser("prepare", help="size the window and print where it is on screen")
    p.add_argument("--port", type=int, default=7979)
    p.add_argument("--size", default="1920x1080")
    p = sub.add_parser("play", help="play a story")
    p.add_argument("story")
    p.add_argument("--port", type=int, default=7979)
    p.add_argument("--log", help="write the caption and pointer log here")
    p.add_argument("--pause", type=float, default=1.0, help="scale every pause by this")
    p.add_argument("--minimum-caption", type=float, default=MIN_CAPTION)
    a = ap.parse_args()
    ui = Control(a.port)
    if a.what == "prepare":
        w, h = (int(v) for v in a.size.lower().split("x"))
        print(json.dumps(prepare(ui, w, h)))
        return
    with open(a.story, encoding="utf-8") as f:
        story = json.load(f)
    log = open(a.log, "w", encoding="utf-8") if a.log else None
    try:
        out = Path(a.log).parent if a.log else Path(".")
        Player(ui, log, a.pause, a.minimum_caption, out).play(story)
    finally:
        if log:
            log.close()
        # The window is the person's again.
        try:
            ui.call("ui.pointer", {"action": "release"})
        except ControlError:
            pass


if __name__ == "__main__":
    main()
