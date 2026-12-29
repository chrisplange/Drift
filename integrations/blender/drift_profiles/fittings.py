# SPDX-License-Identifier: GPL-3.0-or-later
"""Simple doors and windows, sized from the link file, to stand in their openings until they are
given models. No bpy here, so it can be tested on its own.

Each is a few boxes in the opening's own frame, as Drift's symbols are drawn: x along the wall from
the hinge jamb, y into it from the face it swings to, and z up from where the opening starts. A door
is drawn closed.
"""

import math

#: How thick a door's leaf is, and an outside one's: as Drift draws them.
LEAF, OUTSIDE_LEAF = 0.035, 0.0445
#: The room round a leaf, and under it (which keeps it off the floor).
ROOM, UNDER = 0.003, 0.005
#: A window's frame, face on, and its pane.
FRAME, PANE = 0.05, 0.024
#: Below this (metres) there is nothing to draw.
LEAST = 1e-4

#: Doors of two leaves, and how the others are not like a single one.
PAIRS = ("door.double", "door.french", "door.bifold")


def frame_point(symbol, p):
    """A point of the drawing in the opening's frame."""
    x, y = p[0] - symbol["at"][0], p[1] - symbol["at"][1]
    a = math.radians(symbol["angle"])
    x, y = x * math.cos(a) + y * math.sin(a), y * math.cos(a) - x * math.sin(a)
    return (-x if symbol["mirror"] else x, y)


def reach(opening):
    """How far the gap in the wall goes in the opening's frame: ``((x, x), (y, y))``. In a curved
    wall that isn't the frame's width and the wall's thickness: its far corners are nearer."""
    knots = [k["co"] for side in opening["sides"] for k in side["knots"]]
    xs, ys = zip(*(frame_point(opening["symbol"], p) for p in knots))
    return (min(xs), max(xs)), (min(ys), max(ys))


def fitting(opening, tall):
    """What to put in an opening ``tall`` metres from its sill to its head: boxes, each
    ``(part, (x, y, z), (x, y, z))`` with the part ``"frame"``, ``"leaf"`` or ``"pane"``. None
    in an opening that is only that."""
    if opening["kind"] not in ("door", "window") or "symbol" not in opening:
        return []
    symbol = opening["symbol"]
    (left, right), (near, far) = reach(opening)
    # (Within the frame too: its x is what the leaf is centered in.)
    left, right = max(left, 0.0), min(right, symbol["width"])
    depth = min(symbol["jamb"][1], symbol["thickness"])
    middle = symbol["thickness"] / 2.0
    front, back = max(middle - depth / 2.0, near), min(middle + depth / 2.0, far)
    door = opening["kind"] == "door"
    if door:
        face = symbol["jamb"][0]
    else:
        face = min(FRAME, (right - left) / 5.0, tall / 5.0)
    face = min(face, tall)
    low = 0.0 if door else face
    boxes = [
        ("frame", (left, front, 0.0), (left + face, back, tall - face)),
        ("frame", (right - face, front, 0.0), (right, back, tall - face)),
        ("frame", (left, front, tall - face), (right, back, tall)),
    ]
    if door:
        boxes += leaves(symbol, face, near, far, tall - face)
    else:
        boxes.append(("frame", (left + face, front, 0.0), (right - face, back, low)))
        y = min(max(middle, front + PANE / 2.0), back - PANE / 2.0)
        y = max(y - PANE / 2.0, front), min(y + PANE / 2.0, back)
        boxes.append(("pane", (left + face, y[0], low), (right - face, y[1], tall - face)))
    return [b for b in boxes if all(hi - lo > LEAST for lo, hi in zip(b[1], b[2]))]


def leaves(symbol, face, near, far, tall):
    """A door's leaves, closed, under a frame that stops ``tall`` metres up."""
    family, width = symbol["family"], symbol["width"]
    side = max(face, (width - symbol["leaf"]) / 2.0) + ROOM
    a, b = side, width - side
    middle, thick = width / 2.0, OUTSIDE_LEAF if family == "door.exterior" else LEAF
    # Against the face it swings to, but for those that slide.
    front = max(near, 0.0)
    if family == "door.pocket":
        front = (symbol["thickness"] - thick) / 2.0
    spans = [(a, b, front)]
    if family in PAIRS:
        spans = [(a, middle - ROOM / 2.0, front), (middle + ROOM / 2.0, b, front)]
    elif family == "door.bypass":
        # Side by side in the middle of the wall, one before the other where they meet.
        across = symbol["thickness"] / 2.0
        spans = [(a, middle + thick / 2.0, across - thick), (middle - thick / 2.0, b, across)]
    return [
        ("leaf", (x0, max(y, near), UNDER), (x1, min(y + thick, far), tall - ROOM))
        for x0, x1, y in spans
    ]


def surface(boxes):
    """Boxes as ``(vertices, faces, parts)``: each its own closed surface, facing out, and which
    part each face is of."""
    vertices, faces, parts = [], [], []
    for part, (x0, y0, z0), (x1, y1, z1) in boxes:
        n = len(vertices)
        vertices += [(x, y, z) for z in (z0, z1) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        faces += [
            [n + i for i in f]
            for f in ((3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7))
        ]
        parts += [part] * 6
    return vertices, faces, parts
