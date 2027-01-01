# SPDX-License-Identifier: GPL-3.0-or-later
"""The model file Drift draws sections and elevations from: an OBJ whose first lines say whose it is,
its unit and which way is up, so that Drift has neither to guess nor to ask. No bpy here, so it can be
tested on its own.

Drift tells a model's objects by their names and its hatches by its materials', from one file to the
next, and offers to update its views when the file changes. So names are the same from save to save, and
a file that would say the same is left alone.

**Cameras.** After those first lines, a line for each orthographic camera that is sent as a view::

    # camera: {"at": [4, -9, 1.5], "far": 100, "height": 5.625, "name": "South", "near": 0.1,
               "right": [1, 0, 0], "toward": [0, -1, 0], "up": [0, 0, 1], "width": 10}

(on one line). ``at`` is the middle of its frame, where the camera stands; ``right`` and ``up`` are the
frame's own, and ``toward`` points from what is seen to whoever looks, each 1 long; ``width`` and
``height`` are the frame's, and ``near`` and ``far`` how far in front of the camera it starts and stops
seeing. All in the file's metres and axes. They are comments to anything else that reads an OBJ file, and
to a Drift from before them.

**Drift's own.** Then, in a plan's model, one line with the names of the plan's own objects (its walls,
doors, floors, block copies) as the file has them, empty where it has none::

    # own: ["D01", "Walls", "Walls.001"]

What isn't named there was built in Blender: that is what Drift can draw into the plan itself, where the
plan has its own lines for the rest.
"""

import json
import math
import os
import re
import uuid
from itertools import chain

EXTENSION = ".drift-model.obj"
#: The file of moved cameras, beside that one, and its first line: see ``model``.
MOVED = ".drift-cameras"
MOVED_HEAD = "# Drift cameras 1\n"
HEAD = "# Drift model 1\n# source: {}\n# unit: m\n# up: Z\n"

#: Drift cuts names to 200 letters: with some to spare for a number.
LONGEST = 180
#: As far as two files that say the same may have a vertex apart (metres). Blender reckons in 32 bits, so
#: a plan that was only moved comes out this much different.
SAME = 1e-5
#: The most triangles Drift takes: ``MAX_TRIANGLES`` in crates/drift-io/src/model/mesh.rs.
MOST = 2_000_000

# What a number written with six decimals doesn't need, and one that is nothing but a sign.
ZEROS = re.compile(r"\.?0+(?=[ \n])")
MINUS_ZERO = re.compile(r" -0(?=[ \n])")


def clean(name, usual):
    """A name as Drift will read it: on one line, with single spaces, and no ``#`` standing alone, which
    starts a comment."""
    words = "".join(c if c.isprintable() else " " for c in name).split()
    # (A backslash at a line's end carries it over to the next.)
    return " ".join(w for w in words if w != "#")[:LONGEST].rstrip(" \\") or usual


def named(keys):
    """A name for each of ``keys``, all of them different. Which of two gets the number goes by the
    keys alone."""

    def name_of(key):
        return " ".join(word for word in key[:2] if word)

    out, taken, left = {}, set(), []
    # Those that can have their very own have it first.
    for key in sorted(keys):
        own = clean(name_of(key), "Object")
        if own != name_of(key) or own in taken:
            left.append((key, own))
        else:
            taken.add(own)
            out[key] = own
    for key, plain in left:
        own, n = plain, 1
        while own in taken:
            n += 1
            own = "{} ({})".format(plain, n)
        taken.add(own)
        out[key] = own
    return out


def outward(vertices, faces):
    """The faces, turned over if they close a solid inside out."""
    ends = [a for face in faces for a in face]
    starts = [a for face in faces for a in face[-1:] + face[:-1]]
    sides = set(zip(starts, ends))
    if len(sides) < len(ends) or not sides.issuperset(zip(ends, starts)):
        return faces
    six = 0.0
    ox, oy, oz = vertices[faces[0][0]] if faces else (0.0, 0.0, 0.0)
    for face in faces:
        ax, ay, az = (p - o for p, o in zip(vertices[face[0]], (ox, oy, oz)))
        for i, j in zip(face[1:], face[2:]):
            bx, by, bz = vertices[i]
            cx, cy, cz = vertices[j]
            bx, by, bz, cx, cy, cz = bx - ox, by - oy, bz - oz, cx - ox, cy - oy, cz - oz
            six += ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)
    return turned(faces) if six < 0.0 else faces


def turned(faces):
    return [face[::-1] for face in faces]


def corners_of(points):
    """Their lines, to the micrometre. (All at once: a site can have a million.)"""
    text = "v %.6f %.6f %.6f\n" * len(points) % tuple(chain.from_iterable(points))
    return MINUS_ZERO.sub(" 0", ZEROS.sub("", text))


#: What the line of the names of Drift's own objects starts with.
OWN = "# own: "

#: What a camera's line starts with, and what it says, each a number or three but for the name.
CAMERA = "# camera: "
CAMERA_SAYS = ("at", "right", "up", "toward", "width", "height", "near", "far")


def camera_line(camera, name):
    """A camera's line: what it says to the micrometre, the keys in order, so that the same camera
    writes the same line."""

    def rounded(value):
        if isinstance(value, (int, float)):
            # (Never -0, which would be another line than 0.)
            return round(value, 6) + 0.0
        return [rounded(v) for v in value]

    said = {key: rounded(camera[key]) for key in CAMERA_SAYS}
    said["name"] = name
    return CAMERA + json.dumps(said, sort_keys=True, ensure_ascii=False) + "\n"


