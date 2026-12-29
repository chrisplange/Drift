"""Walls raised from the link file, without Blender: python -m unittest discover integrations/blender/tests"""

import json
import os
import sys
import unittest
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "drift_profiles"))

import convert  # noqa: E402
import solids  # noqa: E402

FIXTURE = os.path.join(HERE, "fixtures", "Plan.drift-link.json")
HEIGHTS = os.path.join(HERE, "fixtures", "Heights.drift-link.json")
HEIGHT = 2.4
SILL = 0.9


def no_holes(loops):
    raise AssertionError("an outline with holes")


def bridged(loops):
    """What Blender's tessellate gives for the studio: its outline and one hole, both of four
    corners, as triangles between the two."""
    outer, hole = loops
    turn = min(range(4), key=lambda k: abs(hole[k][0] - outer[0][0]) + abs(hole[k][1] - outer[0][1]))
    inner = [4 + (turn - k) % 4 for k in range(4)]
    out = []
    for k in range(4):
        n = (k + 1) % 4
        out += [(k, n, inner[n]), (k, inner[n], inner[k])]
    return out


def faced(group, height=HEIGHT, sill=SILL, tessellate=no_holes):
    return solids.raise_walls(
        group, height, lambda o: solids.levels(o, height, sill), tessellate
    )


def raised(*args, **kwargs):
    return faced(*args, **kwargs)[:2]


def wall(points, faces=""):
    """A run of walls round these corners, with nothing cut out of it."""
    knots = [{"co": list(p), "left": list(p), "right": list(p)} for p in points]
    region = {"outer": {"closed": True, "knots": knots}, "holes": []}
    if faces:
        region["faces"] = [faces]
    return {"regions": [region], "openings": []}


def runs(raising, slot, on):
    """How far the UVs of the faces of a slot go each way, for those whose corners are all
    ``on``."""
    vertices, faces, slots, uvs = raising
    found = [
        uv
        for f, s, corners_ in zip(faces, slots, uvs)
        if s == slot and all(on(vertices[i]) for i in f)
        for uv in corners_
    ]
    us, vs = zip(*found)
    return (min(us), max(us)), (min(vs), max(vs))


def volume(vertices, faces):
    """The volume inside, by the divergence theorem (flat faces, any number of corners)."""
    total = 0.0
    for f in faces:
        a = vertices[f[0]]
        for i in range(1, len(f) - 1):
            b, c = vertices[f[i]], vertices[f[i + 1]]
            total += (
                a[0] * (b[1] * c[2] - b[2] * c[1])
                - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
            )
    return total / 6.0


def open_edges(faces):
    """Edges that aren't run exactly once each way: none for a closed, well turned surface."""
    runs = Counter()
    for f in faces:
        for a, b in zip(f, f[1:] + f[:1]):
            runs[(a, b)] += 1
    return [e for e, n in runs.items() if n != 1 or runs.get((e[1], e[0])) != 1]


def plan_area(group):
    return sum(
        solids.area(solids.flatten(loop))
        for region in group["regions"]
        for loop in [region["outer"]] + region["holes"]
    )


def shift_door(group, by):
    """Slide the front door (in the wall along y = 0) along its wall, as Drift would."""
    door = group["openings"][0]
    jambs = {round(k["co"][0], 6) for side in door["sides"] for k in side["knots"]}
    loops = [r["outer"] for r in group["regions"]] + door["sides"]
    for k in (k for loop in loops for k in loop["knots"]):
        if abs(k["co"][1]) < 0.11 and round(k["co"][0], 6) in jambs:
            for key in ("co", "left", "right"):
                k[key][0] += by


def corners(points):
    return {(round(x, 8), round(y, 8)) for x, y in points}


def gap_area(opening):
    there, back = (solids.flatten(s) for s in opening["sides"])
    return solids.area(there + back)


