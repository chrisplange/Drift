"""The model file for Drift, without Blender: python -m unittest discover integrations/blender/tests"""

import json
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
        things = {key("B"): solid(), key("A"): solid("Oak", None, "Ash", "Oak")}
        text = obj.write("House.blend", things)
        lines = text.split("\n")
        self.assertEqual(
            lines[:5], ["# Drift model 1", "# source: House.blend", "# unit: m", "# up: Z", "o A"]
        )
        # A plan's model says which of its objects are the plan's own, if only that none is.
        of_plan = obj.write("Plan.drift", things).split("\n")
        self.assertEqual(of_plan[1], "# source: Plan.drift")
        self.assertEqual(of_plan[4], "# own: []")
        self.assertEqual(of_plan[5:], lines[4:])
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


def camera(name="South", **said):
    """One that looks north from 9 m south of the origin, at a frame 10 m by 4 m, 1.5 m up."""
    looks = {
        "name": name,
        "at": (0.5, -9.0, 1.5),
        "right": (1.0, 0.0, 0.0),
        "up": (0.0, 0.0, 1.0),
        "toward": (0.0, -1.0, 0.0),
        "width": 10.0,
        "height": 4.0,
        "near": 0.1,
        "far": 20.0,
    }
    return {**looks, **said}


def moved(by):
    return [([tuple(c + d for c, d in zip(p, by)) for p in CORNERS], FACES, [None] * 4)]


class Cameras(unittest.TestCase):
    def test_a_view_is_a_line_after_the_first_ones_that_nothing_else_reads(self):
        text = obj.write("House.blend", {key("Wall"): solid()}, [camera(), camera("Above")])
        lines = text.split("\n")
        self.assertEqual(lines[:4], obj.HEAD.format("House.blend").split("\n")[:4])
        self.assertTrue(all(line.startswith("#") for line in lines[:6]) and lines[6] == "o Wall")
        said = [json.loads(line[len(obj.CAMERA) :]) for line in lines[4:6]]
        self.assertEqual([c["name"] for c in said], ["Above", "South"])
        south = said[1]
        self.assertEqual(set(south), {*obj.CAMERA_SAYS, "name"})
        self.assertEqual(south["at"], [0.5, -9, 1.5])
        self.assertEqual((south["width"], south["height"]), (10, 4))
        self.assertEqual((south["near"], south["far"]), (0.1, 20))
        # Without one, the file is as it was before there were any.
        self.assertEqual(
            obj.write("House.blend", {key("Wall"): solid()}),
            "".join(line + "\n" for line in lines[:4] + lines[6:-1]),
        )

    def test_drifts_own_objects_are_named_after_the_cameras(self):
        things = {
            ("Walls", "", "", "", "drift"): solid(),
            ("D01", "Leaf", "", "", "drift"): solid(),
            ("Roof", "", "", "", ""): solid(),
            key("Stair"): solid(),
            ("Gone", "", "", "", "drift"): [],
        }
        lines = obj.write("Plan.drift", things, [camera()]).split("\n")
        self.assertTrue(lines[4].startswith(obj.CAMERA))
        self.assertEqual(lines[5], obj.OWN + '["D01 Leaf", "Walls"]')
        self.assertEqual(lines[6], "o D01 Leaf")
        # Where nothing is Drift's, there is no such line.
        text = obj.write("House.blend", {key("Roof"): solid()})
        self.assertNotIn(obj.OWN, text)

    def test_the_same_camera_writes_the_same_line(self):
        a = obj.camera_line(camera(at=(0.1 + 0.2, -0.0, 1e-9)), "South")
        b = obj.camera_line(camera(at=(0.3, 0.0, 0.0)), "South")
        self.assertEqual(a, b)
        self.assertNotIn("-0,", a)
        self.assertTrue(a.endswith("\n") and a.count("\n") == 1)
        # A name is on one line, and two that come out the same are told apart.
        lines = obj.camera_lines([camera("Cam\nA"), camera("Cam A"), camera("#")])
        names = [json.loads(line[len(obj.CAMERA) :])["name"] for line in lines]
        self.assertEqual(sorted(names), ["Cam A", "Cam A (2)", "Camera"])
        self.assertFalse(obj.same(obj.write("s", {key("W"): solid()}, [camera()]),
                                  obj.write("s", {key("W"): solid()}, [camera(width=11.0)])))

    def test_only_what_a_limiting_camera_may_see_goes_and_goes_whole(self):
        things = {
            key("Before"): moved((0.0, 0.0, 1.0)),
            key("Beside"): moved((7.0, 0.0, 1.0)),
            key("Across"): moved((5.2, 0.0, 1.0)),
            key("Above"): moved((0.0, 0.0, 4.0)),
            key("Behind"): moved((0.0, -12.0, 1.0)),
            key("Far"): moved((0.0, 12.0, 1.0)),
            key("Two"): moved((0.0, 0.0, 1.0)) + moved((40.0, 0.0, 1.0)),
        }
        seen = obj.limited(things, [camera()])
        self.assertEqual({k[0] for k in seen}, {"Before", "Across", "Two"})
        # Whole: the piece of it that is out of sight too, and one that only reaches in.
        self.assertEqual(seen[key("Two")], things[key("Two")])
        self.assertEqual(seen[key("Across")], things[key("Across")])
        # What any of several sees; and with none, everything.
        east = camera("East", at=(7.5, 0.0, 1.5), width=2.0)
        both = obj.limited(things, [camera(), east])
        self.assertEqual({k[0] for k in both}, {"Before", "Across", "Two", "Beside"})
        self.assertIs(obj.limited(things, []), things)
        self.assertEqual(obj.limited(things, [camera(far=0.5)]), {})
        self.assertFalse(obj.in_sight(camera(), []))


if __name__ == "__main__":
    unittest.main()
