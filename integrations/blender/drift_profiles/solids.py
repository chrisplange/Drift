# SPDX-License-Identifier: GPL-3.0-or-later
"""Walls raised from the link file's plan: closed solids with their openings cut. Its rooms as flat
sheets, and its curves as edges. No bpy here, so it can be tested on its own.

The file has each run of joined walls as regions with every opening cut right through, and for
each opening the two stretches of face it took out (see Drift's ``blender_link.rs``). A solid is
the regions raised to the wall's height, with the wall put back under each sill and over each
head. What is put back shares its corners with what is beside it, so the solid is one clean
surface with no walls inside it.

Joined walls can have heights of their own. Their outline is parted where one meets another, and each
part raised as high as its wall is, on the same terms. Where walls cross, the taller goes through.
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


def told(loop, said, steps=STEPS):
    """:func:`flatten`, each point with what is ``said`` of the loop's piece from it to the next."""
    knots = loop["knots"]
    out = []
    for i in range(len(knots)):
        a, b = knots[i], knots[(i + 1) % len(knots)]
        piece = flatten({"closed": False, "knots": [a, b]}, steps)[:-1]
        out.extend((p, said[i]) for p in piece)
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
    asked for; a door or a plain opening goes down to the floor, unless Drift has a sill for it. One
    Drift knows no height for gets a usual one."""
    window = opening["kind"] == "window"
    tall = opening.get("height") or (window_height if window else door_height)
    low = min(max(sill if window else opening.get("sill", 0.0), 0.0), height)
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


def around(ring):
    """The edges round a closed ring."""
    return list(zip(ring, ring[1:] + ring[:1]))


def crosses(p, q, a, b):
    """Whether two stretches cross, not only touch."""

    def turn(o, u, v):
        return (u[0] - o[0]) * (v[1] - o[1]) - (u[1] - o[1]) * (v[0] - o[0])

    return turn(p, q, a) * turn(p, q, b) < 0.0 and turn(a, b, p) * turn(a, b, q) < 0.0


def off(p, a, b):
    """How far a point is from a stretch."""
    x, y = b[0] - a[0], b[1] - a[1]
    t = ((p[0] - a[0]) * x + (p[1] - a[1]) * y) / ((x * x + y * y) or 1.0)
    t = min(max(t, 0.0), 1.0)
    return distance(p, (a[0] + t * x, a[1] + t * y))


def within(p, polygons):
    """Whether a point is inside an outline (its holes among the ``polygons``)."""
    inside = False
    for ring in polygons:
        for a, b in around(ring):
            if (a[1] > p[1]) != (b[1] > p[1]):
                inside ^= p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    return inside


def traced(at, edges):
    """Edges end to end as outlines, each with its holes, or None if they aren't clean ones."""
    after = dict(edges)
    if len(after) != len(edges):
        return None
    outer, holes = [], []
    while after:
        first, i = after.popitem()
        ring = [first]
        while i != first:
            ring.append(i)
            i = after.pop(i, None)
            if i is None:
                return None
        size = area([at[i] for i in ring])
        if abs(size) < SAME:
            return None
        (outer if size > 0.0 else holes).append(ring)
    out = [[ring] for ring in outer]
    for hole in holes:
        a, b = at[hole[0]], at[hole[1]]
        middle = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0)
        home = [loops for loops in out if within(middle, [[at[i] for i in loops[0]]])]
        if not home:
            return None
        min(home, key=lambda loops: area([at[i] for i in loops[0]])).append(hole)
    return out