def camera_lines(cameras):
    """The lines of the cameras sent as views, by name. Two whose names come out the same get a
    number, as objects do."""
    lines, taken = [], set()
    for camera in sorted(cameras, key=lambda c: c["name"]):
        plain = clean(camera["name"], "Camera")
        own, n = plain, 1
        while own in taken:
            n += 1
            own = "{} ({})".format(plain, n)
        taken.add(own)
        lines.append(camera_line(camera, own))
    return lines


def in_sight(camera, vertices):
    """Whether any of what has these vertices may be in what a camera sees: their box, as the camera
    has it, reaches into its frame, between where it starts and stops seeing."""
    (ax, ay, az), (rx, ry, rz), (ux, uy, uz), (tx, ty, tz) = (
        camera[key] for key in ("at", "right", "up", "toward")
    )
    across, upward, before = [], [], []
    for x, y, z in vertices:
        dx, dy, dz = x - ax, y - ay, z - az
        across.append(dx * rx + dy * ry + dz * rz)
        upward.append(dx * ux + dy * uy + dz * uz)
        before.append(-(dx * tx + dy * ty + dz * tz))
    if not across:
        return False
    half_w, half_h = camera["width"] / 2.0, camera["height"] / 2.0
    return (
        min(across) <= half_w
        and max(across) >= -half_w
        and min(upward) <= half_h
        and max(upward) >= -half_h
        and min(before) <= camera["far"]
        and max(before) >= camera["near"]
    )


def limited(objects, cameras):
    """Those of ``objects`` (as :func:`write` takes them) that any of ``cameras`` may see something of.
    Each goes whole or not at all: a piece of one would be no solid for Drift to cut. With no cameras,
    all of them."""
    if not cameras:
        return objects
    return {
        key: pieces
        for key, pieces in objects.items()
        if any(in_sight(c, vertices) for c in cameras for vertices, _, _ in pieces)
    }


def write(source, objects, cameras=()):
    """The file's text. ``objects`` has the pieces of each object, ``(vertices, faces, materials)``, in
    metres and with a material's name or None for each face. It has them by the object's name, the one
    in it ("" for itself), and whatever else tells two apart: a fifth word that isn't empty says it is
    a plan's own, from Drift. ``cameras`` are those sent as views."""
    lines = [HEAD.format(clean(source, "Drawing")), *camera_lines(cameras)]
    names = named(objects)
    own = sorted(names[key] for key in objects if len(key) > 4 and key[4] and objects[key])
    # (A plan's model always says, if only that nothing in it is: Drift draws what was built here
    # over the plan only where it can tell that from the plan's own.)
    if own or source.lower().endswith(".drift"):
        lines.append(OWN + json.dumps(own, ensure_ascii=False) + "\n")
    head = len(lines)
    count, last = 0, None
    for key in sorted(objects, key=names.get):
        of = {}
        corners = []
        for vertices, faces, materials in objects[key]:
            nowhere = {i for i, (x, y, z) in enumerate(vertices) if not math.isfinite(x + y + z)}
            if nowhere:
                kept = [k for k, face in enumerate(faces) if nowhere.isdisjoint(face)]
                faces, materials = [faces[k] for k in kept], [materials[k] for k in kept]
            # (Only what a face is on: the rest would count for the model's size.)
            used = dict.fromkeys(chain.from_iterable(faces))
            corners.append(corners_of([vertices[i] for i in used]))
            place = {i: str(n) for n, i in enumerate(used, count + 1)}
            count += len(used)
            lists = {
                m: of.setdefault(clean(m, "Material") if m else "", []) for m in set(materials)
            }
            for face, material in zip(faces, materials):
                lists[material].append("f {}\n".format(" ".join([place[i] for i in face])))
        if not of:
            continue
        lines.append("o {}\n".format(names[key]))
        lines.extend(corners)
        for material in sorted(of):
            # (One goes on from object to object, until it is said that there is none.)
            if material != (last or ""):
                lines.append("usemtl {}\n".format(material) if material else "usemtl\n")
                last = material
            lines.extend(of[material])
    return "".join(lines) if len(lines) > head else ""


def same(a, b, by=SAME):
    """Whether two files say the same, but for how vertices were rounded."""
    if a == b:
        return True
    a, b = a.split("\n"), b.split("\n")
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if x == y:
            continue
        if not (x.startswith("v ") and y.startswith("v ")):
            return False
        try:
            pairs = [(float(p), float(q)) for p, q in zip(x.split()[1:], y.split()[1:], strict=True)]
        except ValueError:
            return False
        if not all(abs(p - q) <= by for p, q in pairs):
            return False
    return True


def save(path, text):
    """Put the file in place whole, so that Drift never reads half of one. Returns whether it changed.
    Raises OSError."""
    try:
        with open(path, encoding="utf-8", newline="") as f:
            if same(f.read(), text):
                return False
    except (FileNotFoundError, UnicodeDecodeError):
        pass
    put(path, text)
    return True


def cameras_in(path):
    """The cameras' lines of a model file. Raises OSError."""
    lines = []
    with open(path, encoding="utf-8", errors="replace", newline="") as f:
        for line in f:
            if not line.startswith("#"):
                break
            if line.startswith(CAMERA):
                lines.append(line.rstrip("\r\n") + "\n")
    return lines


def put(path, text):
    """Write a file whole. Raises OSError."""
    part = "{}.{}.tmp".format(path, uuid.uuid4().hex[:8])
    try:
        with open(part, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        os.replace(part, path)
    except BaseException:
        try:
            os.remove(part)
        except OSError:
            pass
        raise