class SolidTest(unittest.TestCase):
    def setUp(self):
        self.data = convert.read_link(FIXTURE)
        self.house, self.bow, self.studio, _ = self.data["walls"]

    def expect(self, group, height, sill):
        solid = plan_area(group) * height
        for o in group["openings"]:
            low, high = solids.levels(o, height, sill)
            solid += gap_area(o) * (height - (high - low))
        return solid

    def test_a_house_is_one_closed_solid_of_the_right_volume(self):
        for height, sill in [(2.4, 0.9), (2.7, 0.3), (2.1, 0.9), (1.0, 0.9), (0.5, 0.9), (3.0, 0.0)]:
            with self.subTest(height=height, sill=sill):
                vertices, faces = raised(self.house, height, sill)
                self.assertEqual(open_edges(faces), [])
                self.assertAlmostEqual(
                    volume(vertices, faces), self.expect(self.house, height, sill), places=6
                )
                self.assertAlmostEqual(max(v[2] for v in vertices), height)
                self.assertAlmostEqual(min(v[2] for v in vertices), 0.0)

    def test_a_curved_wall_is_closed_round_its_window(self):
        vertices, faces = raised(self.bow)
        self.assertEqual(open_edges(faces), [])
        self.assertAlmostEqual(
            volume(vertices, faces), self.expect(self.bow, HEIGHT, SILL), places=6
        )

    def test_a_wall_face_has_uvs_as_long_and_as_tall_as_it_is(self):
        made = faced(wall([(0, 0), (5, 0), (5, 0.2), (0, 0.2)]))
        (left, right), (low, high) = runs(made, solids.OUTSIDE, lambda p: p[1] == 0.0)
        self.assertAlmostEqual(right - left, 5.0)
        self.assertEqual((low, high), (0.0, HEIGHT))
        for group, tessellate in ((self.house, no_holes), (self.bow, no_holes)):
            vertices, faces, slots, uvs = faced(group, tessellate=tessellate)
            self.assertTrue(len(vertices) and len(faces) == len(slots) == len(uvs))
            for f, uv in zip(faces, uvs):
                # As big and the same way round as the face, with nothing stretched.
                self.assertEqual(len(f), len(uv))
                for i in range(len(f)):
                    p, q = vertices[f[i - 1]], vertices[f[i]]
                    real = sum((a - b) ** 2 for a, b in zip(p, q)) ** 0.5
                    self.assertAlmostEqual(solids.distance(uv[i - 1], uv[i]), real)

    def test_uvs_go_on_over_openings_and_round_curves(self):
        """Each point of a wall face has one place in its texture, but at the one corner it is
        measured from."""
        for group in (self.house, self.bow):
            vertices, faces, slots, uvs = faced(group)
            at = {}
            for f, slot, uv in zip(faces, slots, uvs):
                if slot in (solids.OUTSIDE, solids.INSIDE):
                    for i, (u, v) in zip(f, uv):
                        self.assertEqual(v, vertices[i][2])
                        at.setdefault(vertices[i][:2], set()).add(round(u, 6))
            seams = [p for p, us in at.items() if len(us) > 1]
            # The house has a way round outside and one in each room.
            self.assertEqual(len(seams), 3 if group is self.house else 1)
        # Along the curved wall's outer face, all of it.
        made = faced(self.bow)
        outer = lambda p: (p[0] - 7.0) ** 2 + p[1] ** 2 > 2.05**2  # noqa: E731
        (left, right), _ = runs(made, solids.OUTSIDE, outer)
        self.assertAlmostEqual(right - left, 2.075 * 3.14159265 / 2.0, delta=5e-3)

    def test_uvs_stay_where_they_are_when_a_door_moves(self):
        def outside(group):
            vertices, faces, slots, uvs = faced(group)
            out = {}
            for f, slot, uv in zip(faces, slots, uvs):
                if slot == solids.OUTSIDE:
                    for i, (u, _) in zip(f, uv):
                        out.setdefault(tuple(round(x, 6) for x in vertices[i][:2]), set()).add(round(u, 6))
            return out

        moved = json.loads(json.dumps(self.house))
        shift_door(moved, 0.3)
        self.assertEqual(open_edges(raised(moved)[1]), [])
        was, now = outside(self.house), outside(moved)
        both = set(was) & set(now)
        self.assertGreaterEqual(len(both), 4)
        self.assertEqual({p: was[p] for p in both}, {p: now[p] for p in both})
        self.assertNotEqual(set(was), set(now))

    def test_each_face_is_of_a_slot(self):
        area_of = lambda vs, f: volume([(*p[:2], 1.0) for p in vs], [f]) * 3.0  # noqa: E731
        vertices, faces, slots, _ = faced(self.house)
        sizes = Counter()
        for f, slot in zip(faces, slots):
            a, b = vertices[f[0]], vertices[f[1]]
            if len({vertices[i][2] for i in f}) == 1:
                self.assertIn(slot, (solids.TOP, solids.REVEAL))
                sizes[slot] += abs(area_of(vertices, f))
            else:
                x, y = zip(*(vertices[i][:2] for i in f))
                z = [vertices[i][2] for i in f]
                wide = ((max(x) - min(x)) ** 2 + (max(y) - min(y)) ** 2) ** 0.5
                sizes[slot] += wide * (max(z) - min(z))
        round_, inner = 2.0 * (5.2 + 4.2), 2.0 * (2.85 + 3.8) + 2.0 * (1.85 + 3.8)
        cut = 0.9 * 2.1 + 1.2 * 1.2
        self.assertAlmostEqual(sizes[solids.OUTSIDE], round_ * HEIGHT - cut)
        self.assertAlmostEqual(sizes[solids.INSIDE], inner * HEIGHT - cut - 2.0 * 0.8 * 2.1)
        door = lambda w, t, h: 2.0 * t * h + w * t  # noqa: E731
        reveals = door(0.9, 0.2, 2.1) + door(0.8, 0.1, 2.1) + door(1.2, 0.2, 1.2) + 1.2 * 0.2
        self.assertAlmostEqual(sizes[solids.REVEAL], reveals)
        plan = 18.0 * 0.2 + 3.8 * 0.1
        self.assertAlmostEqual(sizes[solids.TOP], 2.0 * plan - 0.9 * 0.2 - 0.8 * 0.1)
        # The letters go by piece, and a file without them has all its faces outside.
        square = [(0, 0), (5, 0), (5, 1), (0, 1)]
        _, _, slots, _ = faced(wall(square, "oioo"))
        self.assertEqual(slots[:4], [solids.OUTSIDE, solids.INSIDE, solids.OUTSIDE, solids.OUTSIDE])
        for region in self.house["regions"]:
            del region["faces"]
        for o in self.house["openings"]:
            del o["faces"]
        _, _, slots, _ = faced(self.house)
        self.assertNotIn(solids.INSIDE, slots)
        self.assertIn(solids.REVEAL, slots)

    def test_openings_start_and_stop_where_they_should(self):
        door = {"kind": "door", "height": 2.1}
        window = {"kind": "window", "height": 1.2}
        self.assertEqual(solids.levels(door, 2.4, 0.9), (0.0, 2.1))
        self.assertEqual(solids.levels(door, 2.0, 0.9), (0.0, 2.0))
        low, high = solids.levels(window, 2.4, 0.9)
        self.assertAlmostEqual(low, 0.9)
        self.assertAlmostEqual(high, 2.1)
        # A height Drift doesn't know.
        self.assertEqual(solids.levels({"kind": "opening"}, 2.4, 0.9), (0.0, 2.1))
        # A window over the top of the wall.
        self.assertEqual(solids.levels(window, 0.5, 0.9), (0.5, 0.5))

    def test_a_jamb_the_outline_does_not_meet_is_closed_off(self):
        group = json.loads(json.dumps(self.house))
        for side in group["openings"][0]["sides"]:
            for k in side["knots"]:
                k["co"][1] -= 5.0
                k["left"][1] -= 5.0
                k["right"][1] -= 5.0
        _, faces = raised(group)
        self.assertEqual(open_edges(faces), [])

    def test_a_room_is_a_sheet_the_size_drift_says(self):
        for room, size in zip(self.data["rooms"], (2.85 * 3.8, 1.85 * 3.8, 23.03125, 2.875 * 4.75)):
            outline = room["outline"]
            loops = [solids.flatten(r) for r in [outline["outer"]] + outline["holes"]]
            for up, z in ((True, 0.0), (False, HEIGHT)):
                vertices, faces = solids.sheet(loops, z, up, bridged)
                self.assertEqual({v[2] for v in vertices}, {z})
                made = sum(solids.area([vertices[i][:2] for i in f]) for f in faces)
                self.assertAlmostEqual(made, size if up else -size, delta=1e-6)

    def test_nothing_is_made_of_an_outline_with_nothing_in_it(self):
        self.assertEqual(solids.sheet([[(0, 0), (1, 0), (1, 0)]], 0.0, True, no_holes), ([], []))

    def test_a_doorway_meets_the_floors_and_the_wall(self):
        """Under each door, what the wall leaves open and the rooms stop at, corner for corner."""
        wall = corners(
            p for r in self.house["regions"] for p in solids.flatten(r["outer"])
        )
        door = self.house["openings"][1]
        self.assertEqual(door["rooms"], [r["id"] for r in self.data["rooms"][:2]])
        patch = corners(p for side in door["sides"] for p in solids.flatten(side))
        self.assertEqual(len(patch), 4)
        self.assertLessEqual(patch, wall)
        # On the kitchen's side its edge is on the room's (x = 2.95), on the bedroom's at 3.05.
        self.assertEqual({x for x, _ in patch}, {2.95, 3.05})

    def test_straight_pieces_stay_whole_and_curves_are_cut(self):
        rug = next(c for c in self.data["curves"] if c["layer"] == "l1")["loops"][0]
        points = solids.flatten(rug)
        self.assertEqual(len(points), 8 * solids.STEPS)
        for x, y in points:
            self.assertAlmostEqual(((x - 1.5) ** 2 + (y - 2.0) ** 2) ** 0.5, 0.6, delta=1e-5)
        bed = self.data["blocks"][0]["sets"][0]["loops"][0]
        self.assertEqual(len(solids.flatten(bed)), 4)
        points, edges = solids.outlines([bed, dict(bed, closed=False)])
        self.assertEqual(len(points), 8)
        self.assertEqual(edges, [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7)])


