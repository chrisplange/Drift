# SPDX-License-Identifier: GPL-3.0-or-later
"""Walls raised from the link file's plan: closed solids with their openings cut. Its rooms as flat
sheets, and its curves as edges. No bpy here, so it can be tested on its own.

The file has each run of joined walls as regions with every opening cut right through, and for
each opening the two stretches of face it took out (see Drift's ``blender_link.rs``). A solid is
the regions raised to the wall's height, with the wall put back under each sill and over each
head. What is put back shares its corners with what is beside it, so the solid is one clean
surface with no walls inside it.
"""

#: How many straight pieces a curved piece (45° at most) becomes.
STEPS = 6
#: Points this close (metres) are one: the file's coordinates are to the nanometre.
SAME = 1e-6
#: A turn is a corner past this (the cosine of 20°: a curve's pieces turn 7.5° at most).
CORNER = 0.94
#: What a wall's face is, as the numbers of its slots (``materials.WALL_SLOTS``).
OUTSIDE, INSIDE, TOP, REVEAL = range(4)


def point(p):
    return (p[0], p[1])


def bezier(p0, p1, p2, p3, t):
    u = 1.0 - t
    a, b, c, d = u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t
    return (
        a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
        a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
    )


def is_straight(p0, p1, p2, p3):
    x, y = p3[0] - p0[0], p3[1] - p0[1]
    length = (x * x + y * y) ** 0.5
    return all(
        abs(x * (q[1] - p0[1]) - y * (q[0] - p0[0])) <= SAME * 0.1 * max(length, SAME)
        for q in (p1, p2)
    )


def flatten(loop, steps=STEPS):
    """A loop's points, its curves in ``steps`` straight pieces each. An open loop's last
    point is there; a closed one comes back to its first."""
    knots = loop["knots"]
    n = len(knots)
    out = []
    for i in range(n if loop["closed"] else n - 1):
        a, b = knots[i], knots[(i + 1) % n]
        p = (a["co"], a["right"], b["left"], b["co"])
        out.append(point(a["co"]))
        if not is_straight(*p):
            out.extend(bezier(*p, k / steps) for k in range(1, steps))
    if not loop["closed"]:
        out.append(point(knots[-1]["co"]))
    return out


def sided(loop, letters, steps=STEPS):
    """:func:`flatten`, each point with what the face from it to the next is: inside or outside,
    by the file's ``letters`` for the loop's pieces. A file that has none says outside."""
    knots = loop["knots"]
    out = []
    for i in range(len(knots)):
        a, b = knots[i], knots[(i + 1) % len(knots)]
        piece = flatten({"closed": False, "knots": [a, b]}, steps)[:-1]
        side = INSIDE if letters and letters[i] == "i" else OUTSIDE
        out.extend((p, side) for p in piece)
    return out


def outlines(loops):
    """Loops as points and the edges between them."""
    points, edges = [], []
    for loop in loops:
        first = len(points)
        points.extend(flatten(loop))
        last = len(points) - 1
        edges.extend((i, i + 1) for i in range(first, last))
        if loop["closed"] and last > first:
            edges.append((last, first))
    return points, edges


class Points:
    """Plan points by number, those at the same place one."""

    def __init__(self):
        self.at = []
        self.cells = {}

    def add(self, p):
        x, y = round(p[0] / SAME), round(p[1] / SAME)
        for dx in (0, -1, 1):
            for dy in (0, -1, 1):
                i = self.cells.get((x + dx, y + dy))
                if i is not None:
                    return i
        self.at.append(p)
        self.cells[(x, y)] = len(self.at) - 1
        return len(self.at) - 1

    def run(self, points):
        """Points in a row, without the repeats."""
        out = []
        for p in points:
            i = self.add(p)
            if not out or out[-1] != i:
                out.append(i)
        return out


def area(points):
    return 0.5 * sum(
        a[0] * b[1] - a[1] * b[0] for a, b in zip(points, points[1:] + points[:1])
    )


def levels(opening, height, sill, door_height=2.1, window_height=1.2):
    """Where an opening starts and stops, in metres off the floor. A window's ``sill`` is
    asked for; a door or a plain opening goes down to the floor. One Drift knows no height for
    gets a usual one."""
    window = opening["kind"] == "window"
    tall = opening.get("height") or (window_height if window else door_height)
    low = min(max(sill if window else 0.0, 0.0), height)
    return low, min(low + tall, height)


