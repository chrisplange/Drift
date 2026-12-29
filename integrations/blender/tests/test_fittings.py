"""Simple doors and windows, without Blender: python -m unittest discover integrations/blender/tests"""

import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "drift_profiles"))

import convert  # noqa: E402
import fittings  # noqa: E402
from test_solids import FIXTURE, open_edges, volume  # noqa: E402

DOORS = ["door." + f for f in ("single", "double", "french", "pocket", "bypass", "bifold", "exterior")]


class FittingTest(unittest.TestCase):
    def setUp(self):
        data = convert.read_link(FIXTURE)
        self.openings = {o["mark"]: o for w in data["walls"] for o in w["openings"]}

    def named(self, mark, **symbol):
        o = self.openings[mark]
        return dict(o, symbol=dict(o["symbol"], **symbol))

    def parts(self, opening, tall):
        return [b[0] for b in fittings.fitting(opening, tall)]

    def test_a_door_has_a_frame_and_its_leaves_and_a_window_a_pane(self):
        self.assertEqual(self.parts(self.openings["D01"], 2.1), ["frame"] * 3 + ["leaf"])
        self.assertEqual(self.parts(self.openings["D03"], 2.1), ["frame"] * 3 + ["leaf"] * 2)
        self.assertEqual(self.parts(self.openings["W01"], 1.2), ["frame"] * 4 + ["pane"])
        # Its sizes: a leaf 840 mm wide between 30 mm jambs, less the room round it.
        *_, (_, lo, hi) = fittings.fitting(self.openings["D01"], 2.1)
        self.assertAlmostEqual(hi[0] - lo[0], 0.84 - 2 * fittings.ROOM)
        self.assertAlmostEqual(lo[0], 0.03 + fittings.ROOM)
        self.assertAlmostEqual(hi[2], 2.1 - 0.03 - fittings.ROOM)
        # The double door's jambs are 150 mm deep, in the middle of a wall of 250.
        _, lo, hi = fittings.fitting(self.openings["D03"], 2.1)[0]
        self.assertAlmostEqual(lo[1], 0.05)
        self.assertAlmostEqual(hi[1], 0.2)

    def test_there_is_nothing_in_a_plain_or_a_cased_opening(self):
        self.assertEqual(fittings.fitting(self.openings["O01"], 2.1), [])
        cased = dict(self.named("D01", family="opening.cased"), kind="opening")
        self.assertEqual(fittings.fitting(cased, 2.1), [])

    def test_every_family_is_in_its_gap_and_nothing_in_it_overlaps(self):
        cases = [(self.named(m, family=f), 2.1) for m in ("D01", "D02", "D03") for f in DOORS]
        cases += [(self.openings[m], tall) for m in ("W01", "W02") for tall in (1.2, 0.2)]
        # (Jambs deeper than the wall, a leaf as wide as the cut, and hardly any height.)
        cases += [(self.named("D01", jamb=[0.0, 0.5], leaf=0.9), 2.1), (self.openings["D01"], 0.02)]
        for opening, tall in cases:
            (x0, x1), (y0, y1) = fittings.reach(opening)
            boxes = fittings.fitting(opening, tall)
            self.assertTrue(boxes)
            for _, lo, hi in boxes:
                for v, least, most in zip(lo + hi, (x0, y0, 0.0) * 2, (x1, y1, tall) * 2):
                    self.assertTrue(least - 1e-9 <= v <= most + 1e-9, (opening["symbol"], lo, hi))
            for i, (_, a, b) in enumerate(boxes):
                for _, c, d in boxes[i + 1 :]:
                    shared = [min(b[k], d[k]) - max(a[k], c[k]) for k in range(3)]
                    self.assertLess(min(shared), 1e-9, (opening["symbol"]["family"], a, b, c, d))
            vertices, faces, parts = fittings.surface(boxes)
            self.assertEqual(open_edges(faces), [])
            self.assertEqual(len(parts), len(faces))
            size = sum(
                (b[0] - a[0]) * (b[1] - a[1]) * (b[2] - a[2]) for _, a, b in boxes
            )
            self.assertAlmostEqual(volume(vertices, faces), size)

    def test_a_curved_walls_gap_is_shallower_than_the_wall_at_its_ends(self):
        # (Its frame is along the chord of the inner face, the arc bulging away into the wall.)
        (x0, x1), (y0, y1) = fittings.reach(self.openings["W02"])
        width = self.openings["W02"]["symbol"]["width"]
        self.assertAlmostEqual((x0 + x1) / 2.0, width / 2.0)
        self.assertLess(x0, 0.0)
        self.assertAlmostEqual(y0, 0.0)


if __name__ == "__main__":
    unittest.main()