class HeightsTest(unittest.TestCase):
    """Walls of different heights, joined: as Drift writes them."""

    def setUp(self):
        self.data = convert.read_link(HEIGHTS)
        self.house, self.cross = self.data["walls"]

    def raised(self, group, height=2.7, heights=None):
        heights = group["heights"] if heights is None else heights
        tall = lambda o: heights.get(o["wall"], height)  # noqa: E731
        return solids.raise_walls(
            group,
            height,
            lambda o: solids.levels(o, tall(o), o.get("sill", SILL)),
            no_holes,
            heights,
        )

    def tops(self, made):
        """How much of the top is at each height."""
        vertices, faces, slots, _ = made
        out = Counter()
        for f, slot in zip(faces, slots):
            z = {round(vertices[i][2], 6) for i in f}
            size = solids.area([vertices[i][:2] for i in f])
            if slot == solids.TOP and len(z) == 1 and size > 0.0:
                out[z.pop()] += size
        return out

    def test_joined_walls_each_have_their_own_height(self):
        made = self.raised(self.house)
        vertices, faces = made[:2]
        self.assertEqual(open_edges(faces), [])
        tops = self.tops(made)
        self.assertEqual(set(tops), {2.7, 1.1, 1.8, 0.9, 0.6})
        self.assertAlmostEqual(tops[2.7], 18.0 * 0.2)
        # The counter, face to face, its door cut to the top of it.
        self.assertAlmostEqual(tops[1.1], (3.8 - 0.8) * 0.1)
        # The garden walls, parted along the mitre.
        self.assertAlmostEqual(tops[1.8], 0.15 * 2.9)
        self.assertAlmostEqual(tops[0.9], 0.15 * 3.0)
        solid = sum(z * size for z, size in tops.items())
        solid -= 0.9 * 0.2 * 2.1 + 1.2 * 0.2 * 1.2
        self.assertAlmostEqual(volume(vertices, faces), solid)

    def test_the_taller_of_two_that_cross_goes_through(self):
        for low, arms in (("w7", 0.1 * 3.8), ("w6", 0.2 * 3.9)):
            made = self.raised(self.cross, heights={low: 1.0})
            self.assertEqual(open_edges(made[1]), [])
            tops = self.tops(made)
            self.assertAlmostEqual(tops[1.0], arms)
            self.assertAlmostEqual(tops[2.7], 4.0 * 0.2 + 3.8 * 0.1 - arms)

    def test_a_step_between_heights_is_a_face_of_the_taller_wall(self):
        vertices, faces, slots, uvs = self.raised(self.house)
        steps = [
            (f, slot, uv) for f, slot, uv in zip(faces, slots, uvs)
            if {round(vertices[i][0], 6) for i in f} == {5.1}
            and all(1.92 < vertices[i][1] < 2.08 for i in f)
        ]
        ((face, slot, uv),) = steps
        self.assertEqual({round(vertices[i][2], 6) for i in face}, {1.8, 2.7})
        self.assertEqual(slot, solids.OUTSIDE)
        self.assertAlmostEqual(max(u for u, _ in uv) - min(u for u, _ in uv), 0.15)

    def test_any_heights_make_a_closed_solid(self):
        import itertools

        walls = self.house["walls"]
        plan = plan_area(self.house) + gap_area(self.house["openings"][0])
        self.assertGreater(plan, 0.0)
        for some in itertools.product((1.0, 1.0 + 1e-7, 2.7, 4.0), repeat=len(walls)):
            heights = dict(zip(walls, some))
            vertices, faces = self.raised(self.house, heights=heights)[:2]
            self.assertEqual(open_edges(faces), [], heights)
            self.assertGreater(volume(vertices, faces), 0.0)
        # All one height is what it is without any.
        same = self.raised(self.house, heights=dict.fromkeys(walls, 2.7))
        self.assertEqual(same, self.raised(self.house, heights={}))

    def test_what_cannot_be_parted_is_as_high_as_its_tallest_wall(self):
        for region in self.house["regions"]:
            del region["of"]
        made = self.raised(self.house)
        self.assertEqual(open_edges(made[1]), [])
        self.assertEqual(set(self.tops(made)), {2.7})
        # Low walls all over the place, as no plan has them.
        square = wall([(0, 0), (5, 0), (5, 1), (0, 1)])
        square["regions"][0].update(walls=["w1", "w2"], of=[["w1", "w2", "w1", "w2"]])
        made = self.raised(square, heights={"w1": 1.0, "w2": 2.0})
        self.assertEqual(open_edges(made[1]), [])

    def test_a_door_can_have_a_step(self):
        door = self.house["openings"][0]
        self.assertEqual(solids.levels(door, 2.7, 0.9), (0.15, 2.25))