def cut_off(at, loops, low):
    """Part an outline (with its holes) between the edges in ``low`` and the others: ``(outlines of
    those, outlines of the others, cuts)``, with a cut straight across the wall wherever one kind goes
    over into the other. None if that can't be done cleanly."""
    edges = [e for ring in loops for e in around(ring)]
    outline = [[at[i] for i in ring] for ring in loops]
    # Where low wall starts and stops, each with the point at the other end of the high wall there.
    starts, ends = {}, {}
    for ring in loops:
        round_ = around(ring)
        for before, e in zip(round_[-1:] + round_[:-1], round_):
            if before not in low and e in low:
                starts[e[0]] = before[0]
            elif before in low and e not in low:
                ends[e[0]] = e[1]
    cuts = []

    def fits(a, b):
        """Whether there is only wall between two points."""
        p, q = at[a], at[b]
        middle = ((p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0)
        return (
            a != b
            and within(middle, outline)
            and all(off(middle, at[c], at[d]) > 10.0 * SAME for c, d in edges)
            and not any(crosses(p, q, at[c], at[d]) for c, d in edges + cuts)
        )

    def order(pair):
        """First where a cut goes straight on along the high wall's face (so that goes through where
        two cross), then the shortest."""
        a, b = pair
        turns = b in corners(at, [starts[b], b, a]) or a in corners(at, [b, a, ends[a]])
        return turns, distance(at[a], at[b]), pair

    # Each stretch of low wall that stops goes on across the wall, to where one starts.
    for a, b in sorted(((a, b) for a in ends for b in starts), key=order):
        if not any(a == c or b == d for c, d in cuts) and fits(a, b):
            cuts.append((a, b))
    if len(cuts) != len(starts) or len(cuts) != len(ends):
        return None
    lower = traced(at, [e for e in edges if e in low] + cuts)
    higher = traced(at, [e for e in edges if e not in low] + [(b, a) for a, b in cuts])
    if not lower or not higher:
        return None
    return lower, higher, cuts


def parted(at, loops, tall, sides):
    """An outline (with its holes) in parts of one height each: ``[(loops, height)]``. ``tall`` says how
    high the wall at each edge is, and ``sides`` what its face is: both are told of the cuts too. What
    can't be parted is as high as its tallest wall."""
    heights = {tall[e] for ring in loops for e in around(ring)}
    if len(heights) == 1:
        return [(loops, heights.pop())]
    low = min(heights)
    found = cut_off(at, loops, {e for ring in loops for e in around(ring) if tall[e] == low})
    if found is None:
        return [(loops, max(heights))]
    lower, higher, cuts = found
    beside = {}
    for ring in loops:
        for before, e in zip(around(ring)[-1:] + around(ring)[:-1], around(ring)):
            beside[e[0]] = (before, e)
    for a, b in cuts:
        # The taller wall's face goes on over the lower one's end.
        (before, _), (_, after) = beside[b], beside[a]
        tall[(a, b)] = low
        tall[(b, a)] = min(tall[before], tall[after])
        sides[(b, a)] = sides.get(before, OUTSIDE)
    out = [(part, low) for part in lower]
    for part in higher:
        out += parted(at, part, tall, sides)
    return out


def without(spans, taken):
    """What is left of these stretches (each from, to) without those."""
    for low, high in taken:
        left = [(a, min(b, low)) for a, b in spans] + [(max(a, high), b) for a, b in spans]
        spans = sorted((a, b) for a, b in left if b - a >= SAME)
    return spans


def raise_walls(group, height, levels_of, tessellate, heights=None):
    """A run of walls as a solid ``height`` metres tall: ``(vertices, faces, slots, uvs)``, with
    what each face is (``OUTSIDE``…) and a UV for each of its corners.

    ``levels_of(opening)`` says where each opening starts and stops. ``tessellate(loops)``
    cuts an outline with holes into triangles, as triples of numbers into the loops' points
    end to end (Blender's ``mathutils.geometry.tessellate_polygon``). ``heights`` has those of walls
    that are as high as something else.
    """
    plan = Points()
    regions, parts = [], []
    # What the face over each edge is.
    sides = {}
    known = []

    def snap(z):
        """Heights this close are one."""
        for other in known:
            if abs(z - other) < SAME:
                return other
        known.append(z)
        return z

    snap(0.0)
    height = snap(height)
    heights = {wall: snap(h) for wall, h in (heights or {}).items()}

    def note(points, into):
        """What is said of the edges between points in a row."""
        for (p, said), (q, _) in zip(points, points[1:]):
            into[(plan.add(p), plan.add(q))] = said

    for region in group["regions"]:
        every = [region["outer"]] + region["holes"]
        loops = rings(plan, [flatten(loop) for loop in every])
        if not loops:
            continue
        regions.append(loops)
        for loop, letters in zip(every, region.get("faces") or [""] * len(every)):
            letters = letters or "o" * len(loop["knots"])
            points = told(loop, [INSIDE if c == "i" else OUTSIDE for c in letters])
            note(points + points[:1], sides)
        tall = {}
        for loop, of in zip(every, region.get("of", [])):
            points = told(loop, [heights.get(wall, height) for wall in of])
            note(points + points[:1], tall)
        if all(e in tall for r in loops for e in around(r)):
            parts += parted(plan.at, loops, tall, sides)
        else:
            parts.append((loops, max([heights.get(w, height) for w in region.get("walls", [])] or [height])))

    # What is solid over each edge, on the side it has on its left: what is solid on both sides
    # needs no face between.
    solid = {}
    for loops, tall in parts:
        for r in loops:
            for e in around(r):
                solid.setdefault(e, []).append([(0.0, tall)])
    gaps = []
    for opening in group["openings"]:
        tall = heights.get(opening.get("wall"), height)
        low, high = (snap(z) for z in levels_of(opening))
        if high - low < SAME:
            # Nothing left of it: the wall runs through.
            low = high = tall
        there, back = (plan.run(flatten(side)) for side in opening["sides"])
        for side, letter in zip(opening["sides"], opening.get("faces") or "oo"):
            note([(p, INSIDE if letter == "i" else OUTSIDE) for p in flatten(side)], sides)
        if len(there) < 2 or len(back) < 2:
            continue
        walls = [z for z in ((0.0, low), (high, tall)) if z[1] - z[0] >= SAME]
        shown = list(zip(there, there[1:])) + list(zip(back, back[1:]))
        jambs = [(there[-1], back[0]), (back[-1], there[0])]
        for e in shown + jambs:
            solid.setdefault(e, []).append(walls)
        gaps.append((there + back, shown + jambs, low, high, tall))

    # The jambs, as the walls' outline runs along them, and how high their openings' walls go.
    outline = {e for loops in regions for r in loops for e in around(r)}
    jambs = {(b, a): gap[4] for gap in gaps for a, b in gap[1] if (b, a) in outline}
    # Where a corner's upright is met part-way up.
    stops = {}
    for e, every in solid.items():
        for spans in every:
            for i in e:
                stops.setdefault(i, set()).update(z for span in spans for z in span)

    # The faces' edges round the walls, over the openings and not into them.
    faced = [e for loops in regions for r in loops for e in around(r) if e not in jambs]
    over = [e for gap in gaps for e in gap[1] if e in sides]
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

    def uprights(a, b, spans):
        """The faces over an edge that is solid for these stretches on its left."""
        beyond = solid.get((b, a), [])
        # (Walls drawn over each other each have all of theirs.)
        if len(beyond) == 1 and len(solid[(a, b)]) == 1:
            spans = without(spans, beyond[0])
        for low, high in spans:
            reveal = low < jambs.get((a, b), 0.0)
            upright(a, b, low, high, REVEAL if reveal else sides.get((a, b), OUTSIDE))

    def flat(polygons, z, up, slot=TOP):
        for p in polygons:
            p = list(p if up else reversed(p))
            faces.append([vertex(i, z) for i in p])
            slots.append(slot)
            uvs.append([plan.at[i] for i in p])

    for loops, tall in parts:
        for r in loops:
            for a, b in around(r):
                uprights(a, b, [(0.0, tall)])
        polygons = pieces(plan, loops, tessellate)
        flat(polygons, tall, True)
        flat(polygons, 0.0, False)
    for outline, edges, low, high, tall in gaps:
        for a, b in edges:
            uprights(a, b, [z for z in ((0.0, low), (high, tall)) if z[1] - z[0] >= SAME])
        if low >= SAME:
            flat([outline], 0.0, False)
            flat([outline], low, True, REVEAL)
        if tall - high >= SAME:
            flat([outline], high, False, REVEAL)
            flat([outline], tall, True)
    return vertices, faces, slots, uvs