def pieces(plan, loops, tessellate):
    """An outline and its holes (as numbers of ``plan``'s points) in polygons without holes, each
    counter-clockwise. ``tessellate``: see :func:`raise_walls`."""
    if len(loops) == 1:
        return loops
    every = [i for r in loops for i in r]
    cut = tessellate([[plan.at[i] for i in r] for r in loops])
    polygons = [[every[k] for k in t] for t in cut]
    # All one way round, but either. (Not each on its own: slivers have no area to tell by.)
    if sum(area([plan.at[i] for i in p]) for p in polygons) < 0.0:
        polygons = [p[::-1] for p in polygons]
    return polygons


def rings(plan, loops):
    """Closed loops of points as numbers, without repeats. None for an outline with nothing in
    it; holes with nothing in them are left out."""
    out = [plan.run(points) for points in loops]
    out = [r[:-1] if len(r) > 1 and r[0] == r[-1] else r for r in out]
    if len(out[0]) < 3:
        return None
    return [r for r in out if len(r) >= 3]


def sheet(loops, z, up, tessellate):
    """An outline (counter-clockwise points, then its holes) filled in, flat at ``z``, facing
    up or down: ``(vertices, faces)``."""
    plan = Points()
    found = rings(plan, loops)
    if found is None:
        return [], []
    faces = [list(p if up else reversed(p)) for p in pieces(plan, found, tessellate)]
    return [(x, y, z) for x, y in plan.at], faces


def flat_uvs(vertices, faces):
    """UVs for flat faces square to an axis: where they are along the other two, in metres."""
    out = []
    for f in faces:
        points = [vertices[i] for i in f]
        # (Level, if it is a sliver that could be either.)
        across = min((2, 1, 0), key=lambda k: max(p[k] for p in points) - min(p[k] for p in points))
        u, v = (k for k in range(3) if k != across)
        out.append([(p[u], p[v]) for p in points])
    return out


