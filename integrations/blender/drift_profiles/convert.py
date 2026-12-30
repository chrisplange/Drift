# SPDX-License-Identifier: GPL-3.0-or-later
"""Drift's profiles and link files, read and turned into Bézier spline points. No bpy here, so it
can be tested on its own.

The profiles file is written by Drift beside a drawing (``Trim.drift`` → ``Trim.drift-profiles.json``)
when it is saved: one profile per block marked as a Blender profile, in the block's own
coordinates with its base point at the origin, in metres, y up. Each profile has loops of
cubic Bézier knots (``co``, ``left`` and ``right`` handles); closed loops come back to their
first knot. A parametric block's types (4 in, 5 in…) come with it, each with its own loops.

The link file (``Plan.drift`` → ``Plan.drift-link.json``) has the whole drawing, while it is
linked to Blender: see ``crates/drift-io/src/blender_link.rs`` in Drift for what is in it.
"""

import json
import math
import os

FORMAT = "drift-profiles"
VERSION = 1
EXTENSION = ".drift-profiles.json"
#: What the import file browser shows. Blender cuts each filter pattern to 15 characters, so
#: "*.drift-profiles.json" would match nothing: this is the end of the name that fits.
FILTER_GLOB = "*profiles.json"

LINK_FORMAT = "drift-link"
LINK_VERSION = 1
LINK_EXTENSION = ".drift-link.json"
LINK_FILTER_GLOB = "*ift-link.json"

#: A drawing itself, which stands for the files Drift keeps beside it.
DRAWING_EXTENSION = ".drift"
DRAWING_FILTER_GLOB = "*.drift"

#: The planes a profile can be laid in: XY to sweep along a curve (a bevel object), XZ to
#: lathe round Z (a Screw modifier), with the profile's x as the radius.
ORIENTATIONS = ("XY", "XZ")


class ProfileError(ValueError):
    """A file that isn't a Drift profiles file this add-on can read."""


def load(text):
    """The file's contents, whichever of the two it is."""
    try:
        data = json.loads(text)
    except json.JSONDecodeError as e:
        raise ProfileError("not a Drift profiles or link file: {}".format(e)) from None
    except RecursionError:
        raise ProfileError("not a Drift profiles or link file") from None
    if not isinstance(data, dict) or data.get("format") not in (FORMAT, LINK_FORMAT):
        raise ProfileError("not a Drift profiles or link file")
    return data


def check(data, newest):
    """The version and units: refused if this add-on doesn't know them."""
    version = data.get("version")
    if not isinstance(version, int) or version < 1:
        raise ProfileError("not a Drift file for Blender (no version)")
    if version > newest:
        raise ProfileError(
            "this file is version {}: update the Drift add-on".format(version)
        )
    if data.get("units") != "m":
        raise ProfileError("unknown units {!r}".format(data.get("units")))


def number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def length_ok(value):
    """Whether it is a length, of more than nothing. (Python reads NaN and Infinity in a file.)"""
    return number(value) and 0.0 < value < math.inf


def strings(value):
    return isinstance(value, list) and all(isinstance(v, str) for v in value)


def place_ok(value):
    return isinstance(value, list) and len(value) == 2 and all(number(v) for v in value)


def check_loops(loops, what):
    if not isinstance(loops, list):
        raise ProfileError("{} has no loops".format(what))
    for loop in loops:
        knots = loop.get("knots") if isinstance(loop, dict) else None
        if not isinstance(knots, list) or not knots or not isinstance(loop.get("closed"), bool):
            raise ProfileError("{} has a loop with no knots".format(what))
        for k in knots:
            if not isinstance(k, dict) or not all(
                place_ok(k.get(key)) for key in ("co", "left", "right")
            ):
                raise ProfileError("{} has a knot that isn't one".format(what))


def check_records(records, what, **keys):
    """A list of records, each with these keys, of these types."""
    if not isinstance(records, list):
        raise ProfileError("no list of {}".format(what))
    for record in records:
        for key, kind in keys.items():
            value = record.get(key) if isinstance(record, dict) else None
            if not isinstance(value, kind) or (kind is not bool and isinstance(value, bool)):
                raise ProfileError("one of the {} has no {}".format(what, key))


def parse(text):
    """The profiles file's contents, checked."""
    data = load(text)
    if data["format"] != FORMAT:
        raise ProfileError("not a Drift profiles file")
    check(data, VERSION)
    check_records(data.get("profiles"), "profiles", id=str, name=str, loops=list)
    for p in data["profiles"]:
        check_loops(p["loops"], "profile {}".format(p["id"]))
        if "types" in p:
            check_records(p["types"], "types", id=str, name=str, loops=list)
            for t in p["types"]:
                check_loops(t["loops"], "a type of profile {}".format(p["id"]))
    return data


