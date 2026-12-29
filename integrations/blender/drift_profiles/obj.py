# SPDX-License-Identifier: GPL-3.0-or-later
"""The model file Drift draws sections and elevations from: an OBJ whose first lines say whose it is,
its unit and which way is up, so that Drift has neither to guess nor to ask. No bpy here, so it can be
tested on its own.

Drift tells a model's objects by their names and its hatches by its materials', from one file to the
next, and offers to update its views when the file changes. So names are the same from save to save, and
a file that would say the same is left alone.
"""

import math
import os
import re
import uuid
from itertools import chain

EXTENSION = ".drift-model.obj"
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


def write(source, objects):
    """The file's text. ``objects`` has the pieces of each object, ``(vertices, faces, materials)``, in
    metres and with a material's name or None for each face. It has them by the object's name, the one
    in it ("" for itself), and whatever else tells two apart."""
    lines = [HEAD.format(clean(source, "Drawing"))]
    names = named(objects)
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
    return "".join(lines) if len(lines) > 1 else ""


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
    return True