def distance(p, q):
    return ((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2) ** 0.5


def along(at, edges):
    """How far along its wall face each edge starts and ends, in metres: ``{(a, b): (u, u)}``.

    ``edges`` go round the walls (as numbers of the points ``at``) as if no opening were cut, so a
    face goes on over a door. Each way round is measured from a corner: the same one wherever the
    openings are.
    """
    after = {}
    arrived = set()
    for a, b in edges:
        after.setdefault(a, []).append(b)
        arrived.add(b)
    out = {}
    # (What has an end first, then what goes round.)
    for first in [a for a in after if a not in arrived] + list(after):
        run = [first]
        while after.get(run[-1]):
            run.append(after[run[-1]].pop(0))
        if len(run) > 2 and run[0] == run[-1]:
            round_ = run[:-1]
            start = min(corners(at, round_) or round_, key=lambda i: [round(x, 5) for x in at[i]])
            k = round_.index(start)
            run = round_[k:] + round_[: k + 1]
        u = 0.0
        for a, b in zip(run, run[1:]):
            out[(a, b)] = (u, u + distance(at[a], at[b]))
            u = out[(a, b)][1]
    return out


def corners(at, ring):
    """Those of a closed ring's points where it turns a corner."""
    out = []
    for before, i, after in zip(ring[-1:] + ring[:-1], ring, ring[1:] + ring[:1]):
        (ax, ay), (bx, by), (cx, cy) = at[before], at[i], at[after]
        ax, ay, cx, cy = bx - ax, by - ay, cx - bx, cy - by
        if ax * cx + ay * cy < CORNER * ((ax * ax + ay * ay) * (cx * cx + cy * cy)) ** 0.5:
            out.append(i)
    return out


def raise_walls(group, height, levels_of, tessellate):
    """A run of walls as a solid ``height`` metres tall: ``(vertices, faces, slots, uvs)``, with
    what each face is (``OUTSIDE``…) and a UV for each of its corners.

    ``levels_of(opening)`` says where each opening starts and stops. ``tessellate(loops)``
    cuts an outline with holes into triangles, as triples of numbers into the loops' points
    end to end (Blender's ``mathutils.geometry.tessellate_polygon``).
    """
    plan = Points()
    regions = []
    # What the face over each edge is.
    sides = {}

    def note(points):
        """The sides of the edges between points in a row."""
        for (p, side), (q, _) in zip(points, points[1:]):
            sides[(plan.add(p), plan.add(q))] = side

    for region in group["regions"]:
        every = [region["outer"]] + region["holes"]
        loops = rings(plan, [flatten(loop) for loop in every])
        if loops:
            regions.append(loops)
            for loop, letters in zip(every, region.get("faces") or [""] * len(every)):
                points = sided(loop, letters)
                note(points + points[:1])
    edges = {(a, b) for loops in regions for r in loops for a, b in zip(r, r[1:] + r[:1])}

    # Where a corner's upright is met part-way up, by the opening beside it.
    stops = {}
    # The jambs, as the walls' outline runs along them: how much of each shows.
    jambs = {}
    gaps = []
    for opening in group["openings"]:
        low, high = levels_of(opening)
        if high - low < SAME:
            # Nothing left of it: the wall runs through.
            low = high = height
        there, back = (plan.run(flatten(side)) for side in opening["sides"])
        for side, letter in zip(opening["sides"], opening.get("faces") or "oo"):
            note([(p, INSIDE if letter == "i" else OUTSIDE) for p in flatten(side)])
        if len(there) < 2 or len(back) < 2:
            continue
        walls = [z for z in ((0.0, low), (high, height)) if z[1] - z[0] >= SAME]
        shown = list(zip(there, there[1:])) + list(zip(back, back[1:]))
        for a, b in ((there[-1], back[0]), (back[-1], there[0])):
            if (b, a) in edges:
                jambs[(b, a)] = (low, high)
            else:
                # (Not met by the wall's outline: closed off on its own.)
                shown.append((a, b))
        for i in (there[0], there[-1], back[0], back[-1]):
            stops.setdefault(i, set()).update((low, high))
        gaps.append((there + back, walls, shown, low, high))

    # The faces' edges round the walls, over the openings and not into them.
    faced = [e for loops in regions for r in loops for e in zip(r, r[1:] + r[:1]) if e not in jambs]
    over = [e for gap in gaps for e in gap[2] if e in sides]
    measured = along(plan.at, list(dict.fromkeys(faced + over)))
    # Where a jamb goes on from.
    reached = {b: u for (_, b), (_, u) in measured.items()}

    vertices, numbers, faces, slots, uvs = [], {}, [], [], []

    def vertex(i, z):
        key = (i, z)
        if key not in numbers:
            numbers[key] = len(vertices)
            vertices.append((plan.at[i][0], plan.at[i][1], z))
        return numbers[key]

    def upright(a, b, low, high, slot):
        """The face over an edge with the wall on its left, facing out."""
        between = [
            sorted(z for z in stops.get(i, ()) if low + SAME < z < high - SAME) for i in (a, b)
        ]
        at = (
            [(a, low), (b, low)]
            + [(b, z) for z in between[1]]
            + [(b, high), (a, high)]
            + [(a, z) for z in reversed(between[0])]
        )
        u = measured.get((a, b))
        if u is None:
            u = reached.get(a, 0.0)
            u = (u, u + distance(plan.at[a], plan.at[b]))
        faces.append([vertex(i, z) for i, z in at])
        slots.append(slot)
        uvs.append([(u[0] if i == a else u[1], z) for i, z in at])

    def flat(polygons, z, up, slot=TOP):
        for p in polygons:
            p = list(p if up else reversed(p))
            faces.append([vertex(i, z) for i in p])
            slots.append(slot)
            uvs.append([plan.at[i] for i in p])

    for loops in regions:
        for r in loops:
            for a, b in zip(r, r[1:] + r[:1]):
                low, high = jambs.get((a, b), (0.0, height))
                slot = REVEAL if (a, b) in jambs else sides.get((a, b), OUTSIDE)
                if high - low >= SAME:
                    upright(a, b, low, high, slot)
        polygons = pieces(plan, loops, tessellate)
        flat(polygons, height, True)
        flat(polygons, 0.0, False)
    for outline, walls, shown, low, high in gaps:
        for a, b in shown:
            for z in walls:
                upright(a, b, *z, sides.get((a, b), OUTSIDE))
        if low >= SAME:
            flat([outline], 0.0, False)
            flat([outline], low, True, REVEAL)
        if height - high >= SAME:
            flat([outline], high, False, REVEAL)
            flat([outline], height, True)
    return vertices, faces, slots, uvs