def check_symbol(symbol, what):
    """What is in an opening, and where it stands."""
    real = (int, float)
    check_records(
        [symbol],
        "symbols of {}".format(what),
        **{"family": str, "name": str, "layer": str, "hand": str, "facing": str},
        **{"leaf": real, "width": real, "thickness": real, "angle": real},
        at=list,
        jamb=list,
        mirror=bool,
    )
    if not (place_ok(symbol["at"]) and place_ok(symbol["jamb"])):
        raise ProfileError("the symbol of {} isn't as it should be".format(what))
    if not isinstance(symbol.get("type", ""), str):
        raise ProfileError("the symbol of {} has no name for its type".format(what))


def check_color(color, what):
    if color is not None and not (
        isinstance(color, list) and len(color) == 3 and all(number(c) and 0 <= c <= 255 for c in color)
    ):
        raise ProfileError("the color of {} isn't one".format(what))


def check_faces(faces, pieces, what):
    """Which faces are inside and which outside: for each of these numbers of pieces, a text of as
    many letters. (Not in a file from before Drift wrote them.)"""
    if faces is not None and not (
        strings(faces)
        and [len(f) for f in faces] == pieces
        and all(c in "io" for f in faces for c in f)
    ):
        raise ProfileError("the faces of {} aren't as they should be".format(what))


def check_heights(data):
    """How high the walls are, and which each piece of an outline is a face of. (Not in a file from
    before Drift knew, nor where the drawing doesn't say.)"""
    if "wall_height" in data and not length_ok(data["wall_height"]):
        raise ProfileError("the walls' height isn't one")
    for w in data["walls"]:
        heights = w.get("heights", {})
        if not isinstance(heights, dict) or not all(length_ok(h) for h in heights.values()):
            raise ProfileError("the heights of walls aren't as they should be")
        for region in w["regions"]:
            loops = [region["outer"]] + region["holes"]
            of = region.get("of")
            if not strings(region.get("walls", [])) or of is not None and not (
                isinstance(of, list)
                and all(strings(walls) for walls in of)
                and [len(walls) for walls in of] == [len(loop["knots"]) for loop in loops]
            ):
                raise ProfileError("an outline doesn't say whose it is")
        for o in w["openings"]:
            if "sill" in o and not (length_ok(o["sill"]) or number(o["sill"]) and o["sill"] == 0.0):
                raise ProfileError("the sill of opening {} isn't one".format(o["id"]))


def check_marks(marks):
    """The section and elevation marks. (Nothing is made of them here.)"""
    check_records(marks, "marks", id=str, kind=str, points=list, looks=list)
    for m in marks:
        what = "mark {}".format(m["id"])
        if not m["points"] or not all(place_ok(p) for p in m["points"]):
            raise ProfileError("{} isn't anywhere".format(what))
        check_records(m["looks"], "ways {} looks".format(what), angle=(int, float))
        for look in m["looks"]:
            if not all(isinstance(look.get(k, ""), str) for k in ("label", "sheet", "view")):
                raise ProfileError("{} looks at nothing known".format(what))


