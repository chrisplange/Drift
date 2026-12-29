"""The model file for Drift, without Blender: python -m unittest discover integrations/blender/tests"""

import os
import re
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "drift_profiles"))

import obj  # noqa: E402

CORNERS = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)]
#: A tetrahedron, its faces looking out.
FACES = [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)]


def key(name, piece="", library=""):
    return (name, piece, library, "")


def solid(*materials):
    return [(CORNERS, FACES, list(materials) or [None] * 4)]


class ObjTest(unittest.TestCase):
    def test_the_file_starts_as_drift_knows_it_and_says_each_thing_once(self):
        text = obj.write("Plan.drift", {key("B"): solid(), key("A"): solid("Oak", None, "Ash", "Oak")})
        lines = text.split("\n")
        self.assertEqual(
            lines[:5], ["# Drift model 1", "# source: Plan.drift", "# unit: m", "# up: Z", "o A"]
        )
        self.assertEqual(lines[5:9], ["v 0 0 0", "v 0 1 0", "v 1 0 0", "v 0 0 1"])
        # Those without a material first; and B, after Oak, says that it has none.
        self.assertEqual(
            lines[9:16],
            ["f 1 3 4", "usemtl Ash", "f 3 2 4", "usemtl Oak", "f 1 2 3", "f 2 1 4", "o B"],
        )
        self.assertEqual(lines[20], "usemtl")
        self.assertEqual(lines[21], "f 5 6 7")

    def test_what_no_face_is_on_is_left_out(self):
        far = CORNERS + [(9.0, 9.0, 9.0)]
        text = obj.write("P", {key("A"): [(far, FACES, [None] * 4)], key("Line"): [(far, [], [])]})
        self.assertNotIn("v 9", text)
        self.assertNotIn("Line", text)
        nan = [(0.0, 0.0, float("nan"))] + CORNERS[1:]
        self.assertEqual(obj.write("P", {key("A"): [(nan, FACES[:2], [None] * 2)]}), "")

    def test_numbers_are_as_short_as_they_can_be(self):
        corners = [(100.0, -0.0000001, 0.5), (-20.25, 1e7, 1.0000004), (-0.0, -0.0, 0.000001)]
        text = obj.write("P", {key("A"): [(corners, [(0, 1, 2)], [None])]})
        self.assertEqual(
            text.split("\n")[5:8], ["v 100 0 0.5", "v -20.25 10000000 1", "v 0 0 0.000001"]
        )

    def test_the_limit_is_drifts(self):
        path = os.path.join(HERE, *[".."] * 3, "crates", "drift-io", "src", "model", "mesh.rs")
        with open(path, encoding="utf-8") as f:
            (most,) = re.findall(r"const MAX_TRIANGLES: usize = ([\d_]+);", f.read())
        self.assertEqual(obj.MOST, int(most))

    def test_names_are_different_and_one_line_each(self):
        names = obj.named(
            [key("Bed", "Leg"), key("Bed Leg"), key("a\nb\\"), key("a b"), key("No # 1"), key("\t"),
             key("Bed", library="x.blend"), key("Bed"), key("x" * 300), key("Bed (2)")]
        )
        self.assertEqual(len(set(names.values())), len(names))
        self.assertEqual(names[key("a b")], "a b")
        self.assertEqual(names[key("a\nb\\")], "a b (2)")
        self.assertEqual(names[key("No # 1")], "No 1")
        self.assertEqual(names[key("\t")], "Object")
        self.assertEqual((names[key("Bed")], names[key("Bed (2)")]), ("Bed", "Bed (2)"))
        self.assertLess(max(map(len, names.values())), 200)
        self.assertEqual(obj.named(reversed(list(names))), names, "whatever order they come in")

    def test_a_solid_inside_out_is_turned_and_an_open_one_is_not(self):
        inside = [f[::-1] for f in FACES]
        far = [(x + 100.0, y - 50.0, z) for x, y, z in CORNERS]
        self.assertEqual(obj.outward(far, FACES), FACES)
        self.assertEqual(obj.outward(far, inside), FACES)
        self.assertEqual(obj.outward(far, inside[:3]), inside[:3])
        self.assertEqual(obj.outward([], []), [])

    def test_only_rounding_is_the_same(self):
        self.assertTrue(obj.same("o A\nv 1 2 3\n", "o A\nv 1.000004 2 2.999999\n"))
        for other in ("o A\nv 1.1 2 3\n", "o B\nv 1 2 3\n", "o A\nv 1 2\n", "o A\nv 1 2 x\n", "o A\n"):
            self.assertFalse(obj.same("o A\nv 1 2 3\n", other), other)

    def test_the_file_is_put_in_place_whole_and_only_when_it_changes(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "Plan.drift-model.obj")
            self.assertTrue(obj.save(path, "v 1 2 3\n"))
            self.assertFalse(obj.save(path, "v 1 2 3.000001\n"))
            with mock.patch.object(obj.os, "replace", side_effect=PermissionError("open in Drift")):
                with self.assertRaises(PermissionError):
                    obj.save(path, "v 4 5 6\n")
            self.assertEqual(os.listdir(folder), ["Plan.drift-model.obj"])
            with open(path, "rb") as f:
                self.assertEqual(f.read(), b"v 1 2 3\n")
            with open(path, "wb") as f:
                f.write(b"\xff\xfe")
            self.assertTrue(obj.save(path, "v 4 5 6\n"))


if __name__ == "__main__":
    unittest.main()
