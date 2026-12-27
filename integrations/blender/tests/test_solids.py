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
HEIGHT = 2.4
SILL = 0.9


def no_holes(loops):
    raise AssertionError("an outline with holes")


def raised(group, height=HEIGHT, sill=SILL, tessellate=no_holes):
    return solids.raise_walls(
        group, height, lambda o: solids.levels(o, height, sill), tessellate
    )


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


def gap_area(opening):
    there, back = (solids.flatten(s) for s in opening["sides"])
    return solids.area(there + back)


class SolidTest(unittest.TestCase):
    def setUp(self):
        self.data = convert.read_link(FIXTURE)
        self.house, self.bow = self.data["walls"]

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
        good["walls"][0]["regions"][0]["outer"]["knots"] = []
        with self.assertRaises(convert.ProfileError):
            convert.parse_link(json.dumps(good))

    def test_the_file_browser_shows_link_files(self):
        import fnmatch

        self.assertLessEqual(len(convert.LINK_FILTER_GLOB), 15)
        self.assertTrue(fnmatch.fnmatch(os.path.basename(FIXTURE), convert.LINK_FILTER_GLOB))


if __name__ == "__main__":
    unittest.main()