def parse_link(text):
    """The link file's contents, checked."""
    data = load(text)
    if data["format"] != LINK_FORMAT:
        raise ProfileError("not a Drift link file")
    check(data, LINK_VERSION)
    real = (int, float)
    check_records(data.get("layers"), "layers", id=str, name=str, visible=bool)
    for layer in data["layers"]:
        check_color(layer.get("color"), "layer {}".format(layer["id"]))
    check_records(data.get("curves"), "curves", layer=str, loops=list)
    for c in data["curves"]:
        check_loops(c["loops"], "layer {}".format(c["layer"]))
    check_records(data.get("blocks"), "blocks", id=str, name=str, sets=list)
    for b in data["blocks"]:
        check_records(b["sets"], "sets of a block", id=str, loops=list)
        for s in b["sets"]:
            check_loops(s["loops"], "block {}".format(b["id"]))
    check_records(
        data.get("copies"),
        "copies",
        **{"id": str, "block": str, "set": str, "layer": str},
        at=list,
        angle=real,
        scale=real,
        mirror=bool,
    )
    if not all(place_ok(c["at"]) for c in data["copies"]):
        raise ProfileError("a copy that isn't anywhere")
    held = data.get("held", [])
    if not strings(held):
        raise ProfileError("the walls and rooms held aren't a list")
    check_records(data.get("walls"), "walls", walls=list, layer=str, regions=list, openings=list)
    for w in data["walls"]:
        check_color(w.get("fill"), "a wall's fill")
        check_records(w["regions"], "outlines of a wall", outer=dict, holes=list)
        for region in w["regions"]:
            loops = [region["outer"]] + region["holes"]
            check_loops(loops, "a wall")
            check_faces(region.get("faces"), [len(r["knots"]) for r in loops], "a wall")
        check_records(w["openings"], "openings", id=str, kind=str, sides=list)
        for o in w["openings"]:
            check_loops(o["sides"], "opening {}".format(o["id"]))
            if len(o["sides"]) != 2 or not number(o.get("height", 0.0)):
                raise ProfileError("opening {} isn't as it should be".format(o["id"]))
            check_faces([o["faces"]] if "faces" in o else None, [2], "opening {}".format(o["id"]))
            if not strings(o.get("rooms", [])):
                raise ProfileError("opening {} has no list of rooms".format(o["id"]))
            if "symbol" in o:
                check_symbol(o["symbol"], "opening {}".format(o["id"]))
    check_heights(data)
    # (Not in a file from before Drift wrote them.)
    rooms = data.get("rooms", [])
    check_records(rooms, "rooms", id=str, name=str, number=str, outline=dict)
    check_records([r["outline"] for r in rooms], "outlines of a room", outer=dict, holes=list)
    for r in rooms:
        check_loops([r["outline"]["outer"]] + r["outline"]["holes"], "room {}".format(r["id"]))
    check_marks(data.get("marks", []))
    return data


def text_of(path):
    with open(path, "rb") as f:
        data = f.read()
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        raise ProfileError("not a Drift profiles or link file") from None


def read(path):
    """Read and check the profiles file at ``path``."""
    return parse(text_of(path))


def read_link(path):
    """Read and check the link file at ``path``."""
    return parse_link(text_of(path))


def is_drawing(path):
    """Whether ``path`` is a drawing, by its name: its files beside it are what is read."""
    return path.lower().endswith(DRAWING_EXTENSION)


def beside(path):
    """The files Drift keeps beside the drawing at ``path``: ``(link, profiles)``, each None where
    there is none."""
    there = [path + end[len(DRAWING_EXTENSION) :] for end in (LINK_EXTENSION, EXTENSION)]
    return tuple(p if os.path.isfile(p) else None for p in there)


def is_link(path):
    """Whether the file at ``path`` is a link file (else it is a profiles file)."""
    return load(text_of(path))["format"] == LINK_FORMAT


def find(data, profile_id):
    """The profile with this id, or None (its block was deleted or unmarked in Drift)."""
    for p in data["profiles"]:
        if p["id"] == profile_id:
            return p
    return None


def type_loops(profile, type_id=""):
    """The loops of one of a profile's types, or its own for none (``""``). None for a type
    that has gone."""
    if not type_id:
        return profile["loops"]
    for t in profile.get("types", []):
        if t["id"] == type_id:
            return t["loops"]
    return None


def is_lathe(profile):
    """Whether a profile looks like half of a turned shape: only open loops."""
    return bool(profile["loops"]) and not any(loop["closed"] for loop in profile["loops"])


def place(point, orientation, unit_scale=1.0):
    """A profile point (metres) in Blender units, in the profile's plane."""
    x, y = point[0] / unit_scale, point[1] / unit_scale
    if orientation == "XZ":
        return (x, 0.0, y)
    return (x, y, 0.0)


def splines(profile, orientation="XY", unit_scale=1.0):
    """A profile's loops as Bézier splines: see ``loop_splines``."""
    return loop_splines(profile["loops"], orientation, unit_scale)


def loop_splines(loops, orientation="XY", unit_scale=1.0):
    """Loops as Bézier splines: dicts of ``cyclic`` and ``points``, each point a dict of
    ``co``, ``left`` and ``right`` in Blender units.

    ``unit_scale`` is the scene's unit scale (metres per Blender unit).
    """
    if orientation not in ORIENTATIONS:
        raise ValueError("orientation must be one of {}".format(ORIENTATIONS))
    if unit_scale <= 0.0:
        unit_scale = 1.0
    out = []
    for loop in loops:
        out.append(
            {
                "cyclic": bool(loop["closed"]),
                "points": [
                    {
                        "co": place(k["co"], orientation, unit_scale),
                        "left": place(k["left"], orientation, unit_scale),
                        "right": place(k["right"], orientation, unit_scale),
                    }
                    for k in loop["knots"]
                ],
            }
        )
    return out