class LinkFileTest(unittest.TestCase):
    def text(self):
        with open(FIXTURE, encoding="utf-8") as f:
            return f.read()

    def test_the_two_kinds_are_told_apart(self):
        self.assertTrue(convert.is_link(FIXTURE))
        self.assertFalse(convert.is_link(os.path.join(HERE, "fixtures", "Trim.drift-profiles.json")))
        with self.assertRaises(convert.ProfileError):
            convert.parse(self.text())

    def test_bad_files_are_refused(self):
        good = json.loads(self.text())
        with self.assertRaisesRegex(convert.ProfileError, "update"):
            convert.parse_link(json.dumps(dict(good, version=convert.LINK_VERSION + 1)))
        for key in ("layers", "curves", "blocks", "copies", "walls"):
            data = dict(good)
            del data[key]
            with self.assertRaises(convert.ProfileError):
                convert.parse_link(json.dumps(data))
        door = good["walls"][0]["openings"][0]
        for change in (
            {"rooms": {}},
            {"rooms": [dict(good["rooms"][0], id=1)]},
            {"rooms": [dict(good["rooms"][0], outline={"holes": []})]},
            {"walls": [dict(good["walls"][0], openings=[dict(door, rooms="h1")])]},
            {"walls": [dict(good["walls"][0], openings=[dict(door, symbol={"family": "door.single"})])]},
            {"held": [3]},
            {"marks": {}},
            {"marks": [dict(good["marks"][0], points=[])]},
            {"marks": [dict(good["marks"][0], points=[[1.0]])]},
            {"marks": [dict(good["marks"][1], looks=[{"label": "A"}])]},
            {"marks": [dict(good["marks"][1], looks=[{"angle": 0.0, "view": 2}])]},
            {"layers": [dict(good["layers"][1], color=[200, 80])]},
            {"walls": [dict(good["walls"][0], fill="red")]},
            {"walls": [dict(good["walls"][0], openings=[dict(door, faces="io?")])]},
            {"walls": [dict(good["walls"][0], regions=[dict(good["walls"][0]["regions"][0], faces=["i"])])]},
            {"wall_height": "2.7"},
            {"wall_height": 0.0},
            {"wall_height": float("nan")},
            {"walls": [dict(good["walls"][0], heights=[1.1])]},
            {"walls": [dict(good["walls"][0], heights={"w1": -1.0})]},
            {"walls": [dict(good["walls"][0], heights={"w1": float("inf")})]},
            {"walls": [dict(good["walls"][0], regions=[dict(good["walls"][0]["regions"][0], walls="w1")])]},
            {"walls": [dict(good["walls"][0], regions=[dict(good["walls"][0]["regions"][0], of=[["w1"]])])]},
            {"walls": [dict(good["walls"][0], openings=[dict(door, sill=-0.1)])]},
            {"walls": [dict(good["walls"][0], openings=[dict(door, sill=True)])]},
        ):
            with self.assertRaises(convert.ProfileError):
                convert.parse_link(json.dumps(dict(good, **change)))
        good["walls"][0]["regions"][0]["outer"]["knots"] = []
        with self.assertRaises(convert.ProfileError):
            convert.parse_link(json.dumps(good))

    def test_a_file_from_before_rooms_and_symbols_is_read(self):
        old = json.loads(self.text())
        del old["rooms"]
        del old["marks"]
        for group in old["walls"]:
            group.pop("fill", None)
            for region in group["regions"]:
                del region["faces"]
            for o in group["openings"]:
                del o["faces"]
                o.pop("rooms", None)
                o.pop("symbol", None)
        self.assertEqual(convert.parse_link(json.dumps(old)), old)

    def test_marks_are_read(self):
        marks = convert.read_link(FIXTURE)["marks"]
        self.assertEqual([(m["kind"], len(m["points"]), len(m["looks"])) for m in marks], [
            ("section", 2, 1),
            ("section", 4, 1),
            ("elevation", 1, 2),
        ])

    def test_the_file_browser_shows_link_files(self):
        import fnmatch

        self.assertLessEqual(len(convert.LINK_FILTER_GLOB), 15)
        self.assertTrue(fnmatch.fnmatch(os.path.basename(FIXTURE), convert.LINK_FILTER_GLOB))


if __name__ == "__main__":
    unittest.main()
