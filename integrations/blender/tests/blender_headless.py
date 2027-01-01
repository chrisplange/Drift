"""The add-on in a real Blender, without a window:

    blender --background --factory-startup --python-exit-code 1 --python integrations/blender/tests/blender_headless.py

Any Python with the ``bpy`` module (``pip install bpy``) runs it too. ``run_headless.py``
beside this does so for CI, going by the verdict this ends with as well as the exit code.

Imports the profiles fixture, sweeps a rail with one profile and lathes the other, rewrites the file as
Drift would on saving, and checks that Auto-reload changes the curves in place: the sweep's
bevel object, the Screw modifier and the transforms survive, and the swept shape follows. Then
the same for a whole plan: its walls, block copies and curves.
"""

import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
import traceback

import bpy
from mathutils import Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))

import drift_profiles  # noqa: E402
from drift_profiles import (  # noqa: E402
    convert,
    curves,
    frames,
    materials,
    model,
    obj as objs,
    openings,
    plan,
    source,
    storeys,
    ui,
)

FIXTURE = os.path.join(HERE, "fixtures", "Trim.drift-profiles.json")
PLAN = os.path.join(HERE, "fixtures", "Plan.drift-link.json")
MODEL = os.path.join(HERE, "fixtures", "Plan.drift-model.obj")
HEIGHTS = os.path.join(HERE, "fixtures", "Heights.drift-link.json")
OPEN_IN_BLENDER = os.path.join(
    HERE, "..", "..", "..", "crates", "drift-app", "src", "app", "open_in_blender.py"
)


def extent(obj):
    """The evaluated object's size along each axis."""
    dg = bpy.context.evaluated_depsgraph_get()
    dg.update()
    ev = obj.evaluated_get(dg)
    mesh = ev.to_mesh()
    try:
        vs = [v.co for v in mesh.vertices]
        assert vs, "{} has no mesh".format(obj.name)
        return [max(v[i] for v in vs) - min(v[i] for v in vs) for i in range(3)]
    finally:
        ev.to_mesh_clear()


def rewrite(path, change):
    """Change the file as Drift saving would, with a later modification time."""
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    change(data)
    before = os.stat(path).st_mtime_ns
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f)
    os.utime(path, ns=(before + 2_000_000_000, before + 2_000_000_000))


def scaled(profile, k):
    for loop in profile["loops"]:
        for knot in loop["knots"]:
            for key in ("co", "left", "right"):
                knot[key] = [v * k for v in knot[key]]


def run():
    drift_profiles.register()
    try:
        tmp = tempfile.mkdtemp()
        path = os.path.join(tmp, "Trim.drift-profiles.json")
        shutil.copy(FIXTURE, path)
        ctx = bpy.context

        crown, vase = ui.import_profiles(ctx, path, {"b2": "XY", "b3": "XZ"})
        assert (crown.name, vase.name) == ("Crown", "Vase"), (crown.name, vase.name)
        assert crown.data.dimensions == "2D" and crown.data.fill_mode == "BOTH"
        assert [s.use_cyclic_u for s in crown.data.splines] == [True, True]
        assert [s.use_cyclic_u for s in vase.data.splines] == [False]
        assert abs(max(p.co.x for p in crown.data.splines[0].bezier_points) - 0.04) < 1e-6
        assert abs(max(p.co.z for p in vase.data.splines[0].bezier_points) - 0.12) < 1e-6

        # A rail swept with the moulding, and the vase lathed.
        rail_curve = bpy.data.curves.new("Rail", "CURVE")
        rail_curve.dimensions = "3D"
        spline = rail_curve.splines.new("POLY")
        spline.points.add(1)
        spline.points[0].co = (0.0, 0.0, 0.0, 1.0)
        spline.points[1].co = (1.0, 0.0, 0.0, 1.0)
        rail_curve.bevel_mode = "OBJECT"
        rail_curve.bevel_object = crown
        rail = bpy.data.objects.new("Rail", rail_curve)
        ctx.collection.objects.link(rail)
        screw = vase.modifiers.new("Screw", "SCREW")
        screw.axis = "Z"
        crown.location = (1.0, 2.0, 3.0)
        crown_data = crown.data

        swept = extent(rail)
        lathed = extent(vase)
        # The rail's section is the 40 × 30 mm moulding; the vase is 2 × (40 + 60) mm across.
        assert abs(max(swept[1], swept[2]) - 0.04) < 1e-3, swept
        assert abs(lathed[0] - 0.2) < 1e-3, lathed

        # Importing turned Auto-reload on. Nothing changed: it leaves them be.
        assert ctx.scene.drift_auto_reload
        assert curves.changed() == [], curves.changed()

        # Drift saves: the moulding twice the size, the vase renamed.
        def edit(data):
            scaled(data["profiles"][0], 2.0)
            data["profiles"][1]["name"] = "Urn"

        rewrite(path, edit)
        assert sorted(o.name for o in curves.changed()) == ["Crown", "Vase"]
        ui.auto_reload()
        assert curves.changed() == []
        # Updated in place: the same objects and curves, still used the same way.
        assert rail_curve.bevel_object == crown, rail_curve.bevel_object
        assert crown.data == crown_data
        assert tuple(crown.location) == (1.0, 2.0, 3.0)
        assert vase.modifiers.get("Screw") is not None
        assert vase.name == "Urn", vase.name
        assert abs(max(p.co.x for p in crown.data.splines[0].bezier_points) - 0.08) < 1e-6
        swept_after = extent(rail)
        assert abs(max(swept_after[1], swept_after[2]) - 0.08) < 1e-3, swept_after

        # Unmarked in Drift: kept, and flagged.
        rewrite(path, lambda data: data["profiles"].pop())
        ui.auto_reload()
        assert vase.get(curves.MISSING) is True, dict(vase.items())
        assert crown.get(curves.MISSING) is False
        assert len(vase.data.splines) == 1, "kept as it was"

        # Reload Selected works from the operator too.
        for o in ctx.view_layer.objects:
            o.select_set(o == crown)
        assert bpy.ops.drift.reload_profiles(selected_only=True) == {"FINISHED"}

        # The import dialog's choices: only what's ticked comes in.
        count = len(bpy.data.objects)
        choices = [
            {"name": "Crown", "profile_id": "b2", "use": True, "orientation": "XZ"},
            {"name": "Other", "profile_id": "b9", "use": False, "orientation": "XY"},
        ]
        result = bpy.ops.drift.choose_profiles("EXEC_DEFAULT", filepath=path, choices=choices)
        assert result == {"FINISHED"}, result
        assert len(bpy.data.objects) == count + 1
        upright = ctx.view_layer.objects.active
        assert upright[curves.ORIENTATION] == "XZ" and upright.data.dimensions == "3D"
        shutil.rmtree(tmp)
    finally:
        drift_profiles.unregister()


def near(a, b, by=1e-5):
    return all(abs(x - y) < by for x, y in zip(a, b))


def shape(obj):
    if obj.type == "MESH":
        return [tuple(v.co) for v in obj.data.vertices]
    return [tuple(p.co) for s in obj.data.splines for p in s.bezier_points]


def profiles():
    """Types, one-click sweep and lathe, files that move or can't be read."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    tmp = tempfile.mkdtemp()
    path = os.path.join(tmp, "Trim.drift-profiles.json")
    shutil.copy(FIXTURE, path)
    ctx = bpy.context

    def with_types(data):
        crown = data["profiles"][0]
        wide = json.loads(json.dumps(crown))
        scaled(wide, 2.0)
        crown["types"] = [{"id": "4", "name": "Wide", "loops": wide["loops"]}]

    rewrite(path, with_types)
    crown, vase = ui.import_profiles(ctx, path, {"b2": "XY", "b3": "XY"})

    # Only what changed in Drift is loaded again: the vase keeps a change made to it here.
    vase.data.splines[0].bezier_points[0].co.x = 9.0
    rewrite(path, lambda data: scaled(data["profiles"][0], 0.5))
    updated, _, _ = curves.reload([crown, vase], ctx.scene)
    assert updated == [crown], updated
    assert vase.data.splines[0].bezier_points[0].co.x == 9.0
    rewrite(path, lambda data: scaled(data["profiles"][0], 2.0))
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert vase.data.splines[0].bezier_points[0].co.x == 0.0, "Reload All puts it back"

    # A type: shown, kept over a reload, and missing when it goes.
    assert curves.types_of(crown) == [("4", "Wide")]
    ui.select(ctx, [crown])
    assert bpy.ops.drift.set_type(type_id="4") == {"FINISHED"}
    assert abs(max(p[0] for p in shape(crown)) - 0.08) < 1e-6
    assert curves.type_name(crown) == "Wide"
    assert {"Crown · b2", "Wide", "Sweep", "Lathe"} <= set(panel(crown)), panel(crown)
    rewrite(path, lambda data: data["profiles"][0]["types"][0].update(name="Big"))
    ui.auto_reload()
    assert curves.type_name(crown) == "Big"
    assert abs(max(p[0] for p in shape(crown)) - 0.08) < 1e-6
    # A linked duplicate goes its own way when it is given another.
    twin = crown.copy()
    ctx.collection.objects.link(twin)
    ui.select(ctx, [twin])
    assert bpy.ops.drift.set_type(type_id="") == {"FINISHED"}
    assert abs(max(p[0] for p in shape(twin)) - 0.04) < 1e-6
    assert abs(max(p[0] for p in shape(crown)) - 0.08) < 1e-6
    rewrite(path, lambda data: data["profiles"][0].pop("types"))
    ui.auto_reload()
    assert crown[curves.MISSING] and not twin[curves.MISSING]
    assert abs(max(p[0] for p in shape(crown)) - 0.08) < 1e-6, "kept as it was"

    # Sweep: along the other curve picked, or a new one.
    rail = bpy.data.objects.new("Run", bpy.data.curves.new("Run", "CURVE"))
    rail.data.splines.new("POLY").points.add(1)
    rail.data.splines[0].points[1].co = (3.0, 0.0, 0.0, 1.0)
    ctx.collection.objects.link(rail)
    ui.select(ctx, [twin, rail])
    assert bpy.ops.drift.sweep() == {"FINISHED"}
    assert rail.data.bevel_object == twin
    assert near(sorted(extent(rail)), (0.03, 0.04, 3.0), 1e-3), extent(rail)
    ui.select(ctx, [twin])
    assert bpy.ops.drift.sweep() == {"FINISHED"}
    assert abs(max(extent(ctx.active_object)) - 1.0) < 1e-3
    # Lathe: stood up from lying flat, then turned.
    ui.select(ctx, [vase])
    assert bpy.ops.drift.lathe() == {"FINISHED"}
    assert bpy.ops.drift.lathe() == {"FINISHED"}
    assert len(vase.modifiers) == 1
    assert near(extent(vase), (0.2, 0.2, 0.12), 1e-3), extent(vase)

    # A file that isn't Drift's is read once, not over and over.
    with open(path, "w", encoding="utf-8") as f:
        f.write("not json")
    os.utime(path, ns=(1, 1))
    assert curves.changed()
    _, _, errors = curves.reload(None, ctx.scene)
    assert errors and not curves.changed(), errors

    # The drawing and the .blend moved together: found again from the .blend.
    shutil.copy(FIXTURE, path)
    blend = os.path.join(tmp, "Scene.blend")
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    moved = tempfile.mkdtemp()
    shutil.move(blend, moved)
    shutil.move(path, moved)
    bpy.ops.wm.open_mainfile(filepath=os.path.join(moved, "Scene.blend"))
    twin = bpy.data.objects["Crown.001"]
    assert source.path_of(twin) == os.path.join(moved, "Trim.drift-profiles.json")
    # The drawing moved on its own: relinked by hand, with everything else that followed it.
    other = os.path.join(tmp, "Other.drift-profiles.json")
    shutil.move(source.path_of(twin), other)
    ui.select(bpy.context, [twin])
    assert bpy.ops.drift.relink(filepath=other) == {"FINISHED"}
    assert {source.path_of(o) for o in curves.profile_objects()} == {other}
    shutil.rmtree(tmp)
    shutil.rmtree(moved)


class Layout:
    """A panel's layout without a window: what is asked of it must be there."""

    def __init__(self, shown):
        self.shown = shown
        self.active = True

    def box(self):
        return Layout(self.shown)

    def row(self, align=False):
        return Layout(self.shown)

    def column(self, align=False):
        return Layout(self.shown)

    def separator(self):
        pass

    def label(self, text="", icon="NONE"):
        self.shown.append(text)

    def prop(self, data, name, text="", toggle=False, invert_checkbox=False):
        assert name in data.bl_rna.properties, name
        self.shown.append(text or data.bl_rna.properties[name].name)

    def operator(self, idname, text="", icon="NONE", translate=True):
        module, name = idname.split(".")
        assert name in dir(getattr(bpy.ops, module)), idname
        self.shown.append(text)
        return Layout(self.shown)

    def menu(self, idname, text="", icon="NONE", translate=True):
        assert hasattr(bpy.types, idname), idname
        self.shown.append(text)


def drawn(cls, shown):
    """Draw a panel or a menu, header and all, into ``shown``."""

    class Drawn:
        layout = Layout(shown)

    for name in dir(cls):
        if name.startswith("draw"):
            setattr(Drawn, name, getattr(cls, name))
    for part in ("draw_header", "draw_header_preset", "draw"):
        if hasattr(Drawn, part):
            getattr(Drawn(), part)(bpy.context)
    return shown


def panel(obj, only=None):
    """What Drift's panels say with ``obj`` active: those of the Drift tab, and the one with the
    object's own properties. Or ``only`` those of one of the two places."""
    ui.select(bpy.context, [obj])
    shown = []
    for cls in ui.PANELS:
        if only not in (None, cls.bl_space_type):
            continue
        if not hasattr(cls, "poll") or cls.poll(bpy.context):
            drawn(cls, shown)
    return shown


def volume(obj):
    """The volume of a mesh object, which must be closed."""
    import bmesh

    bm = bmesh.new()
    bm.from_mesh(obj.data)
    assert all(e.is_manifold and e.is_contiguous for e in bm.edges), "not closed"
    v = bm.calc_volume(signed=True)
    bm.free()
    return v


def drawing():
    """A whole plan: imported, changed in Drift, and changed here."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    ctx = bpy.context
    tmp = tempfile.mkdtemp()
    path = os.path.join(tmp, "Plan.drift-link.json")
    shutil.copy(PLAN, path)
    assert bpy.ops.import_curve.drift_profiles(filepath=path) == {"FINISHED"}
    root = ctx.active_object
    assert root.name == "Plan" and ctx.scene.drift_auto_reload

    def parts(name):
        found = plan.of_plan(bpy.data.objects, root[plan.PLAN])
        return found.get(name, [])

    def part(name):
        (obj,) = parts(name)
        return obj

    def walls(*ids):
        return next(o for o in parts("walls") if plan.own_walls(o) == list(ids))

    def scene_objects():
        return {o.name for o in ctx.view_layer.objects}

    def follow(change):
        rewrite(path, change)
        assert plan.changed(ctx.scene) == [root]
        ui.auto_reload()
        assert plan.changed(ctx.scene) == []

    # The walls: closed solids, 2.4 m tall, the door 2.1 m and the window from 0.9 to 2.1.
    house, bow = walls("w1", "w2"), walls("w3")
    inside = (18.0 * 0.2 + 3.8 * 0.1) * 2.4 - (0.9 * 0.2 + 0.8 * 0.1) * 2.1 - 1.2 * 0.2 * 1.2
    assert abs(volume(house) - inside) < 1e-4, (volume(house), inside)
    assert volume(bow) > 0.0
    assert near(extent(house), (5.2, 4.2, 2.4)), extent(house)
    # Layers are collections; the blocks' own aren't in the view, but their copies show.
    assert [c.name for c in bpy.data.collections["Plan"].children] == [
        "Layer 1",
        "Furniture",
        "Plan blocks",
        "Plan floors",
        "Plan openings",
    ]
    assert "Bed symbol" in bpy.data.objects and "Bed symbol" not in scene_objects()
    bed = part("copy i13")
    assert bed.instance_collection.name == "Bed · Queen", bed.instance_collection
    ctx.view_layer.update()
    dg = ctx.evaluated_depsgraph_get()
    shown = [
        (i.parent.original.name, i.object.original.name, i.matrix_world.copy())
        for i in dg.object_instances
        if i.is_instance and plan.is_copy(i.parent.original)
    ]
    assert len(shown) == 3, shown
    # The mirrored copy, turned half round: from (4.8, 3.5), its x still to the right and its
    # y down.
    flipped = part("copy i15")
    m = next(m for parent, _, m in shown if parent == flipped.name)
    from mathutils import Vector

    assert near(m @ Vector((1.0, 0.0, 0.0)), (5.8, 3.5, 0.0)), m
    assert near(m @ Vector((0.0, 1.0, 0.0)), (4.8, 2.5, 0.0)), m
    # A copy with values of its own is named as Drift names it.
    assert part("copy i14").instance_collection.name == "Bed · Queen · changed"
    rug = part("lines l1")
    assert near(extent(rug), (1.2, 1.2, 0.0), 1e-3)
    assert len(rug.data.edges) == len(rug.data.vertices) == 48, "a closed ring"

    # Heights: the plan's, a run's own, and a window's own sill.
    root.drift_plan_settings.wall_height = 3.0
    assert abs(extent(house)[2] - 3.0) < 1e-6 and abs(extent(bow)[2] - 3.0) < 1e-6
    bow.drift_walls_settings.own_height = True
    bow.drift_walls_settings.height = 1.0
    assert abs(extent(bow)[2] - 1.0) < 1e-6
    window = house.drift_walls_settings.windows[0]
    assert window.mark == "W01", window.mark
    was = volume(house)
    window.own_sill = True
    window.sill = 2.4
    # (0.6 m of it is left under the top of the wall.)
    assert abs(volume(house) - was - 1.2 * 0.2 * 0.6) < 1e-4
    root.drift_plan_settings.wall_height = 2.4
    window = house.drift_walls_settings.windows[0]
    window.sill = 0.9

    # Changed here: a material, a bed raised, a renamed bed, and a model for the queen beds.
    paint = bpy.data.materials.new("Paint")
    house.data.materials[0] = paint
    bed.location.z = 0.5
    flipped.name = "Guest bed"
    model = bpy.data.collections.new("Bed model")
    cube = bpy.data.objects.new("Cube", bpy.data.meshes.new("Cube"))
    model.objects.link(cube)
    plan.symbol_of(bed).drift_model = model
    assert bed.instance_collection == model
    assert part("copy i14").instance_collection == model, "a queen with values of its own"
    assert flipped.instance_collection.name == "Bed", "not a queen"

    # Drift moves a bed and the door, renames a layer, and deletes the rug.
    house_data, curves_before = house.data, shape(part("lines l0"))

    def edit(data):
        data["copies"][0]["at"] = [0.4, 1.5]
        data["layers"][1]["name"] = "Furnishings"
        data["curves"].pop()
        door = data["walls"][0]["openings"][0]
        door["height"] = 2.2

    follow(edit)
    assert near(bed.location, (0.4, 1.5, 0.5)), bed.location
    assert "Furnishings" in bpy.data.collections and "Furniture" not in bpy.data.collections
    rug = part("lines l1")
    assert rug.hide_viewport and rug[source.MISSING] and plan.gone(root) == [rug]
    assert {"Height", "W01 Sill", "Delete 1 Gone from Drift"} <= set(panel(house))
    # What is one object's is with its properties, and the plan's in the Drift tab.
    assert {"Height", "W01 Sill"} <= set(panel(house, "PROPERTIES"))
    assert not {"Height", "W01 Sill"} & set(panel(house, "VIEW_3D"))
    assert {"Wall Height", "Plan.drift-link.json"} <= set(panel(house, "VIEW_3D"))
    # Seldom needed, and so in the tab's menu.
    menu = drawn(ui.DRIFT_MT_follow, [])
    assert {"Import…", "Pause Following", "Reload All", "Reload Selected", "Relink…"} <= set(menu)
    assert {"Bed · Queen", "Model", "Wall Height", "Window Sill"} <= set(panel(bed))
    assert house.data == house_data and house.data.materials[0] == paint
    assert abs(volume(house) - (inside - 0.9 * 0.2 * 0.1)) < 1e-4
    assert house.drift_walls_settings.windows[0].own_sill
    assert abs(extent(bow)[2] - 1.0) < 1e-6
    assert shape(part("lines l0")) == curves_before
    assert flipped.name == "Guest bed" and bed.instance_collection == model

    # Undone in Drift: the rug is back, the same object.
    with open(PLAN, encoding="utf-8") as f:
        first = json.load(f)
    follow(lambda data: data.update(first))
    assert part("lines l1") == rug and not rug.hide_viewport and not plan.gone(root)

    # Moved in Blender, a copy stays there until Drift moves it.
    bed.location.x = 7.0
    follow(lambda data: data["copies"][1].update(angle=45.0))
    assert abs(bed.location.x - 7.0) < 1e-6
    assert abs(part("copy i14").rotation_euler.z - 0.7853982) < 1e-6

    # The walls joined up into one run, then parted again: each object goes on.
    def join(data):
        a, b, *rest = data["walls"]
        a["walls"] += b["walls"]
        a["regions"] += b["regions"]
        a["openings"] += b["openings"]
        data["walls"] = [a] + rest

    follow(join)
    assert plan.own_walls(house) == ["w1", "w2", "w3"] and bow.hide_viewport
    assert len(house.drift_walls_settings.windows) == 2
    follow(lambda data: data.update(walls=first["walls"]))
    assert plan.own_walls(house) == ["w1", "w2"] and not bow.hide_viewport
    assert walls("w3") == bow and len(parts("walls")) == 4

    # A run of walls with nothing cut out of it has a hole in its outline.
    def whole(data):
        def loop(points):
            n = len(points)
            knots = []
            for i, p in enumerate(points):
                back, on = points[i - 1], points[(i + 1) % n]
                knots.append(
                    {
                        "co": p,
                        "left": [(2 * a + b) / 3 for a, b in zip(p, back)],
                        "right": [(2 * a + b) / 3 for a, b in zip(p, on)],
                    }
                )
            return {"closed": True, "knots": knots}

        outer = loop([[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]])
        one = loop([[0.2, 0.2], [0.2, 3.8], [2.0, 3.8], [2.0, 0.2]])
        two = loop([[2.2, 0.2], [2.2, 3.8], [4.8, 3.8], [4.8, 0.2]])
        data["walls"][0].update(regions=[{"outer": outer, "holes": [one, two]}], openings=[])

    follow(whole)
    solid = (5.0 * 4.0 - 1.8 * 3.6 - 2.6 * 3.6) * 2.4
    assert abs(volume(house) - solid) < 1e-4, (volume(house), solid)

    # Open for editing: it waits, and loads once that is done.
    ctx.view_layer.objects.active = house
    bpy.ops.object.mode_set(mode="EDIT")
    rewrite(path, lambda data: data.update(walls=first["walls"]))
    assert plan.changed(ctx.scene) == []
    bpy.ops.object.mode_set(mode="OBJECT")
    assert plan.changed(ctx.scene) == [root]
    ui.auto_reload()
    assert abs(volume(house) - inside) < 1e-4

    # Imported again: the same plan, not another.
    count = len(bpy.data.objects)
    assert bpy.ops.import_curve.drift_profiles(filepath=path) == {"FINISHED"}
    assert len(bpy.data.objects) == count and plan.roots() == [root]
    # What is gone can be cleared out.
    follow(lambda data: data["copies"].pop())
    ui.select(ctx, [house])
    assert bpy.ops.drift.clear_gone() == {"FINISHED"}
    assert len(bpy.data.objects) == count - 1 and not plan.gone(root)
    # The link stopped in Drift: all of it stays.
    os.remove(path)
    ui.auto_reload()
    assert root[source.MISSING] and not house.hide_viewport

    # In a scene in millimetres.
    ctx.scene.unit_settings.scale_length = 0.001
    small = plan.import_plan(ctx, PLAN)
    mm = next(
        o for o in bpy.data.objects if plan.is_walls(o) and o[plan.PLAN] == small[plan.PLAN]
    )
    assert near(extent(mm), (5200.0, 4200.0, 2400.0), 1.0), extent(mm)
    try:
        convert.read(PLAN)
        raise AssertionError("a link file read as profiles")
    except convert.ProfileError:
        pass
    shutil.rmtree(tmp)


def references():
    """What everything here refers to: undo leaves alone what is the same in two steps, so none of this
    may change without a step (see ``plan``)."""
    uid = lambda x: x and x.session_uid  # noqa: E731
    out = {}
    for o in bpy.data.objects:
        slots = [uid(s.material) for s in o.material_slots]
        out[uid(o)] = uid(o.data), uid(o.parent), uid(o.instance_collection), slots
    for m in bpy.data.meshes:
        out[uid(m)] = [uid(x) for x in m.materials]
    for c in bpy.data.collections:
        within = [{uid(x) for x in xs} for xs in (c.objects, c.children)]
        out[uid(c)] = within, uid(c.drift_model)
    return out


def tick():
    """The timer, which pushes an undo step if it is needed."""
    made, before = plan.made, references()
    ui.auto_reload()
    assert plan.made != made or references() == before, "no undo step for that"


class Following:
    """A plan just imported into an empty .blend, and its file."""

    def __init__(self, data=None, fixture=PLAN):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        self.dir = tempfile.mkdtemp()
        self.path = os.path.join(self.dir, "Plan.drift-link.json")
        shutil.copy(fixture, self.path)
        if data is not None:
            rewrite(self.path, lambda d: d.update(data))
        with open(self.path, encoding="utf-8") as f:
            self.first = json.load(f)
        self.root = plan.import_plan(bpy.context, self.path)
        ui.follow(bpy.context, self.root)
        bpy.ops.ed.undo_push(message="Import")

    def drift(self, change):
        """Drift changes the drawing, and the timer runs."""
        rewrite(self.path, change)
        tick()

    def back(self):
        self.drift(lambda d: d.update(self.first))

    def parts(self, name):
        root = next(iter(plan.roots()))
        return plan.of_plan(bpy.data.objects, root[plan.PLAN]).get(name, [])

    def part(self, name):
        (obj,) = self.parts(name)
        return obj

    def walls(self, *ids):
        (obj,) = [o for o in self.parts("walls") if plan.own_walls(o) == list(ids)]
        return obj


def undo():
    """Blender's undo and redo across updates that came from Drift."""
    f = Following()
    for z in range(3):
        f.root.location.z = z
        bpy.ops.ed.undo_push(message="Root")
    f.part("copy i13").location.z = 1.0
    bpy.ops.ed.undo_push(message="Bed")

    # Drift adds a copy, a layer and a wall apart. Undoing that crashed Blender without a
    # step of its own.
    def add(data):
        data["copies"].append(dict(data["copies"][0], id="i99", layer="l9"))
        data["layers"].append({"id": "l9", "name": "New", "visible": True})
        data["walls"].append(dict(data["walls"][1], walls=["w99"]))
        data["walls"][-1]["openings"] = []
        data["rooms"].append(dict(data["rooms"][0], id="h99"))

    f.drift(add)
    assert f.part("copy i99") and f.walls("w99") and f.part("floor h99")
    bpy.ops.ed.undo()
    ctx = bpy.context
    ctx.view_layer.update()
    assert not f.parts("copy i99") and f.part("copy i13").location.z == 1.0
    assert not f.parts("floor h99")
    # It stays undone, so the user's own step can be undone next.
    for _ in range(3):
        ui.auto_reload()
    assert not f.parts("copy i99")
    bpy.ops.ed.undo()
    ctx.view_layer.update()
    assert f.part("copy i13").location.z == 0.0
    ui.auto_reload()
    bpy.ops.ed.redo()
    bpy.ops.ed.redo()
    ui.auto_reload()
    ctx.view_layer.update()
    assert f.part("copy i99") and f.part("copy i13").location.z == 1.0
    bpy.ops.ed.undo()
    # Until Drift next changes something.
    f.drift(lambda data: data["copies"][0].update(angle=5.0))
    assert f.part("copy i99")

    # A change that makes nothing has no step: undone over, it is put right.
    house = f.walls("w1", "w2")
    paint = bpy.data.materials.new("Paint")
    house.data.materials.append(paint)
    bpy.ops.ed.undo_push(message="Material")
    before = volume(house)
    f.drift(lambda data: data["walls"][0]["openings"][0].update(height=1.0))
    house = f.walls("w1", "w2")
    after = volume(house)
    assert after > before + 0.1
    bpy.ops.ed.undo()
    ui.auto_reload()
    assert abs(volume(f.walls("w1", "w2")) - after) < 1e-6
    # While a mesh of the user's is being edited, nothing is made until that is done.
    own = bpy.data.objects.new("Own", bpy.data.meshes.new("Own"))
    ctx.scene.collection.objects.link(own)
    ctx.view_layer.objects.active = own
    bpy.ops.object.mode_set(mode="EDIT")

    def more(data):
        data["copies"].append(dict(data["copies"][0], id="i100"))
        data["copies"][0]["at"] = [3.0, 3.0]

    f.drift(more)
    assert abs(f.part("copy i13").location.x - 3.0) < 1e-6 and not f.parts("copy i100")
    assert not plan.changed(ctx.scene, make=False), "not over and over"
    bpy.ops.object.mode_set(mode="OBJECT")
    ui.auto_reload()
    assert f.part("copy i100")
    # Undone all the way.
    for _ in range(12):
        if not bpy.ops.ed.undo.poll():
            break
        try:
            bpy.ops.ed.undo()
        except RuntimeError:
            break
        ui.auto_reload()
        bpy.context.view_layer.update()
    shutil.rmtree(f.dir)


def undone_references():
    """Undoing updates that made nothing, but had what was there refer to something newer than it.
    Without a step of their own, each of these crashed Blender."""
    ctx = bpy.context

    def back_once(f):
        """The user's Ctrl+Z, and the timer after it, which is not to do it again."""
        bpy.ops.ed.undo()
        ctx.view_layer.update()
        ctx.evaluated_depsgraph_get().update()
        made = plan.made
        for _ in range(3):
            tick()
        assert plan.made == made, "a step for every Ctrl+Z, so none before it can be undone"
        ctx.view_layer.update()

    # A door set to a type that has a model of the user's.
    f = Following()
    kind = openings.models_for(f.part("opening o5"))[1]
    handmade = bpy.data.collections.new("Model")
    handmade.objects.link(bpy.data.objects.new("Leaf", bpy.data.meshes.new("Leaf")))
    bpy.ops.ed.undo_push(message="Before")
    kind.drift_model = handmade
    bpy.ops.ed.undo_push(message="Model")

    def typed(data):
        data["walls"][0]["openings"][0]["symbol"]["type"] = kind.name.split(" · ")[1]

    f.drift(typed)
    assert f.part("opening o4").instance_collection.name == "Model"
    back_once(f)
    assert f.part("opening o4").instance_collection.name == "D01"
    assert f.part("opening o5").instance_collection.name == "Model"
    back_once(f)
    assert f.part("opening o5").instance_collection.name == "D02"
    # Until Drift next changes something.
    f.drift(lambda d: d["copies"][0].update(angle=5.0))
    kind = openings.models_for(f.part("opening o4"))[1]
    kind.drift_model = bpy.data.collections["Model"]
    assert f.part("opening o4").instance_collection.name == "Model"
    shutil.rmtree(f.dir)

    # A copy and walls that are new, then moved to a layer that was there before them.
    f = Following()

    def add(data):
        data["copies"].append(dict(data["copies"][0], id="i99", layer="l1"))
        data["walls"].append(dict(data["walls"][1], walls=["w99"], openings=[], layer="l1"))

    def move(data):
        data["copies"][-1]["layer"] = data["walls"][-1]["layer"] = "l0"

    where = lambda o: [c.name for c in o.users_collection]  # noqa: E731
    f.drift(add)
    assert where(f.part("copy i99")) == where(f.walls("w99")) == ["Furniture"]
    f.drift(move)
    assert where(f.part("copy i99")) == where(f.walls("w99")) == ["Layer 1"]
    back_once(f)
    assert where(f.part("copy i99")) == where(f.walls("w99")) == ["Furniture"]
    back_once(f)
    assert not f.parts("copy i99")

    # While a mesh of the user's is being edited there is no step to make: that waits too.
    f.back()
    f.drift(add)
    own = bpy.data.objects.new("Own", bpy.data.meshes.new("Own"))
    ctx.scene.collection.objects.link(own)
    ctx.view_layer.objects.active = own
    bpy.ops.object.mode_set(mode="EDIT")
    made = plan.made
    f.drift(move)
    assert plan.made == made and where(f.part("copy i99")) == ["Furniture"]
    assert not plan.changed(ctx.scene, make=False), "not over and over"
    bpy.ops.object.mode_set(mode="OBJECT")
    ui.auto_reload()
    assert where(f.part("copy i99")) == where(f.walls("w99")) == ["Layer 1"]
    shutil.rmtree(f.dir)


def moved(x, by):
    """A link file's data, or a part of it, this far along X."""
    if isinstance(x, list):
        return [moved(v, by) for v in x]
    if not isinstance(x, dict):
        return x
    return {
        k: [v[0] + by, v[1]] if k in ("at", "co", "left", "right") else moved(v, by)
        for k, v in x.items()
    }


def grows():
    """Twice the plan takes twice the work, and not four times: counted in lines of Python run, as
    it isn't the same time twice. (Every update was as the square of the openings.)"""
    from collections import Counter

    with open(PLAN, encoding="utf-8") as f:
        house = json.load(f)
    names = {w for g in house["walls"] for w in g["walls"]}
    names |= {x["id"] for g in house["walls"] for x in g["openings"]}
    names |= {x["id"] for x in house["rooms"] + house["copies"]}

    def street(count, joined):
        """This many of the house, with walls of their own or all in the same runs."""
        data = json.loads(json.dumps(house))
        for n in range(1, count):
            text = json.dumps(moved(house, 20.0 * n))
            for name in names:
                text = text.replace('"{}"'.format(name), '"{}x{}"'.format(name, n))
            more = json.loads(text)
            data["copies"] += more["copies"]
            data["rooms"] += more["rooms"]
            if joined:
                for a, b in zip(data["walls"], more["walls"]):
                    for key in ("walls", "regions", "openings"):
                        a[key] += b[key]
            else:
                data["walls"] += more["walls"]
        return data

    def lines(action):
        """How many lines each function ran."""
        ran = Counter()

        def trace(frame, event, _arg):
            if event == "line":
                ran[frame.f_code.co_filename, frame.f_code.co_name] += 1
            return trace

        before = sys.gettrace()
        sys.settrace(trace)
        try:
            action()
        finally:
            sys.settrace(before)
        return ran

    for joined in (False, True):
        runs = []
        for count in (5, 10):
            f = Following(street(count, joined))
            settings = f.root.drift_plan_settings
            rewrite(f.path, lambda d: d["walls"][0]["openings"][0].update(height=1.9))
            ran = {
                "update": lines(ui.auto_reload),
                "height": lines(lambda: setattr(settings, "wall_height", 2.7)),
                "panel": lines(lambda: panel(f.part("opening o4"))),
            }
            assert len(plan.of_plan(bpy.data.objects, f.root[plan.PLAN])) > 20 * count
            # Most of it deleted in Drift, and cleared out here.
            rewrite(f.path, lambda d: d.update(copies=[], rooms=[], walls=d["walls"][:1]))
            ui.auto_reload()
            ran["gone"] = lines(lambda: plan.clear_gone(f.root))
            runs.append(ran)
            shutil.rmtree(f.dir)
        for what, once in runs[0].items():
            for name, twice in runs[1][what].items():
                assert twice < 2.5 * once[name] + 100, (what, joined, name, once[name], twice)


def owned():
    """What is the user's stays theirs."""
    f = Following()
    ctx = bpy.context
    # A bed duplicated here, moved and renamed: Drift's changes to the first leave it be.
    bed = f.part("copy i13")
    twin = bed.copy()
    ctx.scene.collection.objects.link(twin)
    twin.name, twin.location = "A spare bed", (20.0, 20.0, 0.0)
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    assert f.part("copy i13") == bed and near(bed.location, (1.0, 1.0, 0.0))
    assert near(twin.location, (20.0, 20.0, 0.0)) and plan.PLAN not in twin
    # (With another one, saved before Drift changes anything.)
    other = bed.copy()
    ctx.scene.collection.objects.link(other)
    other.name = "A bed"
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(f.dir, "Scene.blend"))
    assert plan.PLAN not in other and plan.PLAN in bed
    # Something hung on a bed that is deleted in Drift and cleared out stays where it was.
    lamp = bpy.data.objects.new("Lamp", None)
    ctx.scene.collection.objects.link(lamp)
    lamp.parent, lamp.location = bed, (0.0, 0.0, 1.0)
    ctx.view_layer.update()
    bed.hide_render = True
    f.drift(lambda data: data["copies"].pop(0))
    assert bed.hide_viewport and not twin.hide_viewport
    f.back()
    assert not bed.hide_viewport and bed.hide_render, "hidden from renders here"
    f.drift(lambda data: data["copies"].pop(0))
    ctx.view_layer.update()
    where = lamp.matrix_world.translation.copy()
    ui.select(ctx, [f.root])
    assert bpy.ops.drift.clear_gone() == {"FINISHED"}
    ctx.view_layer.update()
    assert near(lamp.matrix_world.translation, where) and "A spare bed" in bpy.data.objects
    assert twin.instance_collection is not None, "still in use"
    f.back()
    assert f.part("copy i13"), "back again, as a new one"

    # Deleted here, a part stays deleted, until Reload All.
    bpy.data.objects.remove(f.part("lines l1"))
    bpy.data.objects.remove(f.walls("w3"))
    f.drift(lambda data: data["copies"][0].update(at=[2.0, 1.0]))
    assert not f.parts("lines l1") and len(f.parts("walls")) == 3
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert f.part("lines l1") and f.walls("w3")

    # Lines converted to a curve are the user's; everything else goes on.
    lines = f.part("lines l0")
    ui.select(ctx, [lines])
    assert bpy.ops.object.convert(target="CURVE") == {"FINISHED"}

    def longer(data):
        data["curves"][0]["loops"][0]["knots"][1]["co"] = [4.0, -0.5]
        data["copies"][0]["at"] = [2.5, 1.0]

    f.drift(longer)
    assert not f.parts("lines l0") and plan.PLAN not in lines and lines.type == "CURVE"
    assert near(f.part("copy i13").location, (2.5, 1.0, 0.0))
    assert plan.changed(ctx.scene) == []

    # The root deleted: importing again takes up what is there.
    beds = f.part("copy i13")
    bpy.data.objects.remove(f.root)
    assert "Import the drawing again to follow it" in panel(beds)
    assert bpy.ops.import_curve.drift_profiles(filepath=f.path) == {"FINISHED"}
    (root,) = plan.roots()
    assert beds.parent == root and f.part("copy i13") == beds
    # Its collection left out of the view: imported all the same.
    ctx.view_layer.layer_collection.children["Plan"].exclude = True
    assert bpy.ops.import_curve.drift_profiles(filepath=f.path) == {"FINISHED"}
    ctx.view_layer.layer_collection.children["Plan"].exclude = False

    # A whole plan duplicated: the second is the user's.
    copies = {o: o.copy() for o in list(bpy.data.objects) if plan.PLAN in o}
    for o, c in copies.items():
        ctx.scene.collection.objects.link(c)
        c.parent = copies.get(o.parent)
    assert len(plan.roots()) == 2
    f.drift(lambda data: data["copies"][0].update(at=[0.0, 0.0]))
    assert plan.roots() == [root] and not any(plan.PLAN in c for c in copies.values())
    assert near(f.part("copy i13").location, (0.0, 0.0, 0.0)), "the first goes on following"

    # A copy's own values, changed over and over, leave nothing behind.
    count = len(bpy.data.collections)
    for n in range(5, 15):

        def value(data, n=str(n)):
            data["blocks"][0]["sets"][2]["id"] = data["copies"][1]["set"] = n

        f.drift(value)
    assert len(bpy.data.collections) == count
    shutil.rmtree(f.dir)


def kept():
    """Heights and sills through walls coming, going, joining and changing scale."""
    f = Following()
    ctx = bpy.context
    window = lambda ids, k=0: f.walls(*ids).drift_walls_settings.windows[k]  # noqa: E731
    for ids in (("w1", "w2"), ("w3",)):
        window(ids).own_sill = True
        window(ids).sill = 0.3
    first = [volume(f.walls("w1", "w2")), volume(f.walls("w3"))]
    f.drift(lambda data: data["walls"][0]["openings"].pop())
    assert not f.walls("w1", "w2").drift_walls_settings.windows
    f.back()
    assert window(("w1", "w2")).own_sill and abs(window(("w1", "w2")).sill - 0.3) < 1e-6

    def join(data):
        a, b, *rest = data["walls"]
        for key in ("walls", "regions", "openings"):
            a[key] += b[key]
        data["walls"] = [a] + rest

    f.drift(join)
    joined = f.walls("w1", "w2", "w3")
    assert [round(w.sill, 6) for w in joined.drift_walls_settings.windows] == [0.3, 0.3]
    assert abs(volume(joined) - sum(first)) < 1e-4
    f.back()
    assert abs(volume(f.walls("w3")) - first[1]) < 1e-4

    # One that Drift can't make just now stays as it was, and goes when it is deleted.
    f.drift(lambda data: data.update(held=["w3"]) or data["walls"].pop(1))
    assert not f.walls("w3").hide_viewport
    f.drift(lambda data: data.pop("held"))
    assert f.walls("w3").hide_viewport
    f.back()

    # Another scene, in millimetres, in front: the plan stays as it is and still follows.
    other = bpy.data.scenes.new("Other")
    other.unit_settings.scale_length = 0.001
    with ctx.temp_override(scene=other):
        rewrite(f.path, lambda data: data["copies"][0].update(at=[1.0, 2.0]))
        assert plan.changed(other) == [f.root]
        ui.reload_and_report([f.root], other)
    assert near(f.part("copy i13").location, (1.0, 2.0, 0.0))
    assert near(extent(f.walls("w1", "w2")), (5.2, 4.2, 2.4))
    # Its own scene's scale changed: all of it is, heights and sills too.
    ctx.scene.unit_settings.scale_length = 0.01
    f.back()
    house = f.walls("w1", "w2")
    assert near(extent(house), (520.0, 420.0, 240.0), 1e-2), extent(house)
    assert abs(window(("w1", "w2")).sill - 30.0) < 1e-4
    ctx.scene.unit_settings.scale_length = 1.0
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 2.0]))
    assert abs(volume(house) - first[0]) < 1e-3

    # Open for editing, a plan isn't touched, whichever way it is asked for.
    ctx.view_layer.objects.active = house
    bpy.ops.object.mode_set(mode="EDIT")
    rewrite(f.path, lambda data: data["walls"][0]["openings"].pop(0))
    assert plan.changed(ctx.scene) == []
    _, _, errors = ui.reload_and_report(None, ctx.scene, always=True)
    assert "open for editing" in errors[0], errors
    f.root.drift_plan_settings.wall_height = 3.0
    bpy.ops.object.mode_set(mode="OBJECT")
    ui.auto_reload()
    assert abs(extent(house)[2] - 3.0) < 1e-6
    assert abs(volume(house) - first[0]) > 0.1, "the door is filled in"
    # The height alone, changed while it was open.
    bpy.ops.object.mode_set(mode="EDIT")
    f.root.drift_plan_settings.wall_height = 2.5
    bpy.ops.object.mode_set(mode="OBJECT")
    ui.auto_reload()
    assert abs(extent(house)[2] - 2.5) < 1e-6
    shutil.rmtree(f.dir)


def heights():
    """Heights and sills by Drift, but for those set here."""
    f = Following(fixture=HEIGHTS)
    ctx = bpy.context
    house, cross = f.walls("w1", "w2", "w3", "w4", "w5"), f.walls("w6", "w7")
    settings = f.root.drift_plan_settings
    settings.ceilings = True
    (hall, kitchen) = (r["id"] for r in f.first["rooms"])

    def tops(obj):
        """The heights its walls stop at."""
        scale = ctx.scene.unit_settings.scale_length
        return {
            round(obj.data.vertices[p.vertices[0]].co.z * scale, 5)
            for p in obj.data.polygons
            if p.material_index == 2 and p.normal.z > 0.5
        }

    def stands(part):
        """Where a door or a window starts and stops."""
        low, high = bounds(shown(f.part(part)))[2]
        # (The door has no frame, and a leaf 5 mm off the floor and 3 mm from its head.)
        return (low, high) if part == "opening o10" else (low - 0.005, high + 0.003)

    def ceiling():
        return f.part("ceiling " + hall).data.vertices[0].co.z

    # Each wall is as high as Drift has it, and what goes with them: ceilings, a door on a step, one
    # through a wall no higher than a counter, and a window on its sill.
    assert tops(house) == {2.7, 1.1, 1.8, 0.9, 0.6} and tops(cross) == {2.7, 1.0}
    assert volume(house) > 0.0 and volume(cross) > 0.0
    assert near((ceiling(),), (2.7,))
    assert near(stands("opening o8"), (0.15, 2.25)) and near(stands("opening o10"), (1.0, 2.2))
    assert near(stands("opening o9"), (0.0, 1.1))
    assert f.part("doorway o9") and not f.parts("doorway o8"), "there is wall under a step"
    assert not settings.own_height and near((settings.wall_height,), (2.7,))
    window = house.drift_walls_settings.windows[0]
    assert not window.own_sill and near((window.sill,), (1.0,))
    said = panel(house)
    assert said.count("from Drift") == 3 and said.count("usual") == 1, said
    assert "Drift says 60 cm to 2.7 m" in said, said

    # Drift changes them.
    def higher(data):
        data["wall_height"] = 3.0
        data["walls"][0]["heights"]["w2"] = 1.2
        data["walls"][0]["openings"][2]["sill"] = 0.8

    f.drift(higher)
    assert tops(house) == {3.0, 1.2, 1.8, 0.9, 0.6} and tops(cross) == {3.0, 1.0}
    assert near((ceiling(),), (3.0,)) and near(stands("opening o10"), (0.8, 2.0))
    assert near((settings.wall_height, window.sill), (3.0, 0.8))

    # A window down to the floor has one under it, as a door has.
    f.drift(lambda data: data["walls"][0]["openings"][2].update(sill=0.0))
    assert near(stands("opening o10"), (0.0, 1.2)) and volume(house) > 0.0
    assert near(extent(f.part("doorway o10")), (1.2, 0.2, 0.0))
    f.drift(higher)
    assert f.part("doorway o10").hide_viewport

    # Set here, that is how high they are, whatever Drift says, until it is cleared.
    settings.wall_height = 2.5
    assert settings.own_height, "typing it is setting it"
    settings.sill_height = 0.6
    assert tops(house) == tops(cross) == {2.5} and near((ceiling(),), (2.5,))
    assert near(stands("opening o10"), (0.6, 1.8)) and near(stands("opening o8"), (0.15, 2.25))
    said = panel(house)
    assert said.count("set here") == 2 and said.count("the plan's") == 2, said
    assert "Drift says 3 m" in said and "Drift says 80 cm" in said, said
    f.back()
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert tops(house) == {2.5} and near(stands("opening o10"), (0.6, 1.8))
    assert volume(house) > 0.0
    window = house.drift_walls_settings.windows[0]
    window.sill = 1.2
    house.drift_walls_settings.height = 2.0
    assert tops(house) == {2.0} and tops(cross) == {2.5}
    assert near(stands("opening o10"), (1.2, 2.0))
    settings.own_height = settings.own_sill = False
    assert tops(house) == {2.0} and tops(cross) == {2.7, 1.0} and near((ceiling(),), (2.7,))
    assert near(stands("opening o10"), (1.2, 2.0)), "its own"
    house.drift_walls_settings.own_height = False
    window.own_sill = False
    assert tops(house) == {2.7, 1.1, 1.8, 0.9, 0.6} and near(stands("opening o10"), (1.0, 2.2))
    assert near((house.drift_walls_settings.height, window.sill), (2.7, 1.0))
    # Ticked, a run is all as high as its tallest wall.
    house.drift_walls_settings.own_height = True
    assert tops(house) == {2.7}
    house.drift_walls_settings.own_height = False

    # Undone here, and in another scale.
    bpy.ops.ed.undo_push(message="Heights")
    settings.wall_height = 4.0
    bpy.ops.ed.undo_push(message="Wall Height")
    f.drift(lambda data: data.update(wall_height=2.8))
    bpy.ops.ed.undo()
    ui.auto_reload()
    (f.root,) = plan.roots()
    settings = f.root.drift_plan_settings
    cross, house = f.walls("w6", "w7"), f.walls("w1", "w2", "w3", "w4", "w5")
    assert not settings.own_height and tops(cross) == {2.8, 1.0}
    ctx.scene.unit_settings.scale_length = 0.001
    f.back()
    assert tops(cross) == {2.7, 1.0} and near(extent(cross), (4000.0, 4000.0, 2700.0), 1e-2)
    assert near((settings.wall_height,), (2700.0,), 1e-2) and not settings.own_height
    assert "Drift says 60 cm to 2.7 m" in panel(house)

    # The drawing says nothing any more: the usual ones again.
    def silent(data):
        del data["wall_height"]
        for group in data["walls"]:
            del group["heights"]
            for region in group["regions"]:
                del region["walls"], region["of"]
            for o in group["openings"]:
                o.pop("sill", None)

    f.drift(silent)
    ctx.view_layer.update()
    assert tops(house) == tops(cross) == {2.4}
    assert near(stands("opening o10"), (900.0, 2100.0), 1e-2)
    assert "from Drift" not in panel(house)
    shutil.rmtree(f.dir)


def heights_from_before():
    """A plan imported before the drawing could say how high it is."""

    def before(height, sill):
        """One with these set, as an older add-on left it, saved and opened in this one."""
        f = Following()
        settings = f.root.drift_plan_settings
        settings.wall_height, settings.sill_height = height, sill
        with plan.quietly():
            settings.own_height = settings.own_sill = False
        del f.root[plan.SAID]
        blend = os.path.join(f.dir, "Scene.blend")
        bpy.ops.wm.save_as_mainfile(filepath=blend)
        bpy.ops.wm.open_mainfile(filepath=blend)
        (f.root,) = plan.roots()
        return f, f.root.drift_plan_settings

    def says(data):
        data["wall_height"] = 2.7
        data["walls"][0]["heights"] = {"w2": 1.1}
        data["walls"][0]["openings"][2]["sill"] = 0.5

    sill = lambda f: bounds(shown(f.part("opening o6")))[2][0]  # noqa: E731
    # A height that isn't the usual one was set here: it stays, and says so.
    f, settings = before(3.0, 0.7)
    assert settings.own_height and settings.own_sill
    was = shape(f.walls("w1", "w2"))
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    f.drift(says)
    assert near(extent(f.walls("w1", "w2")), (5.2, 4.2, 3.0)) and near((sill(f),), (0.7,))
    assert shape(f.walls("w1", "w2")) == was
    said = panel(f.root)
    assert said.count("set here") == 2 and "Drift says 2.7 m" in said, said
    settings.own_height = settings.own_sill = False
    assert near((extent(f.walls("w1", "w2"))[2], sill(f)), (2.7, 0.5))
    shutil.rmtree(f.dir)

    # The usual one may never have been set: it stays until the drawing says how high it is.
    f, settings = before(2.4, 0.9)
    assert not settings.own_height and not settings.own_sill
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    assert near((extent(f.walls("w1", "w2"))[2], sill(f)), (2.4, 0.9))
    f.drift(says)
    assert near((extent(f.walls("w1", "w2"))[2], sill(f)), (2.7, 0.5))
    shutil.rmtree(f.dir)


def stacked():
    """Plans as the storeys of a building."""
    f = Following()
    ctx = bpy.context
    paths = {name: os.path.join(f.dir, name + ".drift-link.json") for name in ("First", "Attic")}
    for path in paths.values():
        shutil.copy(PLAN, path)
    root = lambda name: bpy.data.objects[name]  # noqa: E731
    settings = lambda name: root(name).drift_plan_settings  # noqa: E731

    def at():
        ctx.view_layer.update()
        names = ("Plan", "First", "Attic")
        return [round(root(n).matrix_world.translation.z, 4) for n in names if n in bpy.data.objects]

    def drift(name, change):
        rewrite(paths[name], change)
        ui.auto_reload()

    for path in paths.values():
        assert bpy.ops.import_curve.drift_profiles(filepath=path) == {"FINISHED"}
    assert at() == [0.0, 0.0, 0.0]
    # Moved up by hand, as it was done without a building: joining puts it at its level.
    root("First").location = (1.0, 2.0, 2.0)
    for name in ("Plan", "First", "Attic"):
        settings(name).building = "House"
    assert at() == [0.0, 2.4, 4.8]
    assert near(root("First").location, (1.0, 2.0, 2.4)), "where it was, sideways"
    assert ui.buildings_there(None, ctx, "") == ["House"]

    # The one below higher, here and then in Drift: those above go up, and each follows its own file.
    settings("Plan").wall_height = 3.0
    assert at() == [0.0, 3.0, 5.4]
    settings("Plan").own_height = False
    f.drift(lambda data: data.update(wall_height=2.7))
    assert at() == [0.0, 2.7, 5.1] and near((settings("Attic").level,), (5.1,))

    def move_bed(data):
        data["copies"][0]["at"] = [3.0, 1.0]
        data["wall_height"] = 2.5

    drift("First", move_bed)
    assert at() == [0.0, 2.7, 5.2]
    beds = {o.parent.name: o.location.x for o in bpy.data.objects if o.get(plan.PART) == "copy i13"}
    assert near([beds[n] for n in ("Plan", "First", "Attic")], (0.2, 3.0, 0.2)), beds
    # A run of walls of its own height doesn't.
    walls = next(o for o in root("First").children if plan.is_walls(o))
    walls.drift_walls_settings.height = 6.0
    assert at() == [0.0, 2.7, 5.2]

    # A level typed here stays through updates and Reload All; what is above stands on it.
    settings("First").level = 3.2
    assert settings("First").own_level and at() == [0.0, 3.2, 5.7]
    f.drift(lambda data: data.update(wall_height=3.0))
    drift("First", lambda data: data["copies"][0].update(at=[2.0, 1.0]))
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert at() == [0.0, 3.2, 5.7] and near(root("First").location, (1.0, 2.0, 3.2))
    said = panel(root("First"))
    assert {"Building", "Floor Level", "set here"} <= set(said), said
    said = drawn(ui.DRIFT_PT_storeys, [])
    assert said[-5:] == ["Attic · 5.7 m", "First · 3.2 m", "", "", "Plan · 0 m"], said
    settings("First").own_level = False
    assert at() == [0.0, 3.0, 5.5]
    assert "on the one below" in panel(root("First")) and "the ground" in panel(root("Plan"))

    # Raised by hand, it stays that far off its level, and says so, until it is given one.
    root("Attic").location.z += 0.3
    ui.auto_reload()
    assert at() == [0.0, 3.0, 5.8] and "Moved 30 cm from its level" in panel(root("Attic"))
    settings("Plan").wall_height = 2.0
    assert at() == [0.0, 2.0, 4.8]
    settings("Attic").own_level = True
    assert at() == [0.0, 2.0, 4.5], "where its level is"
    settings("Attic").own_level = False
    # A cellar: the lowest has a level typed too.
    settings("Plan").level = -2.0
    assert at() == [-2.0, 0.0, 2.5]
    settings("Plan").own_level = settings("Plan").own_height = False
    assert at() == [0.0, 3.0, 5.5]

    # In another order, and past the ends.
    ui.select(ctx, [root("Attic")])
    assert bpy.ops.drift.move_storey(up=False) == {"FINISHED"}
    assert at() == [0.0, 5.4, 3.0]
    assert bpy.ops.drift.move_storey(up=False) == {"FINISHED"}
    assert at() == [2.4, 5.4, 0.0]
    assert bpy.ops.drift.move_storey(up=False) == {"CANCELLED"}
    for _ in range(2):
        assert bpy.ops.drift.move_storey(up=True) == {"FINISHED"}
    assert bpy.ops.drift.move_storey(up=True) == {"CANCELLED"} and at() == [0.0, 3.0, 5.5]

    # Undone and done again, with updates between.
    bpy.ops.ed.undo_push(message="Stacked")
    settings("First").level = 4.0
    bpy.ops.ed.undo_push(message="Floor Level")
    f.drift(lambda data: data.update(wall_height=2.6))
    assert at() == [0.0, 4.0, 6.5]
    bpy.ops.ed.undo()
    ui.auto_reload()
    assert at() == [0.0, 2.6, 5.1] and not settings("First").own_level
    bpy.ops.ed.redo()
    ui.auto_reload()
    assert at() == [0.0, 4.0, 6.5]
    bpy.ops.ed.undo()
    ui.auto_reload()

    # One duplicated here is the user's: it isn't a storey too.
    twin = root("First").copy()
    ctx.scene.collection.objects.link(twin)
    ui.auto_reload()
    assert at() == [0.0, 2.6, 5.1] and near((twin.location.z,), (2.6,))
    bpy.data.objects.remove(twin)
    # The middle one deleted: what was on it comes down, and goes up again if that is undone.
    bpy.ops.ed.undo_push(message="Before")
    bpy.data.objects.remove(root("First"))
    bpy.ops.ed.undo_push(message="Delete")
    ui.auto_reload()
    assert at() == [0.0, 2.6]
    bpy.ops.ed.undo()
    ui.auto_reload()
    assert at() == [0.0, 2.6, 5.1]
    # Taken out of the building, it stays where it is, and back in it goes on top.
    settings("First").building = ""
    assert at() == [0.0, 2.6, 2.6]
    assert "Floor Level" not in panel(root("First"))
    settings("First").building = " House "
    assert at() == [0.0, 5.0, 2.6]
    # Another building has nothing to do with this one, nor one in another scene.
    settings("Attic").building = "Barn"
    assert at() == [0.0, 2.6, 0.0]
    settings("Attic").building = "House"
    assert at() == [0.0, 2.6, 5.1]
    other = bpy.data.scenes.new("Other")
    attic = root("Attic")
    for c in list(attic.users_collection):
        c.objects.unlink(attic)
    other.collection.objects.link(attic)
    ui.auto_reload()
    assert near((attic.location.z,), (0.0,)) and at()[:2] == [0.0, 2.6]
    bpy.data.scenes.remove(other)
    ctx.scene.collection.objects.link(attic)
    ui.auto_reload()
    assert at() == [0.0, 2.6, 5.1]

    # Renamed on one storey after another, from the top, the bottom or the middle: in the same order,
    # and among what is there already, on top.
    for order, name in ((2, 1, 0), "Home"), ((0, 1, 2), "Villa"), ((1, 2, 0), "House"):
        for i in order:
            settings(("Plan", "First", "Attic")[i]).building = name
        assert at() == [0.0, 2.6, 5.1], (order, at())
    settings("First").building = "Barn"
    for name in ("Attic", "Plan"):
        settings(name).building = "Barn"
    assert at() == [0.0, 2.6, 5.1]
    # It is one building no more: the next to come in goes on top, whatever it was before.
    settings("Plan").building = "House"
    settings("Plan").building = "Barn"
    assert at() == [4.9, 0.0, 2.5], at()
    # (With what the timer has seen: a plan stacked before that was kept.)
    for name in ("Plan", "First", "Attic"):
        del root(name)[plan.BUILDING]
    ui.auto_reload()
    for name in ("Attic", "First", "Plan"):
        settings(name).building = "House"
    assert at() == [4.9, 0.0, 2.5], at()
    for _ in range(2):
        storeys.move(root("Plan"), -1)
    assert at() == [0.0, 2.6, 5.1]

    # One that is in another scene too stands where it does, whichever is showing; and plans that share
    # no scene but with it are of its building.
    other = bpy.data.scenes.new("Another")
    other.collection.children.link(bpy.data.collections["First"])
    before = [r.location.z for r in map(root, ("Plan", "First", "Attic"))]
    for scene in (other, ctx.scene):
        with ctx.temp_override(scene=scene):
            storeys.stack()
            assert [r.location.z for r in map(root, ("Plan", "First", "Attic"))] == before
    attic = bpy.data.collections["Attic"]
    ctx.scene.collection.children.unlink(attic)
    other.collection.children.link(attic)
    ui.auto_reload()
    assert [r.name for r in storeys.storeys_of(root("Attic"))] == ["Plan", "First", "Attic"]
    ctx.scene.collection.children.link(attic)
    bpy.data.scenes.remove(other)

    # Another scale: each is at its level again once its sizes are, with one typed the same height.
    settings("First").level = 3.0
    ctx.scene.unit_settings.scale_length = 0.01
    f.drift(lambda data: data.update(wall_height=2.8))
    for name in paths:
        drift(name, lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    assert near(at(), (0.0, 300.0, 550.0), 1e-2), at()
    # Saved and opened, it is as it was, and goes on.
    blend = os.path.join(f.dir, "House.blend")
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    bpy.ops.wm.open_mainfile(filepath=blend)
    settings("First").own_level = False
    assert near(at(), (0.0, 280.0, 530.0), 1e-2), at()
    assert [r.name for r in storeys.storeys_of(root("Attic"))] == ["Plan", "First", "Attic"]
    shutil.rmtree(f.dir)


def area(obj):
    """How big a flat mesh is, and which way it faces."""
    faces = obj.data.polygons
    return sum(p.area for p in faces), {round(p.normal.z) for p in faces}


def floors():
    """A floor to each room and under each door, and ceilings if they are wanted."""
    f = Following()
    ctx = bpy.context
    kitchen, bedroom, studio, store = (r["id"] for r in f.first["rooms"])
    sizes = {kitchen: 2.85 * 3.8, bedroom: 1.85 * 3.8, studio: 4.875 * 4.75 - 0.5 * 0.25, store: 2.875 * 4.75}
    floor = lambda room: f.part("floor {}".format(room))  # noqa: E731
    ceiling = lambda room: f.part("ceiling {}".format(room))  # noqa: E731
    for room, size in sizes.items():
        got, faces = area(floor(room))
        assert abs(got - size) < 1e-6 and faces == {1}, (room, got, size)
        assert {v.co.z for v in floor(room).data.vertices} == {0.0}
    names = [floor(r).name for r in sizes]
    assert names == ["101 Kitchen", "102 Bedroom", "103 Studio", "Store"], names
    assert bpy.data.collections["Plan floors"].objects.get("101 Kitchen") == floor(kitchen)

    # Under the doors and the plain opening, and not under a window: no gap, and nothing over
    # the wall's own underside.
    doors = {"o4": 0.9 * 0.2, "o5": 0.8 * 0.1, "o10": 1.6 * 0.25, "o11": 1.2 * 0.25}
    under = {n: f.part("doorway {}".format(n)) for n in doors}
    for n, size in doors.items():
        assert abs(area(under[n])[0] - size) < 1e-6, n
    assert under["o5"].name == "D02 floor"
    there = plan.of_plan(bpy.data.objects, f.root[plan.PLAN])
    assert sorted(p for p in there if p.startswith("doorway ")) == sorted(
        "doorway {}".format(n) for n in doors
    )
    laid = [o for p, os in there.items() if p.startswith(("floor ", "doorway ")) for o in os]
    whole = sum(area(o)[0] for o in laid)
    assert abs(whole - sum(sizes.values()) - sum(doors.values())) < 1e-5
    # (With the undersides of the walls, that is all there is within them, and once.)
    walls = f.parts("walls")
    under_walls = sum(
        p.area for o in walls for p in o.data.polygons
        if p.normal.z < -0.5 and o.data.vertices[p.vertices[0]].co.z == 0.0
        and o != f.walls("w3")
    )
    assert abs(whole + under_walls - (5.2 * 4.2 + 8.25 * 5.25)) < 1e-5, (whole, under_walls)

    # Renamed and reshaped in Drift: the same object, its material kept.
    oak = bpy.data.materials.new("Oak")
    first, tiles = floor(kitchen), under["o5"]
    first.data.materials.append(oak)
    tiles.data.materials.append(oak)
    first.location.z = 0.02

    def change(data):
        room = data["rooms"][0]
        room["name"] = "Dining"
        for knot in room["outline"]["outer"]["knots"]:
            for p in knot.values():
                p[1] = 0.1 + (p[1] - 0.1) * 2.0

    f.drift(change)
    assert floor(kitchen) == first and first.name == "101 Dining"
    assert abs(area(first)[0] - 2.0 * sizes[kitchen]) < 1e-6
    assert first.data.materials[0] == oak and abs(first.location.z - 0.02) < 1e-6
    first.name = "Tiled"
    f.back()
    assert first.name == "Tiled", "renamed here"

    # Ceilings: none until they are asked for, then at the wall height, facing down.
    assert "Ceilings" in panel(first) and not f.parts("ceiling {}".format(kitchen))
    f.root.drift_plan_settings.ceilings = True
    top = ceiling(studio)
    assert top.name == "103 Studio ceiling"
    got, faces = area(top)
    assert abs(got - sizes[studio]) < 1e-6 and faces == {-1}
    at = lambda o: {round(v.co.z, 6) for v in o.data.vertices}  # noqa: E731
    assert at(top) == {2.4}
    top.data.materials.append(oak)
    f.root.drift_plan_settings.wall_height = 2.7
    assert at(top) == {2.7} and at(floor(studio)) == {0.0}
    bpy.ops.ed.undo_push(message="Ceilings")
    # Off, they are hidden and not for clearing out; on again, they are the same ones.
    f.root.drift_plan_settings.ceilings = False
    assert top.hide_viewport and not plan.gone(f.root)
    f.drift(lambda data: data["rooms"][2].update(name="Workshop"))
    assert top.hide_viewport
    f.root.drift_plan_settings.ceilings = True
    assert not top.hide_viewport and ceiling(studio) == top and top.data.materials[0] == oak
    assert top.name == "103 Workshop ceiling"
    f.back()
    assert top.name == "103 Studio ceiling"

    # A room Drift can't find the area of just now stays as it was, the floor under its door too.
    def lose(data):
        gone = data["rooms"].pop(2)["id"]
        for group in data["walls"]:
            for o in group["openings"]:
                o["rooms"] = [r for r in o.get("rooms", []) if r != gone]
        return gone

    f.drift(lambda data: data.update(held=[lose(data)]))
    assert not (floor(studio).hide_viewport or top.hide_viewport)
    assert not f.part("doorway o10").hide_viewport
    # Deleted, it goes, and comes back the same.
    f.drift(lambda data: data.pop("held"))
    was = floor(studio)
    assert was.hide_viewport and top.hide_viewport and f.part("doorway o10").hide_viewport
    f.back()
    assert floor(studio) == was and not was.hide_viewport and not top.hide_viewport

    # Duplicated here, a floor is the user's. Deleted here, it stays deleted.
    mine = first.copy()
    ctx.scene.collection.objects.link(mine)
    bpy.data.objects.remove(floor(store))
    f.drift(lambda data: data["rooms"][0].update(number="1"))
    assert plan.PLAN not in mine and floor(kitchen) == first
    assert not f.parts("floor {}".format(store))
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert floor(store)

    # Asked for while something is being edited, ceilings wait for that to be done.
    f = Following()
    own = bpy.data.objects.new("Own", bpy.data.meshes.new("Own"))
    ctx.scene.collection.objects.link(own)
    ctx.view_layer.objects.active = own
    bpy.ops.object.mode_set(mode="EDIT")
    f.root.drift_plan_settings.ceilings = True
    ui.auto_reload()
    assert not f.parts("ceiling {}".format(studio))
    bpy.ops.object.mode_set(mode="OBJECT")
    ui.auto_reload()
    assert ceiling(studio)
    # A file from before there were rooms, in a scene in millimetres.
    f.drift(lambda data: data.pop("rooms"))
    assert floor(kitchen).hide_viewport
    f.back()
    ctx.scene.unit_settings.scale_length = 0.001
    f.drift(lambda data: data["rooms"][0].update(name="Scullery"))
    assert near(extent(floor(kitchen)), (2850.0, 3800.0, 0.0), 1e-2)
    assert near([v.co.z for v in ceiling(kitchen).data.vertices], [2400.0] * 4, 1e-2)
    shutil.rmtree(f.dir)


def shown(obj):
    """The corners of what an instance shows, in the scene."""
    dg = bpy.context.evaluated_depsgraph_get()
    dg.update()
    return [
        i.matrix_world @ v.co
        for i in dg.object_instances
        if i.is_instance and i.parent.original == obj
        for v in i.object.data.vertices
    ]


def bounds(points):
    return [(min(p[i] for p in points), max(p[i] for p in points)) for i in range(3)]


def doors():
    """Something in each door and window, in its gap, or a model in its place."""
    from mathutils import Vector

    f = Following()
    ctx = bpy.context
    door, inner, double = f.part("opening o4"), f.part("opening o5"), f.part("opening o10")
    window, bow = f.part("opening o6"), f.part("opening o7")
    assert [o.name for o in (door, inner, double, window, bow)] == ["D01", "D02", "D03", "W01", "W02"]
    assert not f.parts("opening o11"), "a plain opening has nothing in it"
    assert door.name in bpy.data.collections["Layer 1"].objects

    def fits(sill=0.9):
        """Each within its gap, to a millimetre, and most of the way across it."""
        scale = ctx.scene.unit_settings.scale_length
        with open(f.path, encoding="utf-8") as file:
            data = json.load(file)
        for group in data["walls"]:
            for o in group["openings"]:
                if o["kind"] == "opening":
                    continue
                obj = f.part("opening {}".format(o["id"]))
                there = obj.matrix_world.inverted()
                low = sill if o["kind"] == "window" else 0.0
                high = low + o.get("height", 1.2)
                corners = [k["co"] for side in o["sides"] for k in side["knots"]]
                gap = bounds([
                    there @ (Vector((x, y, z)) / scale) for x, y in corners for z in (low, high)
                ])
                got = bounds([there @ p for p in shown(obj)])
                for (a, b), (c, d) in zip(gap, got):
                    assert (c - a) * scale > -1e-3 and (b - d) * scale > -1e-3, (obj.name, gap, got)
                assert got[0][1] - got[0][0] > 0.9 * (gap[0][1] - gap[0][0]), (obj.name, gap, got)
                assert abs(got[2][0] - gap[2][0]) * scale < 6e-3, "from its sill"
                assert abs(got[2][1] - gap[2][1]) * scale < 1e-3, "to its head"

    fits()
    for obj in (door, inner, double, window, bow):
        (drawn,) = plan.symbol_of(obj).objects
        assert volume(drawn) > 0.0

    def leaf(obj):
        """Where the foot of a door's leaf is: 5 mm off the floor."""
        return bounds([p for p in shown(obj) if abs(p.z - obj.location.z - 0.005) < 1e-4])

    # Against the face it swings to: the front door's to the room, over y = 0; the other's to the
    # bedroom, right of x = 3.
    assert near(leaf(door)[1], (0.065, 0.1), 1e-5), leaf(door)
    assert near(leaf(inner)[0], (3.015, 3.05), 1e-5), leaf(inner)
    assert near(door.matrix_world.translation, (1.7, 0.1, 0.0)), "hinged at the far jamb"

    # Hung on the other side, and swung the other way: the same object, mirrored, then moved.
    door.location.z = 0.01
    flip = lambda **to: lambda d: d["walls"][0]["openings"][0]["symbol"].update(to)  # noqa: E731
    f.drift(flip(hand="right", at=[0.8, 0.1], mirror=True))
    assert f.part("opening o4") == door and door.scale.x == -1.0
    assert near(door.location, (0.8, 0.1, 0.01)), "still raised as it was here"
    assert near(leaf(door)[1], (0.065, 0.1), 1e-5)
    assert near(door.matrix_world @ Vector((0.9, 0.0, 0.0)), (1.7, 0.1, 0.01))
    f.drift(flip(hand="left", facing="right", at=[0.8, -0.1], angle=0.0, mirror=False))
    assert f.part("opening o4") == door and door.scale.x == 1.0
    assert near(leaf(door)[1], (-0.1, -0.065), 1e-5)
    f.back()
    door.location.z = 0.0

    # Windows go by the plan's sill, a sill of their own, and the height of their walls.
    f.root.drift_plan_settings.sill_height = 0.5
    fits(0.5)
    own = f.walls("w1", "w2").drift_walls_settings
    own.windows[0].own_sill = True
    own.windows[0].sill = 1.0
    assert near(bounds(shown(window))[2], (1.0, 2.2)) and near(bounds(shown(bow))[2], (0.5, 1.7))
    own.own_height = True
    own.height = 1.8
    assert near(bounds(shown(window))[2], (1.0, 1.8)) and near(bounds(shown(door))[2], (0.0, 1.8))
    own.own_height = own.windows[0].own_sill = False
    f.root.drift_plan_settings.sill_height = 0.9
    fits()

    # Taller and wider in Drift: the same object and mesh, its material kept.
    drawn = plan.symbol_of(window).objects[0]
    mesh, paint = drawn.data, bpy.data.materials.new("Paint")
    mesh.materials[0] = paint

    def taller(data):
        data["walls"][0]["openings"][2]["height"] = 1.4

    f.drift(taller)
    fits()
    assert plan.symbol_of(window).objects[0].data == mesh and mesh.materials[0] == paint
    f.back()

    # A model for every single door, and another for a type of it, which that goes by first.
    def model(name):
        made = bpy.data.collections.new(name)
        made.objects.link(bpy.data.objects.new(name, bpy.data.meshes.new(name)))
        return made

    single, narrow, paired = model("Panel door"), model("Narrow door"), model("Pair")
    assert [c.name for c in openings.models_for(door)] == ["Door – Single Swing"]
    family, kind = openings.models_for(inner)
    assert kind.name == "Door – Single Swing · 760 × 2080", kind.name
    assert {"Model", "Model for This Type", "Wall Height"} <= set(panel(inner)), panel(inner)
    assert "Model for This Type" not in panel(door)
    family.drift_model = single
    assert door.instance_collection == inner.instance_collection == single
    assert double.instance_collection != single and window.instance_collection != single
    kind.drift_model = narrow
    assert door.instance_collection == single and inner.instance_collection == narrow
    openings.models_for(double)[0].drift_model = paired
    kind.drift_model = None

    def another(data):
        group = data["walls"][0]
        first = group["openings"][0]
        group["openings"].append(dict(first, id="o99", mark="D09"))
        group["openings"][-1]["symbol"] = dict(first["symbol"], at=[2.7, 0.1])
        first["symbol"]["at"] = [1.8, 0.1]

    bpy.ops.ed.undo_push(message="Models")
    f.drift(another)
    assert door.instance_collection == inner.instance_collection == single
    assert near(door.location, (1.8, 0.1, 0.0)) and door.scale.x == 1.0, "not scaled to fit"
    assert f.part("opening o99").instance_collection == single
    # What the update made is a step of its own to undo.
    bpy.ops.ed.undo()
    ctx.view_layer.update()
    assert not f.parts("opening o99")
    for _ in range(3):
        ui.auto_reload()
    assert not f.parts("opening o99")
    (f.root,) = plan.roots()
    door, inner = f.part("opening o4"), f.part("opening o5")
    single = bpy.data.collections["Panel door"]
    assert door.instance_collection == inner.instance_collection == single
    f.back()
    assert openings.models_for(door)[0].drift_model == single

    # Duplicated here, it is the user's; deleted in Drift, hidden; and its wall held, as it was.
    mine = door.copy()
    ctx.scene.collection.objects.link(mine)
    f.drift(lambda data: data["walls"][0]["openings"].pop(0))
    assert door.hide_viewport and not mine.hide_viewport and plan.PLAN not in mine
    f.back()
    assert f.part("opening o4") == door and not door.hide_viewport
    f.drift(lambda data: data.update(held=["w3"]) or data["walls"].pop(1))
    bow = f.part("opening o7")
    assert not bow.hide_viewport and not plan.gone(f.root)
    f.drift(lambda data: data.pop("held"))
    assert bow.hide_viewport
    assert bpy.ops.drift.clear_gone.poll() and plan.clear_gone(f.root) == 3, "it, its wall, its symbol"
    f.back()
    assert f.part("opening o7")
    # Deleted here, it stays deleted until Reload All.
    bpy.data.objects.remove(f.part("opening o6"))
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    assert not f.parts("opening o6")
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert f.part("opening o6")
    # So does what is in it: its simple door stays deleted until then, and one whose
    # collection is deleted goes in the next.
    inside = lambda: [o.name for o in f.part("opening o4").instance_collection.objects]  # noqa: E731
    openings.models_for(f.part("opening o4"))[0].drift_model = None
    first = inside()
    bpy.data.objects.remove(plan.symbol_of(f.part("opening o4")).objects[0])
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.1]))
    assert first == ["D01 symbol"] and inside() == []
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert inside() == first
    paint = bpy.data.materials.new("Paint")
    simple = plan.symbol_of(f.part("opening o4")).objects[0]
    simple.data.materials[0] = paint
    bpy.data.collections.remove(plan.symbol_of(f.part("opening o4")))
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.2]))
    assert inside() == first and simple.data.materials[0] == paint
    openings.models_for(f.part("opening o10"))[0].drift_model = None
    ctx.view_layer.update()
    fits()

    # In millimetres, and from a file that doesn't say what is in them.
    ctx.scene.unit_settings.scale_length = 0.001
    f.back()
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    ctx.view_layer.update()
    fits()

    def older(data):
        for group in data["walls"]:
            for o in group["openings"]:
                o.pop("symbol", None)

    f.drift(older)
    assert f.part("opening o4").hide_viewport and not f.walls("w1", "w2").hide_viewport
    shutil.rmtree(f.dir)


def painted(obj):
    """Where each of an object's materials is: the middles of its faces, by its name."""
    out = {}
    for p in obj.data.polygons:
        material = obj.material_slots[p.material_index].material
        out.setdefault(material and material.name, []).append((*p.center, *p.normal))
    return out


def surfaces():
    """Materials from layers, a slot for each side of a wall, and UVs."""
    from drift_profiles import solids

    f = Following()
    ctx = bpy.context
    house, studio = f.walls("w1", "w2"), f.walls("w8")
    slots = lambda o: [s.material and s.material.name for s in o.material_slots]  # noqa: E731

    # One for each layer, on what is new on it, and the walls' tops in their fill's color.
    assert slots(house) == ["Layer 1"] * 4, slots(house)
    assert slots(studio) == ["Layer 1", "Layer 1", "Wall fill", "Layer 1"], slots(studio)
    assert slots(f.part("lines l1")) == ["Furniture"]
    window = plan.symbol_of(f.part("opening o6")).objects[0]
    assert slots(window) == ["Layer 1"] * 2
    assert {p.material_index for p in window.data.polygons} == {0, 1}
    furniture = bpy.data.materials["Furniture"]
    orange = [((c / 255.0 + 0.055) / 1.055) ** 2.4 for c in (200, 80, 20)]
    base = lambda m: m.node_tree.nodes["Principled BSDF"].inputs["Base Color"]  # noqa: E731
    assert near(furniture.diffuse_color, orange) and near(base(furniture).default_value, orange)
    assert "Outside" in panel(house) and "Reveals" in panel(house), panel(house)

    # As Drift has it, and its own from when it is changed here.
    def restyle(name, color):
        return lambda d: d["layers"][1].update(name=name, color=color)

    f.drift(restyle("Chairs", [0, 255, 0]))
    assert furniture.name == "Chairs" and near(furniture.diffuse_color, (0.0, 1.0, 0.0))
    furniture.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.1
    f.drift(restyle("Tables", [0, 0, 255]))
    assert furniture.name == "Chairs" and near(base(furniture).default_value, (0.0, 1.0, 0.0))
    count = len(bpy.data.materials)
    f.back()
    assert len(bpy.data.materials) == count and furniture.name == "Chairs"

    # Each side of the walls painted apart, and a slot of the user's own.
    paints = [bpy.data.materials.new(n) for n in ("Brick", "Plaster", "Cap", "Trim", "Own")]
    brick, plaster, cap, trim, own = paints
    for k, m in enumerate(paints[:4]):
        house.material_slots[k].material = m
    house.data.materials.append(own)
    before = painted(house)
    # The front door is in the wall along y = 0, and its room is above that.
    y = lambda name: {round(p[1], 6) for p in before[name] if abs(p[1]) < 0.11}  # noqa: E731
    assert y("Brick") == {-0.1} and y("Plaster") == {0.1}, (y("Brick"), y("Plaster"))
    assert all(abs(p[5]) > 0.99 for p in before["Cap"])

    def slide(data):
        door = data["walls"][0]["openings"][0]
        jambs = {k["co"][0] for side in door["sides"] for k in side["knots"]}
        loops = [r["outer"] for r in data["walls"][0]["regions"]] + door["sides"]
        for k in [k for loop in loops for k in loop["knots"]]:
            if abs(k["co"][1]) < 0.11 and k["co"][0] in jambs:
                for key in ("co", "left", "right"):
                    k[key][0] += 0.3

    def sides_hold():
        """Each paint on the faces it was given, by where they are and the way they face."""
        got = painted(house)
        assert set(got) == {"Brick", "Plaster", "Cap", "Trim"}, set(got)
        assert volume(house) > 0.0
        for x, y_, z, nx, ny, nz in got["Brick"]:
            assert abs(nz) < 1e-6 and (x < 0 or y_ < 0 or x > 5 or y_ > 4), "round the outside"
        for x, y_, z, nx, ny, nz in got["Plaster"]:
            assert abs(nz) < 1e-6 and 0 < x < 5 and 0 < y_ < 4
        for x, y_, z, nx, ny, nz in got["Cap"]:
            assert abs(nz) > 0.99 and (z < 1e-6 or z > 2.399)
        return got

    sides_hold()
    was = volume(house)
    f.drift(slide)
    got = sides_hold()
    assert abs(volume(house) - was) < 1e-5 and sorted(got["Brick"]) != sorted(before["Brick"])
    assert slots(house) == ["Brick", "Plaster", "Cap", "Trim", "Own"]
    # An opening filled in, and one put back.
    f.drift(lambda d: d["walls"][0]["openings"].pop(0))
    assert slots(house) == ["Brick", "Plaster", "Cap", "Trim", "Own"]
    f.back()
    assert {n: sorted(ps) for n, ps in painted(house).items()} == {
        n: sorted(ps) for n, ps in before.items()
    }

    # Joined to another run and parted from it: each keeps its own.
    bow = f.walls("w3")
    bow.material_slots[0].material = trim

    def join(data):
        a, b, *rest = data["walls"]
        for key in ("walls", "regions", "openings"):
            a[key] += b[key]
        data["walls"] = [a] + rest

    f.drift(join)
    assert slots(house)[:4] == ["Brick", "Plaster", "Cap", "Trim"]
    f.back()
    assert slots(house)[0] == "Brick" and slots(bow) == ["Trim", "Layer 1", "Layer 1", "Layer 1"]
    sides_hold()
    # Faces the user gave to a slot of their own go back when the walls change.
    house.data.polygons[0].material_index = 4
    f.drift(lambda d: d["copies"][0].update(at=[1.0, 1.0]))
    assert house.data.polygons[0].material_index == 4, "not before that"
    f.root.drift_plan_settings.wall_height = 2.5
    f.root.drift_plan_settings.wall_height = 2.4
    sides_hold()

    # A layer's material deleted here stays so, for what is new too, until Reload All.
    bpy.ops.ed.undo_push(message="Painted")
    bpy.data.materials.remove(bpy.data.materials["Layer 1"])

    def another(data):
        data["walls"].append(dict(data["walls"][1], walls=["w99"], openings=[]))
        data["layers"].append({"id": "l9", "name": "New", "color": [255, 0, 0], "visible": True})
        data["curves"].append(dict(data["curves"][0], layer="l9"))

    f.drift(another)
    assert slots(f.walls("w99")) == [None] * 4 and "Layer 1" not in bpy.data.materials
    red = bpy.data.materials["New"]
    assert slots(f.part("lines l9")) == ["New"] and near(red.diffuse_color, (1.0, 0.0, 0.0))
    # One of its own to undo, with what it is on.
    bpy.ops.ed.undo()
    ctx.view_layer.update()
    for _ in range(3):
        ui.auto_reload()
    assert not f.parts("lines l9") and "New" not in bpy.data.materials
    (f.root,) = plan.roots()
    f.drift(lambda d: d["copies"][0].update(at=[1.5, 1.0]))
    assert slots(f.part("lines l9")) == ["New"]
    house, bow = f.walls("w1", "w2"), f.walls("w3")
    if "Layer 1" in bpy.data.materials:
        bpy.data.materials.remove(bpy.data.materials["Layer 1"])
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert slots(f.walls("w99")) == ["Layer 1"] * 4 and slots(bow)[1] == "Layer 1"
    assert slots(house)[:4] == ["Brick", "Plaster", "Cap", "Trim"]
    # A copy of it made here is the user's.
    copied = bpy.data.materials["Layer 1"].copy()
    f.drift(lambda d: d["layers"][0].update(color=[255, 255, 255]))
    assert plan.PLAN not in copied and near(copied.diffuse_color, (0.8, 0.8, 0.8))
    assert near(bpy.data.materials["Layer 1"].diffuse_color, (1.0, 1.0, 1.0))

    # One that nothing uses isn't saved, which isn't deleting it. (What was deleted stays so.)
    f = Following()
    mine = bpy.data.materials.new("Mine")
    for obj in bpy.data.objects:
        for slot in obj.material_slots:
            if slot.material.name in ("Layer 1", "Furniture"):
                slot.material = mine
    bpy.data.materials.remove(bpy.data.materials["Furniture"])
    blend = os.path.join(f.dir, "Scene.blend")
    known = f.root[plan.KNOWN]
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    assert f.root[plan.KNOWN] == known, "still here, it can be deleted yet"
    bpy.ops.wm.open_mainfile(filepath=blend)
    assert "Layer 1" not in bpy.data.materials

    def add_two(data):
        for wall, layer in (("w98", "l0"), ("w99", "l1")):
            data["walls"].append(dict(data["walls"][1], walls=[wall], openings=[], layer=layer))
            data["walls"][-1].pop("fill", None)

    f.drift(add_two)
    assert slots(f.walls("w98")) == ["Layer 1"] * 4 and slots(f.walls("w99")) == [None] * 4
    shutil.rmtree(f.dir)

    # Walls from before they had slots, with one material: it goes on covering them.
    f = Following()
    house, bow = f.walls("w1", "w2"), f.walls("w3")
    one = bpy.data.materials.new("One")
    for obj in (house, bow):
        obj.data.materials.clear()
        del obj.data[materials.SLOTS]
    house.data.materials.append(one)
    f.root.drift_plan_settings.wall_height = 2.5
    assert slots(house) == ["One"] * 4 and slots(bow) == [None] * 4
    f.drift(slide)
    assert set(painted(house)) == {"One"} and slots(bow) == [None] * 4
    # Told by a file that doesn't say which faces are inside: all of them outside.
    house.material_slots[1].material = bpy.data.materials.new("Two")

    def older(data):
        for group in data["walls"]:
            for region in group["regions"]:
                del region["faces"]
            for o in group["openings"]:
                del o["faces"]

    f.drift(older)
    assert set(painted(house)) == {"One"}

    # UVs in metres: a wall 5 m long, in a scene in millimetres, with a UV map renamed here.
    def plain(data):
        corners = [[0.0, 0.0], [5.0, 0.0], [5.0, 0.2], [0.0, 0.2]]
        knots = [{"co": p, "left": p, "right": p} for p in corners]
        region = {"outer": {"closed": True, "knots": knots}, "holes": [], "faces": ["oooo"]}
        data["walls"][0].update(regions=[region], openings=[])

    house.data.uv_layers[0].name = "Bricks"
    ctx.scene.unit_settings.scale_length = 0.001
    f.drift(plain)
    mesh = house.data
    assert [u.name for u in mesh.uv_layers] == ["Bricks"]
    uv = lambda m, p: [tuple(m.uv_layers.active.data[i].uv) for i in p.loop_indices]  # noqa: E731
    size = lambda uvs: [max(c) - min(c) for c in zip(*uvs)]  # noqa: E731
    front = next(p for p in mesh.polygons if p.normal.y < -0.9)
    assert near(size(uv(mesh, front)), (5.0, 2.5)), uv(mesh, front)
    top = next(p for p in mesh.polygons if p.normal.z > 0.9)
    assert near(size(uv(mesh, top)), (5.0, 0.2))
    # Round the curved wall, each face goes on where the last stopped.
    mesh = bow.data
    ends = {}
    for p in mesh.polygons:
        if p.material_index in (solids.OUTSIDE, solids.INSIDE):
            for i, place in zip(p.vertices, uv(mesh, p)):
                ends.setdefault(tuple(round(c, 3) for c in mesh.vertices[i].co[:2]), set()).add(
                    round(place[0], 4)
                )
    assert len(ends) > 20 and sum(len(us) > 1 for us in ends.values()) == 1, ends
    # And on floors, ceilings and what is in the openings.
    f.root.drift_plan_settings.ceilings = True
    kitchen = f.first["rooms"][0]["id"]
    for obj in (f.part("floor " + kitchen), f.part("ceiling " + kitchen)):
        (p,) = obj.data.polygons
        assert near(size(uv(obj.data, p)), (2.85, 3.8))
    door = plan.symbol_of(f.part("opening o10")).objects[0].data
    leaf = max(door.polygons, key=lambda p: p.area)
    corners = [tuple(door.vertices[i].co / 1000.0) for i in leaf.vertices]
    x, _, z = size(corners)
    assert near(size(uv(door, leaf)), (x, z)) and x > 0.7 and leaf.material_index == 1, (
        size(uv(door, leaf)), size(corners), leaf.material_index
    )
    shutil.rmtree(f.dir)


def faults():
    """One bad file is said once, and nothing else stops following."""
    f = Following()
    ctx = bpy.context
    trim = os.path.join(f.dir, "Trim.drift-profiles.json")
    shutil.copy(FIXTURE, trim)
    crown, _ = ui.import_profiles(ctx, trim, {"b2": "XY", "b3": "XZ"})
    with open(trim, "wb") as out:
        out.write(b"\xff\xfe\x00 not text")
    os.utime(trim, ns=(1, 1))
    f.drift(lambda data: data["copies"][0].update(at=[1.0, 3.0]))
    assert near(f.part("copy i13").location, (1.0, 3.0, 0.0)), "the plan follows all the same"
    assert "Trim.drift-profiles.json" in ctx.window_manager.drift_status
    assert not curves.changed() and shape(crown)

    breaks = (
        lambda d: d["layers"][0].pop("id"),
        lambda d: d["copies"][0].pop("at"),
        lambda d: d["copies"][0].update(at=[1.0, None]),
        lambda d: d["curves"][0]["loops"][0].pop("closed"),
        lambda d: d["curves"].append("nonsense"),
        lambda d: d["walls"][0]["openings"][0].update(sides=[]),
        lambda d: d["walls"][0].update(regions=None),
        lambda d: d["blocks"][0]["sets"][0]["loops"][0]["knots"].append({"co": [0.0, 0.0]}),
        lambda d: d.update(copies={}),
        lambda d: d["rooms"][0].pop("outline"),
        lambda d: d["rooms"][0]["outline"].update(outer=None),
        lambda d: d["rooms"][0]["outline"]["outer"].update(knots=[]),
        lambda d: d["walls"][0]["openings"][0].update(rooms="h1"),
        lambda d: d["walls"][0]["openings"][0].update(symbol=None),
        lambda d: d["walls"][0]["openings"][0]["symbol"].update(jamb=[0.1]),
        lambda d: d["walls"][0]["openings"][0]["symbol"].pop("mirror"),
        lambda d: d["walls"][0]["openings"][1]["symbol"].update(type=5),
        lambda d: d["marks"][0].update(points=None),
        lambda d: d["layers"][1].update(color="red"),
        lambda d: d["walls"][2].update(fill=[1, 2]),
        lambda d: d["walls"][0]["regions"][0].update(faces=["io"]),
        lambda d: d["walls"][0]["openings"][0].update(faces="i"),
        lambda d: d["walls"][0].update(heights={"w1": None}),
        lambda d: d["walls"][0]["openings"][0].update(sill=-1.0),
    )
    for change in breaks:
        f.back()
        assert ctx.window_manager.drift_status.startswith("Updated"), ctx.window_manager.drift_status
        f.drift(change)
        assert "Plan.drift-link.json:" in ctx.window_manager.drift_status
        assert plan.changed(ctx.scene) == [], "said once"
        assert volume(f.walls("w1", "w2")) > 0.0
    # A fault of the add-on's own, too.
    f.back()
    real = plan.Update.walls
    plan.Update.walls = lambda self: 1 / 0
    try:
        f.drift(lambda data: data["copies"][0].update(at=[1.0, 1.0]))
    finally:
        plan.Update.walls = real
    assert "could not be updated" in ctx.window_manager.drift_status
    assert plan.changed(ctx.scene) == []
    f.back()

    # A plan linked from another .blend can't be changed here, and nothing tries to.
    blend = os.path.join(f.dir, "Library.blend")
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    with bpy.data.libraries.load(blend, link=True) as (there, here):
        here.collections = ["Plan"]
    ctx.scene.collection.children.link(bpy.data.collections["Plan"])
    ctx.scene.drift_auto_reload = True
    count = len(bpy.data.objects)
    rewrite(f.path, lambda data: data["copies"].pop())
    ui.auto_reload()
    assert plan.roots() == [] and len(bpy.data.objects) == count
    shutil.rmtree(f.dir)


def solid(vertices, faces):
    """A mesh of these, to be linked somewhere."""
    mesh = bpy.data.meshes.new("Solid")
    mesh.from_pydata(vertices, [], faces)
    return mesh


def box(x, y, z):
    """A box from the origin, its faces looking out."""
    corners = [(i * x, j * y, k * z) for k in (0, 1) for j in (0, 1) for i in (0, 1)]
    faces = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    return solid(corners, faces)


def gable():
    """A gable roof for the plan's house, 0.2 m thick, resting on its walls."""
    end = [(-0.4, 2.175), (2.0, 3.975), (4.4, 2.175), (4.4, 2.375), (2.0, 4.175), (-0.4, 2.375)]
    vertices = [(x, y, z) for x in (-0.5, 5.5) for y, z in end]
    sides = [(i, i + 6, (i + 1) % 6 + 6, (i + 1) % 6) for i in range(6)]
    return solid(vertices, [tuple(range(6)), tuple(range(11, 5, -1))] + sides)


def put(mesh, name, collection, material=None):
    if material:
        mesh.materials.append(bpy.data.materials.new(material))
    obj = bpy.data.objects.new(name, mesh)
    collection.objects.link(obj)
    return obj


class Read:
    """What a model file says, by object: its corners, and its faces with their materials."""

    def __init__(self, path):
        with open(path, encoding="utf-8", newline="") as f:
            self.text = f.read()
        lines = self.text.split("\n")
        assert lines[:4] == ["# Drift model 1", "# source: Plan.drift", "# unit: m", "# up: Z"]
        assert lines.pop() == ""
        self.vertices, self.objects, material = [], {}, None
        # (After the first lines come those of the cameras sent as views.)
        self.own = [json.loads(x[len(objs.OWN) :]) for x in lines if x.startswith(objs.OWN)]
        for line in (x for x in lines[4:] if not x.startswith((objs.CAMERA, objs.OWN))):
            what, _, rest = line.partition(" ")
            if what == "v":
                self.vertices.append(tuple(float(x) for x in rest.split()))
            elif what == "o":
                assert rest not in self.objects, rest
                faces = self.objects[rest] = []
            elif what == "usemtl":
                material = rest or None
            else:
                assert what == "f", line
                faces.append((tuple(int(i) - 1 for i in rest.split()), material))

    def size(self, name):
        """The lowest and the highest corner of an object."""
        at = [self.vertices[i] for f, _ in self.objects[name] for i in f]
        return tuple(min(c) for c in zip(*at)), tuple(max(c) for c in zip(*at))

    def materials(self, name):
        return {m for _, m in self.objects[name]}

    def volume(self, name):
        """Of an object, which must be closed, and its faces look out."""
        sides, six = set(), 0.0
        for face, _ in self.objects[name]:
            for i, a in enumerate(face):
                assert (face[i - 1], a) not in sides, name
                sides.add((face[i - 1], a))
            (ax, ay, az), *rest = (self.vertices[i] for i in face)
            for (bx, by, bz), (cx, cy, cz) in zip(rest, rest[1:]):
                six += ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)
        assert all((b, a) in sides for a, b in sides), "{} isn't closed".format(name)
        assert six > 0.0, "{} is inside out".format(name)
        return six / 6.0


def ids():
    """What there is in the .blend."""
    kinds = (bpy.data.scenes, bpy.data.objects, bpy.data.meshes, bpy.data.collections, bpy.data.curves)
    return [[(x.name, x.users) for x in kind] for kind in kinds]


def sent():
    """The model going back to Drift: the plan with a roof on it, just as the file Drift's own tests
    read has it."""
    f = Following()
    home = bpy.data.collections["Plan"]
    roof = put(gable(), "Roof", home, "Tiles")
    before = ids()
    ui.select(bpy.context, [f.walls("w1", "w2")])
    assert bpy.ops.drift.send_model() == {"FINISHED"}
    assert "Sent Plan's model to Drift" in bpy.context.window_manager.drift_status
    assert ids() == before, "nothing is left of it here"
    path = os.path.join(f.dir, "Plan.drift-model.obj")
    assert sorted(os.listdir(f.dir)) == ["Plan.drift-link.json", "Plan.drift-model.obj"]
    got = Read(path)
    if os.environ.get("DRIFT_BLESS"):
        shutil.copy(path, MODEL)
    assert objs.same(got.text, Read(MODEL).text), "not as the fixture (DRIFT_BLESS=1 writes it)"

    # The same names as here, a floor for each room, and none of the lines.
    assert {"Walls", "Roof", "D01", "W01", "101 Kitchen", "D01 floor"} <= set(got.objects), got.objects
    assert not {"Layer 1", "Furniture", "Bed"} & set(got.objects), got.objects
    lo, hi = got.size("Roof")
    assert near(lo, (-0.5, -0.4, 2.175)) and near(hi, (5.5, 4.4, 4.175)), (lo, hi)
    assert abs(got.volume("Roof") - 6.0 * 4.8 * 0.2) < 1e-4
    assert got.materials("Roof") == {"Tiles"} and got.materials("Walls") == {"Layer 1"}
    lo, hi = got.size("Walls")
    assert near(lo, (-0.1, -0.1, 0.0)) and near(hi, (5.1, 4.1, 2.4)), (lo, hi)
    for obj in f.parts("walls"):
        assert abs(got.volume(obj.name) - volume(obj)) < 1e-4
    # The door is where the plan has it, and stands up.
    lo, hi = got.size("D01")
    assert near(lo, (0.8, -0.1, 0.0)) and near(hi, (1.7, 0.1, 2.1)), (lo, hi)

    # Put elsewhere here, turned and mirrored, and in a scene in millimetres: the same drawing.
    f.root.location = (3.0, -2.0, 5.0)
    f.root.rotation_euler = (0.0, 0.0, 0.7)
    f.root.scale.x = -1.0
    roof.parent = f.root
    stamp = os.stat(path).st_mtime_ns
    assert not model.send(f.root) and os.stat(path).st_mtime_ns == stamp, "left alone"
    bpy.context.scene.unit_settings.scale_length = 0.001
    ui.reload_and_report(None, bpy.context.scene, always=True)
    roof.scale = (1000.0,) * 3
    model.send(f.root)
    assert objs.same(got.text, Read(path).text, 1e-4)
    shutil.rmtree(f.dir)


def sent_as_shown():
    """What goes and what doesn't, and in what shape."""
    f = Following()
    ctx, path = bpy.context, model.path_of(f.root)
    home, outside = bpy.data.collections["Plan"], bpy.data.collections.new("Site")
    ctx.scene.collection.children.link(outside)
    settings = f.root.drift_plan_settings
    settings.around = outside

    def send():
        model.send(f.root)
        return Read(path)

    # Models in place of symbols: a mirrored bed (of two pieces, one hidden here and one not rendered)
    # and one that is not.
    kit = bpy.data.collections.new("Bed model")
    frame = put(box(2.0, 1.0, 0.4), "Frame", kit, "Oak")
    mattress = put(box(1.0, 1.0, 0.2), "Mattress", kit)
    mattress.location.z = 0.4
    mattress.hide_viewport = True
    aid = put(box(9.0, 9.0, 9.0), "Aid", kit)
    aid.hide_render = True
    beds = {i: f.part("copy " + i) for i in ("i13", "i14", "i15")}
    for bed in beds.values():
        plan.symbol_of(bed).drift_model = kit
    # Modifiers, on what is hidden with the eye and with the monitor.
    lifted = put(box(1.0, 1.0, 1.0), "Lifted", home)
    lifted.modifiers.new("Array", "ARRAY").count = 3
    lifted.hide_set(True)
    away = put(box(1.0, 1.0, 1.0), "Away", outside)
    away.modifiers.new("Solidify", "SOLIDIFY").thickness = 0.0
    away.modifiers.new("Array", "ARRAY").count = 2
    away.hide_viewport = True
    # Mirrored, and made inside out.
    flipped = put(box(1.0, 2.0, 3.0), "Flipped", home)
    flipped.scale = (-1.0, 1.0, 2.0)
    turned = [tuple(p.vertices)[::-1] for p in lifted.data.polygons]
    put(solid([v.co for v in lifted.data.vertices], turned), "Inside out", home)
    # Not rendered, not ticked, in both, and what has no faces.
    put(box(1.0, 1.0, 1.0), "Off", home).hide_render = True
    old = bpy.data.collections.new("Old roof")
    home.children.link(old)
    put(box(1.0, 1.0, 1.0), "Old", old)
    child = ctx.view_layer.layer_collection.children["Plan"].children["Old roof"]
    child.exclude = True
    outside.objects.link(flipped)
    bpy.data.objects.new("Sun", bpy.data.lights.new("Sun", "SUN"))
    outside.objects.link(bpy.data.objects["Sun"])
    # Text and a curve with a thickness, and names no line of a file could have.
    text = bpy.data.curves.new("Sign", "FONT")
    text.body, text.extrude = "O", 0.1
    outside.objects.link(bpy.data.objects.new("Sign # 1\nof 2\\", text))
    rail = bpy.data.curves.new("Rail", "CURVE")
    rail.dimensions, rail.bevel_depth = "3D", 0.05
    rail.splines.new("POLY").points.add(1)
    rail.splines[0].points[1].co = (3.0, 0.0, 0.0, 1.0)
    outside.objects.link(bpy.data.objects.new("Rail", rail))
    # Two materials and a face in neither, and one set on the object.
    two = put(box(1.0, 1.0, 1.0), "Two", home, "Red")
    two.data.materials.append(None)
    two.data.polygons[0].material_index = 1
    two.data.polygons[1].material_index = 7
    own = put(two.data, "Two again", home)
    own.material_slots[0].link = "OBJECT"
    own.material_slots[0].material = bpy.data.materials.new("Blue")
    # What nodes strew, from an object that isn't rendered itself.
    stone = put(box(0.1, 0.1, 0.1), "Stone", outside)
    stone.hide_render = True
    tree = bpy.data.node_groups.new("Strew", "GeometryNodeTree")
    tree.interface.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    node = tree.nodes.new
    line, strew = node("GeometryNodeMeshLine"), node("GeometryNodeInstanceOnPoints")
    info, last = node("GeometryNodeObjectInfo"), node("NodeGroupOutput")
    line.inputs["Count"].default_value = 4
    info.inputs["Object"].default_value = stone
    info.inputs["As Instance"].default_value = True
    tree.links.new(line.outputs["Mesh"], strew.inputs["Points"])
    tree.links.new(info.outputs["Geometry"], strew.inputs["Instance"])
    tree.links.new(strew.outputs["Instances"], last.inputs[0])
    gravel = put(bpy.data.meshes.new("Gravel"), "Gravel", outside)
    gravel.modifiers.new("Strew", "NODES").node_group = tree

    before = ids()
    got = send()
    assert ids() == before
    assert mattress.hide_viewport and away.hide_viewport and lifted.hide_get(), "as they were"
    names = set(got.objects)
    assert not {n for n in names if "Aid" in n or n in ("Off", "Old", "Sun", "Stone")}, names
    for i, bed in beds.items():
        assert bed.name not in names, names
        assert abs(got.volume(bed.name + " Frame") - 0.8) < 1e-5
        assert abs(got.volume(bed.name + " Mattress") - 0.2) < 1e-5
        assert got.materials(bed.name + " Frame") == {"Oak"}
        assert got.materials(bed.name + " Mattress") == {None}, "not oak too"
    # (Turned half round and mirrored: its x to the right, its y down.)
    lo, hi = got.size(beds["i15"].name + " Frame")
    assert near(lo, (4.8, 2.5, 0.0)) and near(hi, (6.8, 3.5, 0.4)), (lo, hi)
    lo, hi = got.size("Lifted")
    assert near(hi, (3.0, 1.0, 1.0)), hi
    assert near(got.size("Away")[1], (2.0, 1.0, 1.0))
    assert abs(got.volume("Flipped") - 12.0) < 1e-4 and abs(got.volume("Inside out") - 1.0) < 1e-5
    assert got.size("Flipped")[0][0] == -1.0
    assert "Sign 1 of 2" in names, names
    assert abs(got.size("Sign 1 of 2")[1][2] - 0.1) < 1e-5
    lo, hi = got.size("Rail")
    assert near((lo[0], hi[0], hi[2]), (0.0, 3.0, 0.05), 1e-3), (lo, hi)
    assert len(got.objects["Rail"]) == len({face for face, _ in got.objects["Rail"]}), "once"
    assert got.materials("Two") == {"Red", None} and got.materials("Two again") == {"Blue", None}
    assert len(got.objects["Gravel Stone"]) == 4 * 6, names

    # The same again, and with something renamed: the names of the rest stay.
    assert not model.send(f.root)
    frame.name = "Boards"
    assert set(send().objects) ^ names == {
        b.name + piece for b in beds.values() for piece in (" Boards", " Frame")
    }

    # Another storey isn't this plan's, wherever its collection is, unless it is asked for.
    upper = os.path.join(f.dir, "Upper.drift-link.json")
    shutil.copy(PLAN, upper)
    second = plan.import_plan(ctx, upper)
    for r in (f.root, second):
        r.drift_plan_settings.building = "House"
    ctx.view_layer.update()
    above = bpy.data.collections["Upper"]
    ctx.scene.collection.children.unlink(above)
    home.children.link(above)
    names = {o.name for o in plan.of_plan(bpy.data.objects, second[plan.PLAN])["walls"]}
    assert not names & set(send().objects)
    settings.around = above
    got = send()
    assert all(near(got.size(n)[0][2:], (2.4,)) for n in names), names
    # The upper one's own model starts at its own floor.
    model.send(second)
    with open(model.path_of(second), encoding="utf-8") as out:
        assert out.readlines()[1] == "# source: Upper.drift\n"

    # Chosen though it is unticked, it still goes.
    settings.around = outside
    ctx.view_layer.layer_collection.children["Site"].exclude = True
    assert "Rail" in send().objects
    # The chosen collection deleted.
    bpy.data.collections.remove(outside)
    assert settings.around is None and "Rail" not in send().objects
    shutil.rmtree(f.dir)


def sent_as_rendered():
    """In what shape: a render's, not the 3D view's; and with nothing broken here by looking."""
    f = Following()
    ctx, path = bpy.context, model.path_of(f.root)
    scene, home = ctx.scene, bpy.data.collections["Plan"]

    def modified(name, kind, collection=home, **values):
        modifier = put(box(1.0, 1.0, 1.0), name, collection).modifiers.new(kind, kind)
        for key, value in values.items():
            setattr(modifier, key, value)
        return modifier

    # Tiles off in the 3D view, a guide off in renders, and a smoother roof in renders.
    off = modified("Tiles", "ARRAY", count=3, show_viewport=False)
    guide = modified("Guide", "ARRAY", count=3, show_render=False)
    smooth = modified("Smooth", "SUBSURF", levels=0, render_levels=2)
    # What cuts another, and is no part of the model itself: as long as in a render, too.
    outside = scene.collection
    cutter = modified("Cutter", "ARRAY", outside, count=2, show_viewport=False)
    cutter.id_data.hide_render = True
    cutter.id_data.location = (0.0, 0.0, 0.5)
    cut = put(box(3.0, 1.0, 1.0), "Cut", home).modifiers.new("Cut", "BOOLEAN")
    cut.object, cut.show_viewport = cutter.id_data, False
    # In a model shown as an instance.
    kit = bpy.data.collections.new("Bed model")
    legs = modified("Legs", "ARRAY", kit, count=4, show_viewport=False)
    bed = f.part("copy i13")
    plan.symbol_of(bed).drift_model = kit
    # Driven by the scene, and in the middle of a frame.
    scene["height"] = 5.0
    lamp = put(box(1.0, 1.0, 1.0), "Lamp", home)
    raised = lamp.driver_add("location", 2).driver
    height = raised.variables.new()
    height.name, height.type = "height", "CONTEXT_PROP"
    height.targets[0].context_property = "ACTIVE_SCENE"
    height.targets[0].data_path = '["height"]'
    raised.expression = "height"
    put(box(1.0, 1.0, 1.0), "Slide", home).driver_add("location", 0).driver.expression = "frame"
    scene.frame_set(3, subframe=0.5)

    before = ids()
    model.send(f.root)
    assert ids() == before
    got = Read(path)
    assert near(got.size("Tiles")[1], (3.0, 1.0, 1.0)) and near(got.size("Guide")[1], (1.0,) * 3)
    assert len(got.objects["Smooth"]) == 6 * 4 * 4, len(got.objects["Smooth"])
    assert abs(got.volume("Cut") - 2.0) < 1e-4, got.volume("Cut")
    assert "Cutter" not in got.objects
    assert len(got.objects[bed.name + " Legs"]) == 4 * 6
    assert near([got.size("Lamp")[0][2], got.size("Slide")[0][0]], (5.0, 3.5))
    assert not any(m.show_viewport for m in (off, cutter, cut, legs)), "as they were"
    assert guide.show_viewport and smooth.levels == 0
    # The user's own scene goes on as it did.
    scene["height"] = 6.0
    scene.frame_set(4)
    assert raised.is_valid
    lamp = lamp.evaluated_get(ctx.evaluated_depsgraph_get())
    assert near((lamp.matrix_world.translation.z,), (6.0,)), lamp.matrix_world

    # More than Drift takes: said, with what it is, before it is written, and the last one is left.
    tree = box(1.0, 1.0, 1.0)
    there = sum(len(face) - 2 for faces in got.objects.values() for face, _ in faces)
    # (Just what there is with a hundred trees.)
    most, objs.MOST = objs.MOST, there + 1200
    try:
        for _ in range(100):
            put(tree, "Tree", home)
        assert model.try_to_send(f.root)[0]
        for _ in range(100):
            put(tree, "Tree", home)
        real, objs.write = objs.write, None
        try:
            sent, said = model.try_to_send(f.root)
        finally:
            objs.write = real
        assert not sent and "{:,} triangles, and".format(there + 2400) in said, said
        assert "2,400 are in Tree" in said and " and its 199 copies" in said, said
    finally:
        objs.MOST = most
    assert Read(path).text.count("o Tree") == 100
    shutil.rmtree(f.dir)


def linked():
    """A plan in another .blend, linked from the one that follows Drift: it is as that one has it,
    whatever was made of the link here. (Its shapes can't be made anew here: Blender crashes.)"""
    f = Following()
    ctx = bpy.context
    house = os.path.join(f.dir, "House.blend")
    bpy.ops.wm.save_as_mainfile(filepath=house)

    def link():
        bpy.ops.wm.read_factory_settings(use_empty=True)
        with bpy.data.libraries.load(house, link=True) as (_, to):
            to.collections = ["Plan"]
        ctx.scene.collection.children.link(to.collections[0])
        ctx.scene.drift_auto_reload = True
        return to.collections[0]

    def walls():
        return [o for o in bpy.data.objects if plan.is_walls(o)]

    def height(obj):
        return max(v.co.z for v in obj.data.vertices)

    def higher(data):
        data["wall_height"] = data.get("wall_height", 2.4) + 0.5
        data["copies"][0]["at"][0] += 1.0

    link().override_hierarchy_create(ctx.scene, ctx.view_layer)
    ctx.view_layer.update()
    root = next(o for o in bpy.data.objects if o.name == "Plan" and o.override_library)
    assert any(o.override_library for o in walls())
    f.drift(higher)
    assert {round(height(o), 4) for o in walls()} == {2.4}
    root.drift_plan_settings.wall_height = 3.0
    root.drift_plan_settings.building = "House"
    assert bpy.ops.drift.reload_profiles() == {"FINISHED"}
    assert {round(height(o), 4) for o in walls()} == {2.4} and plan.roots() == []
    assert "Linked: it follows Drift in its own .blend" in panel(root)
    # Opened again, after another change.
    shot = os.path.join(f.dir, "Shot.blend")
    bpy.ops.wm.save_as_mainfile(filepath=shot)
    rewrite(f.path, higher)
    bpy.ops.wm.open_mainfile(filepath=shot)
    ui.auto_reload()
    assert {round(height(o), 4) for o in walls()} == {2.4}
    # The drawing can be imported beside it.
    assert bpy.ops.import_curve.drift_profiles(filepath=f.path) == {"FINISHED"}
    assert len(plan.roots()) == 1 and 3.4 in {round(height(o), 4) for o in walls()}

    # An object of its own with a shape that is linked: the rest goes on following.
    shutil.rmtree(f.dir)
    f = Following()
    lent = os.path.join(f.dir, "Lent.blend")
    house = f.walls("w1", "w2")
    bpy.data.libraries.write(lent, {house.data})
    with bpy.data.libraries.load(lent, link=True) as (names, to):
        to.meshes = names.meshes
    house.data = to.meshes[0]
    assert house.library is None and house.data.library is not None
    f.drift(higher)
    f.root.drift_plan_settings.wall_height = 5.0
    assert near((f.part("copy i13").location.x, height(house)), (1.2, 2.4))
    assert near((height(f.walls("w3")),), (5.0,))
    shutil.rmtree(f.dir)


def sent_on_saving():
    """With the .blend, where that is asked for; and whatever goes wrong, the .blend is saved."""
    f = Following()
    ctx, path = bpy.context, model.path_of(f.root)
    blend = os.path.join(f.dir, "Scene.blend")
    settings = f.root.drift_plan_settings
    assert not settings.send_model
    save = lambda: bpy.ops.wm.save_as_mainfile(filepath=blend)  # noqa: E731
    save()
    assert not os.path.exists(path), "not unless it is asked for"
    # Which .blend follows the drawing is said beside it, for Drift to open again; once.
    beside = os.path.join(f.dir, "Plan.drift-blend.json")
    with open(beside, encoding="utf-8") as said:
        said = json.load(said)
    assert (said["format"], said["relative"]) == ("drift-blend", "Scene.blend"), said
    assert os.path.samefile(said["blend"], blend)
    # And that this Blender has it open, in a file of its own that it makes new again as long as
    # it has: Drift starts no other Blender on the .blend meanwhile.
    marker = said["open"]
    assert marker == source.marker() and os.path.dirname(marker) != f.dir

    def word():
        with open(marker, encoding="utf-8") as text:
            return text.read()

    assert word() == said["blend"]
    os.utime(marker, ns=(0, 0))
    ui.auto_reload()
    assert os.stat(marker).st_mtime_ns == 0, "not at every look"
    source.beat(ui.local_plans, now=True)
    assert os.stat(marker).st_mtime_ns > 0 and word() == said["blend"]
    # Saved as another, it is that one; with no plan, or another .blend opened, none.
    other = os.path.join(f.dir, "Other.blend")
    bpy.ops.wm.save_as_mainfile(filepath=other)
    assert os.path.samefile(word(), other)
    bpy.ops.wm.read_homefile(use_empty=True, use_factory_startup=True)
    assert not os.path.exists(marker)
    bpy.ops.wm.open_mainfile(filepath=blend)
    assert os.path.samefile(word(), blend)
    with open(beside, encoding="utf-8") as again:
        assert os.path.samefile(json.load(again)["blend"], blend)
    f.root = plan.roots()[0]
    settings = f.root.drift_plan_settings
    stamp = os.stat(beside).st_mtime_ns
    save()
    assert os.stat(beside).st_mtime_ns == stamp
    # Where Drift draws views from a model, one goes by itself once there is a mark to draw at…
    f.root[plan.MODEL_WANTED] = True
    assert f.root[plan.MARKS] == 3 and settings.send_model
    f.drift(lambda data: data.update(marks=[]))
    assert not settings.send_model
    # …or a camera sent as a view, wherever it is in the scene. With it picked, its plan is sent.
    eye = bpy.data.objects.new("Eye", bpy.data.cameras.new("Eye"))
    ctx.scene.collection.objects.link(eye)
    eye.data.type = "ORTHO"
    assert not settings.send_model
    eye.drift_camera.view = True
    assert settings.send_model
    ui.select(ctx, [eye])
    assert ui.sent_from(ctx) == [f.root] and ui.DRIFT_PT_send.poll(ctx)
    assert not ui.DRIFT_PT_plan.poll(ctx)
    assert bpy.ops.drift.send_model() == {"FINISHED"}
    assert '"name": "Eye"' in Read(path).text
    os.remove(path)
    eye.data.type = "PERSP"
    assert not settings.send_model, "a perspective camera is no view"
    bpy.data.objects.remove(eye)
    f.back()
    assert settings.send_model
    # …until it is said here, either way.
    settings.send_model = False
    assert not settings.send_model
    save()
    assert not os.path.exists(path)
    del f.root[plan.MODEL_WANTED]
    settings.send_model = True
    save()
    first = Read(path).text
    stamp = os.stat(path).st_mtime_ns
    ctx.window_manager.drift_status = ""
    save()
    assert os.stat(path).st_mtime_ns == stamp and ctx.window_manager.drift_status == ""
    # Kept in the .blend, and written from it once it is opened again.
    bpy.ops.wm.open_mainfile(filepath=blend)
    f.root = plan.roots()[0]
    settings = f.root.drift_plan_settings
    assert settings.send_model
    os.remove(path)
    save()
    assert objs.same(Read(path).text, first)

    # Undoing across a save.
    bpy.ops.ed.undo_push(message="Start")
    house = f.walls("w1", "w2")
    house.location.x = 1.0
    bpy.ops.ed.undo_push(message="Moved")
    save()
    assert not objs.same(Read(path).text, first)
    bpy.ops.ed.undo()
    ctx.view_layer.update()
    ui.auto_reload()
    save()
    assert objs.same(Read(path).text, first)
    bpy.ops.ed.redo()
    ctx.view_layer.update()
    assert f.walls("w1", "w2").location.x == 1.0
    bpy.ops.ed.undo()

    # Saved in the middle of editing: what is saved is what goes.
    house = f.walls("w1", "w2")
    ctx.view_layer.objects.active = house
    bpy.ops.object.mode_set(mode="EDIT")
    save()
    assert objs.same(Read(path).text, first) and house.mode == "EDIT"
    bpy.ops.object.mode_set(mode="OBJECT")

    # Where it can't be written, that is said once, with nothing left behind, until it can.
    os.remove(path)
    os.mkdir(path)
    there = sorted(os.listdir(f.dir))
    save()
    assert "Plan's model wasn't sent" in ctx.window_manager.drift_status
    ctx.window_manager.drift_status = ""
    save()
    assert ctx.window_manager.drift_status == "", "said once"
    assert sorted(os.listdir(f.dir)) == there
    ui.select(ctx, [f.walls("w1", "w2")])
    try:
        bpy.ops.drift.send_model()
        raise AssertionError("sent into a folder")
    except RuntimeError as e:
        assert "wasn't sent" in str(e), e
    os.rmdir(path)
    save()
    assert "Sent Plan's model" in ctx.window_manager.drift_status and os.path.isfile(path)
    # The link stopped in Drift; and a fault of the add-on's own.
    link = f.path + ".away"
    os.rename(f.path, link)
    save()
    assert "link the drawing in Drift" in ctx.window_manager.drift_status
    os.rename(link, f.path)
    real = model.shapes
    model.shapes = lambda root: 1 / 0
    try:
        save()
    finally:
        model.shapes = real
    assert "division by zero" in ctx.window_manager.drift_status
    save()
    assert "Drift has Plan's model as it is" in ctx.window_manager.drift_status
    # Nothing to send leaves the last one alone.
    for obj in list(bpy.data.objects):
        if plan.root_of(obj) is not None and not plan.is_root(obj):
            obj.hide_render = True
    save()
    assert "nothing with faces" in ctx.window_manager.drift_status
    assert objs.same(Read(path).text, first)
    shown = panel(plan.roots()[0])
    assert {"Send Model to Drift", "With", "Send Now"} <= set(shown), shown
    shutil.rmtree(f.dir)


def scene_sent():
    """A scene with nothing of Drift's in it is sent as it stands, beside its .blend."""
    import bmesh

    bpy.ops.wm.read_factory_settings(use_empty=True)
    tmp = tempfile.mkdtemp()
    scene = bpy.context.scene

    def box(name, at, into):
        mesh = bpy.data.meshes.new(name)
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=2.0)
        bm.to_mesh(mesh)
        bm.free()
        thing = bpy.data.objects.new(name, mesh)
        thing.location = at
        into.objects.link(thing)
        return thing

    site = bpy.data.collections.new("Site")
    scene.collection.children.link(site)
    box("Box", (5.0, 0.0, 1.0), scene.collection)
    box("Ground", (0.0, 0.0, -1.0), site)

    def refused(ask):
        try:
            ask()
        except RuntimeError as e:
            return str(e)
        raise AssertionError("it was done")

    assert "save the .blend first" in refused(bpy.ops.drift.send_scene)
    blend = os.path.join(tmp, "House.blend")
    path = os.path.join(tmp, "House.drift-model.obj")
    save = lambda: bpy.ops.wm.save_as_mainfile(filepath=blend)  # noqa: E731

    def written():
        with open(path, encoding="utf-8") as f:
            return f.read()

    save()
    assert not os.path.exists(path), "not unless it is asked for"
    scene.drift_send.on = True
    save()
    text = written()
    assert text.startswith(objs.HEAD.format("House.blend")), text[:80]
    assert "o Box\n" in text and "o Ground\n" in text
    # Where it stands in the world, in meters.
    xs = sorted({line.split()[1] for line in text.split("o Ground")[0].splitlines() if line[:2] == "v "})
    assert xs == ["4", "6"], xs
    stamp = os.stat(path).st_mtime_ns
    save()
    assert os.stat(path).st_mtime_ns == stamp, "the same model leaves the file alone"
    # One collection of it alone.
    scene.drift_send.collection = site
    assert bpy.ops.drift.send_scene() == {"FINISHED"}
    text = written()
    assert "o Ground\n" in text and "o Box\n" not in text
    shown = drawn(ui.DRIFT_PT_send_scene, [])
    assert {"Send Scene to Drift", "Only", "House.drift-model.obj", "Send Now", "Open in Drift"} <= set(
        shown
    ), shown
    # A plan's own file isn't written over.
    shutil.copy(PLAN, os.path.join(tmp, "House.drift-link.json"))
    plan.import_plan(bpy.context, os.path.join(tmp, "House.drift-link.json"))
    assert "sends its model" in refused(bpy.ops.drift.send_scene)
    # Open in Drift starts the Drift that said where it is, if it is still there.
    note, kept = source.drift_note(), None
    if os.path.exists(note):
        with open(note, encoding="utf-8") as f:
            kept = f.read()
    try:
        for said, is_there in (
            ("not json", False),
            (json.dumps({"program": os.path.join(tmp, "gone", "drift")}), False),
            (json.dumps({"program": "drift"}), False),
            (json.dumps({"program": blend}), True),
        ):
            os.makedirs(os.path.dirname(note), exist_ok=True)
            with open(note, "w", encoding="utf-8") as f:
                f.write(said)
            assert (source.drift_program() is not None) == is_there, said
    finally:
        if kept is None:
            os.remove(note)
        else:
            with open(note, "w", encoding="utf-8") as f:
                f.write(kept)
    shutil.rmtree(tmp)


def cameras_sent():
    """An orthographic camera goes as a view, and limits what is sent, each by a tick of its own."""
    import math

    import bmesh

    bpy.ops.wm.read_factory_settings(use_empty=True)
    tmp = tempfile.mkdtemp()
    scene = bpy.context.scene
    scene.render.resolution_x, scene.render.resolution_y = 1920, 1080

    def box(name, at):
        mesh = bpy.data.meshes.new(name)
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=2.0)
        bm.to_mesh(mesh)
        bm.free()
        thing = bpy.data.objects.new(name, mesh)
        thing.location = at
        scene.collection.objects.link(thing)
        return thing

    def lens(name, kind):
        data = bpy.data.cameras.new(name)
        data.type, data.ortho_scale, data.clip_start, data.clip_end = kind, 10.0, 0.1, 50.0
        thing = bpy.data.objects.new(name, data)
        # South of everything, a meter and a half up, looking north.
        thing.location, thing.rotation_euler = (0.0, -9.0, 1.5), (math.pi / 2.0, 0.0, 0.0)
        scene.collection.objects.link(thing)
        return thing

    box("Near", (0.0, 0.0, 1.0))
    box("Far", (30.0, 0.0, 1.0))
    south, eye = lens("South", "ORTHO"), lens("Eye", "PERSP")
    blend = os.path.join(tmp, "House.blend")
    path = os.path.join(tmp, "House.drift-model.obj")
    bpy.ops.wm.save_as_mainfile(filepath=blend)

    def sent():
        """What is written now: the cameras' lines as they read, and the objects' names."""
        assert bpy.ops.drift.send_scene() == {"FINISHED"}
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
        assert lines[:4] == objs.HEAD.format("House.blend").split("\n")[:4], lines[:4]
        said = [json.loads(line[len(objs.CAMERA) :]) for line in lines if line.startswith(objs.CAMERA)]
        return said, [line[2:] for line in lines if line.startswith("o ")]

    # Not ticked, a camera is nothing to the file; nor is one with a lens, ticked or not.
    eye.drift_camera.view = eye.drift_camera.limit = True
    assert sent() == ([], ["Far", "Near"])
    # As a view: where it stands and looks, and its frame as the render's shape has it.
    south.drift_camera.view = True
    (said,), names = sent()
    assert names == ["Far", "Near"], "a view limits nothing"
    assert said["name"] == "South"
    for key, want in (
        ("at", (0.0, -9.0, 1.5)),
        ("right", (1.0, 0.0, 0.0)),
        ("up", (0.0, 0.0, 1.0)),
        ("toward", (0.0, -1.0, 0.0)),
    ):
        assert near(said[key], want), (key, said[key])
    assert near((said["width"], said["height"]), (10.0, 5.625)), said
    assert near((said["near"], said["far"]), (0.1, 50.0)), said
    # Shifted, its frame's middle is where it looks; bigger by its own scale; in the scene's units.
    south.data.shift_x = 0.2
    assert near(sent()[0][0]["at"], (2.0, -9.0, 1.5)), sent()[0][0]["at"]
    south.data.shift_x = 0.0
    south.scale = (2.0, 2.0, 2.0)
    (said,), _ = sent()
    assert near((said["width"], said["height"], said["far"]), (20.0, 11.25, 100.0)), said
    south.scale = (1.0, 1.0, 1.0)
    scene.unit_settings.scale_length = 0.001
    (said,), _ = sent()
    assert near((*said["at"], said["width"]), (0.0, -0.009, 0.0015, 0.01)), said
    scene.unit_settings.scale_length = 1.0
    # As a limit: only what it may see, whole. The two ticks are apart.
    south.drift_camera.limit = True
    assert [c["name"] for c in sent()[0]] == ["South"] and sent()[1] == ["Near"]
    south.drift_camera.view = False
    assert sent() == ([], ["Near"])
    south.data.clip_end = 5.0
    try:
        bpy.ops.drift.send_scene()
        raise AssertionError("sent with nothing in sight")
    except RuntimeError as e:
        assert "nothing is in sight of South" in str(e), e
    south.data.clip_end = 50.0
    # Its ticks are with the camera's own properties, and the tab says which cameras count.
    assert {"Send as a View", "Limit What Is Sent"} <= set(panel(south, "PROPERTIES"))
    assert "Drift draws orthographic views" in panel(eye, "PROPERTIES")
    south.drift_camera.view = True
    shown = drawn(ui.DRIFT_PT_send_scene, [])
    assert {"Views: South", "Only what South sees"} <= set(shown), shown
    shutil.rmtree(tmp)

    # With a plan's model it is from where the plan stands, as the model is.
    f = Following()
    scene = bpy.context.scene
    f.root.location.x = 10.0
    bpy.context.view_layer.update()
    south = lens("South", "ORTHO")
    south.drift_camera.view = True
    bpy.context.view_layer.update()
    assert model.send(f.root)
    (line,) = [x for x in Read(model.path_of(f.root)).text.split("\n") if x.startswith(objs.CAMERA)]
    assert near(json.loads(line[len(objs.CAMERA) :])["at"], (-10.0, -9.0, 1.5)), line
    shown = panel(f.root, "VIEW_3D")
    assert "Views: South" in shown, shown

    # A frame of its own starts as it is, and is then no matter of the render's.
    def told():
        """The cameras' own file, or None."""
        try:
            with open(model.moved_path(f.root), encoding="utf-8") as said:
                head, *lines = said.read().splitlines()
        except FileNotFoundError:
            return None
        assert head + "\n" == objs.MOVED_HEAD
        return [json.loads(line[len(objs.CAMERA) :]) for line in lines]

    f.root.drift_plan_settings.send_model = True
    ui.auto_reload()
    assert told() is None, "as the model has it"
    south.drift_camera.own_frame = True
    assert near((south.drift_camera.width, south.drift_camera.height), (10.0, 5.625))
    ui.auto_reload()
    assert told() is None
    south.drift_camera.height = 3.0
    scene.render.resolution_y = 1920
    ui.auto_reload()
    (said,) = told()
    assert near((said["width"], said["height"]), (10.0, 3.0)), said
    at = frames.corners(south, scene)
    assert near((*at[0], *at[2]), (-5.0, -9.0, 0.0, 5.0, -9.0, 3.0)), at
    assert {"Own Frame", "Width", "Height"} <= set(panel(south, "PROPERTIES"))
    # A side is dragged by itself, to a corner of what is modelled however far off it is; the camera
    # stays. (The dragging itself wants a window: what it comes to is what is looked at here.)
    held = frames.Held(south, scene, "LEFT")
    held.pull(Vector((-2.0, 40.0, 7.0)))
    at = frames.corners(south, scene)
    assert near((*at[0], *at[2]), (-2.0, -9.0, 0.0, 5.0, -9.0, 3.0)), at
    assert near(south.location, (0.0, -9.0, 1.5))
    frames.Held(south, scene, "TOP_RIGHT").pull(Vector((1.0, 0.0, 2.4)))
    at = frames.corners(south, scene)
    assert near((*at[0], *at[2]), (-2.0, -9.0, 0.0, 1.0, -9.0, 2.4)), at
    held.let_go()
    at = frames.corners(south, scene)
    assert near((*at[0], *at[2]), (-5.0, -9.0, 0.0, 5.0, -9.0, 3.0)), at
    assert frames.pulled(0.0, 1.0, 1, -4.0) == (0.0, frames.LEAST), "never inside out"
    dg = bpy.context.evaluated_depsgraph_get()
    points, whole = frames.scene_corners(dg)
    house = f.walls("w1", "w2")
    corner = house.matrix_world @ house.data.vertices[0].co
    there = lambda at: min((Vector(p.tolist()) - at).length for p in at_all)  # noqa: E731
    at_all = points
    assert whole and there(corner) < 1e-4
    # Lines have corners too; what isn't rendered, or shows as its box, isn't sent and has none.
    line = bpy.data.objects.new("Line", bpy.data.curves.new("Line", "CURVE"))
    line.data.dimensions = "3D"
    line.data.splines.new("POLY").points[0].co = (77.0, 0.0, 0.0, 1.0)
    cutter = bpy.data.objects.new("Cutter", bpy.data.meshes.new("Cutter"))
    cutter.data.from_pydata([(88.0, 0.0, 0.0)], [], [])
    for thing in (line, cutter):
        scene.collection.objects.link(thing)
    bpy.context.view_layer.update()
    at_all, _ = frames.scene_corners(bpy.context.evaluated_depsgraph_get())
    assert there(Vector((77.0, 0.0, 0.0))) < 1e-4 and there(Vector((88.0, 0.0, 0.0))) < 1e-4
    only, _ = frames.scene_corners(bpy.context.evaluated_depsgraph_get(), only={line})
    assert len(only) == 1
    line.hide_render, cutter.display_type = True, "BOUNDS"
    bpy.context.view_layer.update()
    at_all, _ = frames.scene_corners(bpy.context.evaluated_depsgraph_get())
    assert there(Vector((77.0, 0.0, 0.0))) > 1.0 and there(Vector((88.0, 0.0, 0.0))) > 1.0
    for thing in (line, cutter):
        bpy.data.objects.remove(thing)
    # On the screen: those in sight, the nearest to the pointer, and of two in one place the front one.
    flat = frames.on_screen(
        frames.numpy.array([(0.1, 0.2, 0.5), (0.1, 0.2, -0.5), (0.1, 0.2, -3.0)]),
        Matrix.Identity(4),
        200,
        100,
    )
    assert near(flat[0][:2], (110.0, 60.0)) and frames.numpy.isnan(flat[2]).all()
    assert frames.nearest(flat, (112.0, 60.0), 14.0) == 1
    assert frames.nearest(flat, (150.0, 60.0), 14.0) is None
    # Looked at aslant, a side stays under the pointer.
    held = frames.Held(south, scene, "TOP")
    at = held.under(Vector((0.0, -19.0, 14.0)), Vector((0.0, 1.0, -1.0)))
    assert (at - Vector((0.0, -9.0, 4.0))).length < 1e-4, at
    at = frames.Held(south, scene, "TOP_LEFT").under(Vector((1.0, -19.0, 14.0)), Vector((0.0, 1.0, -1.0)))
    assert (at - Vector((1.0, -9.0, 4.0))).length < 1e-4, at
    assert held.under(Vector((0.0, -9.0, 14.0)), Vector((0.0, 0.0, -1.0))) is None
    # Round what is selected.
    ui.select(bpy.context, [south, house])
    assert bpy.ops.drift.fit_frame() == {"FINISHED"}
    at, box = frames.corners(south, scene), [house.matrix_world @ v.co for v in house.data.vertices]
    for k in (0, 2):
        ends = min(p[k] for p in box), max(p[k] for p in box)
        assert max(abs(at[0][k] - ends[0]), abs(at[2][k] - ends[1])) < 1e-4, (at, ends)
    held.let_go()
    ui.select(bpy.context, [south])
    assert not bpy.ops.drift.fit_frame.poll()
    # Not of one scaled to nothing.
    south.scale = (0.0, 0.0, 0.0)
    bpy.context.view_layer.update()
    assert not frames.can_fit(south, scene)
    south.scale = (1.0, 1.0, 1.0)
    bpy.context.view_layer.update()
    # Moved, Drift is told, once, and the model is left alone.
    stamp = os.stat(model.path_of(f.root)).st_mtime_ns
    south.location.x = 2.0
    bpy.context.view_layer.update()
    ui.auto_reload()
    (said,) = told()
    assert near(said["at"], (-8.0, -9.0, 1.5)), said
    then = os.stat(model.moved_path(f.root)).st_mtime_ns
    ui.auto_reload()
    assert os.stat(model.moved_path(f.root)).st_mtime_ns == then
    assert os.stat(model.path_of(f.root)).st_mtime_ns == stamp
    # Sent, the model has it, and the other file goes.
    assert model.send(f.root) and told() is None
    ui.auto_reload()
    assert told() is None
    # Nor does a limiting camera hold it up, nor the others.
    south.drift_camera.limit = True
    south.location.x = 3.0
    bpy.context.view_layer.update()
    ui.auto_reload()
    assert near(told()[0]["at"], (-7.0, -9.0, 1.5))
    south.drift_camera.limit = False
    # Closed without saving, the cameras are where they were: Drift had them where they were moved to.
    model.forget()
    south.location.x = 2.0
    bpy.context.view_layer.update()
    ui.auto_reload()
    assert near(told()[0]["at"], (-8.0, -9.0, 1.5))
    # Not sent any more, nothing is left that says otherwise than the model.
    f.root.drift_plan_settings.send_model = False
    ui.auto_reload()
    assert told() is None and not model.is_told(f.root)
    f.root.drift_plan_settings.send_model = True
    south.location.x = 3.0
    bpy.context.view_layer.update()
    ui.auto_reload()
    assert near(told()[0]["at"], (-7.0, -9.0, 1.5))
    said = panel(south, "PROPERTIES")
    assert "Its view follows it, where Drift" in said, said
    # No view any more: Drift has none to follow.
    south.drift_camera.view = False
    ui.auto_reload()
    assert told() == []
    shutil.rmtree(f.dir)


def by_its_drawing():
    """A drawing stands for the files Drift keeps beside it: picked, dropped, or relinked to."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    tmp = tempfile.mkdtemp()
    drawing = os.path.join(tmp, "Plan.drift")
    with open(drawing, "w", encoding="utf-8"):
        pass
    assert convert.is_drawing(drawing) and convert.beside(drawing) == (None, None)
    try:
        bpy.ops.import_curve.drift_profiles(filepath=drawing)
        raise AssertionError("imported a drawing that isn't linked")
    except RuntimeError as e:
        assert "isn't linked to Blender yet" in str(e), e
    link = drawing + "-link.json"
    shutil.copy(PLAN, link)
    assert convert.beside(drawing) == (link, None)
    assert bpy.ops.import_curve.drift_profiles(filepath=drawing) == {"FINISHED"}
    (root,) = plan.roots()
    assert root.name == "Plan" and source.path_of(root) == os.path.normpath(link)
    assert bpy.context.scene.drift_auto_reload
    # Its profiles come with it, where it has any: asked about once.
    shutil.copy(FIXTURE, drawing + "-profiles.json")
    assert convert.beside(drawing) == (link, drawing + "-profiles.json")
    assert not source.profiles_from(drawing + "-profiles.json")
    ui.import_profiles(bpy.context, drawing + "-profiles.json", {"b2": "XY"})
    assert source.profiles_from(drawing + "-profiles.json")
    assert bpy.ops.import_curve.drift_profiles(filepath=drawing) == {"FINISHED"}
    assert len(plan.roots()) == 1
    # Dropped on the 3D view, a drawing is imported; the file browser shows drawings.
    handler = ui.DRIFT_FH_drawing
    assert handler.bl_file_extensions == ".drift"
    assert handler.bl_import_operator == ui.DRIFT_OT_import_profiles.bl_idname
    assert "*.drift" in ui.FILTER.split(";") and all(len(g) <= 15 for g in ui.FILTER.split(";"))
    # Relinked by the drawing too: to the same kind of file beside it.
    moved = os.path.join(tmp, "Moved.drift")
    shutil.copy(link, moved + "-link.json")
    ui.select(bpy.context, [root])
    assert bpy.ops.drift.relink(filepath=moved) == {"FINISHED"}
    assert source.path_of(root) == os.path.normpath(moved + "-link.json")
    shutil.rmtree(tmp)


def addon_zip(folder, version=None):
    """The add-on as Drift has it to install: a .zip of its files, saying ``version`` if given."""
    import re
    import zipfile

    source_dir = os.path.dirname(drift_profiles.__file__)
    out = os.path.join(folder, "drift_profiles-{}.zip".format(version or "ours"))
    with zipfile.ZipFile(out, "w") as z:
        for name in sorted(os.listdir(source_dir)):
            if not (name.endswith(".py") or name in ("blender_manifest.toml", "LICENSE")):
                continue
            with open(os.path.join(source_dir, name), encoding="utf-8") as f:
                text = f.read()
            if version and name == "blender_manifest.toml":
                text = re.sub(r'(?m)^version = "[^"]*"$', 'version = "{}"'.format(version), text)
            z.writestr(name, text)
    return out


def opened_from_drift():
    """File → Export → Open in Blender: what Drift has Blender run, with the add-on installed as
    the extension it is, too old, and not at all."""
    import addon_utils

    with open(OPEN_IN_BLENDER, encoding="utf-8") as f:
        script = compile(f.read(), "<--python-expr>", "exec")
    tmp = tempfile.mkdtemp()
    name = "-it's a \"plan\", Büro 図.drift-link.json"
    path = os.path.join(tmp, name.replace('"', "") if os.name == "nt" else name)
    shutil.copy(PLAN, path)
    repos = bpy.context.preferences.extensions.repos

    def installed(repo, change=None):
        """The add-on in a repository of its own: its module's name."""
        folder = os.path.join(tmp, repo)
        addon = os.path.join(folder, "drift_profiles")
        shutil.copytree(os.path.dirname(drift_profiles.__file__), addon)
        if change:
            with open(os.path.join(addon, "ui.py"), "r+", encoding="utf-8") as f:
                text = f.read()
                f.seek(0)
                f.truncate()
                f.write(change(text))
        repos.new(name=repo, module=repo, custom_directory=folder)
        return "bl_ext.{}.drift_profiles".format(repo)

    def run_script(*more):
        """Run it as Blender does: what it says is wrong."""
        argv, sys.argv = sys.argv, ["blender", "--python-expr", "…", "--", path, *more]
        said = io.StringIO()
        try:
            with contextlib.redirect_stderr(said):
                exec(script, {"__name__": "__main__"})
        finally:
            sys.argv = argv
        return said.getvalue()

    bpy.ops.wm.read_factory_settings(use_empty=True)
    assert "isn't installed" in run_script()

    # From before link files.
    old = installed("drift_old", lambda text: text.replace("convert.LINK_FILTER_GLOB", '""'))
    assert "too old" in run_script()
    assert plan.roots() == []
    addon_utils.disable(old)
    repos.remove(repos["drift_old"])

    name = installed("drift_new")
    assert run_script() == ""
    (root,) = plan.roots()
    assert root.name == os.path.basename(path)[: -len(".drift-link.json")], root.name
    assert root.drift_plan_settings.wall_height > 0.0
    assert bpy.context.scene.drift_auto_reload
    assert volume(next(o for o in bpy.data.objects if plan.is_walls(o))) > 1.0
    # It is on for this session, whatever is opened: the preferences stay as they were.
    assert name not in bpy.context.preferences.addons
    blend = os.path.join(tmp, "Scene.blend")
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    bpy.ops.wm.open_mainfile(filepath=blend)
    assert addon_utils.check(name)[1]
    assert bpy.context.scene.drift_auto_reload

    def fresh():
        """An empty .blend, with the preferences as they are."""
        bpy.ops.wm.read_homefile(use_empty=True, use_factory_startup=True)

    fresh()
    rewrite(path, lambda data: data.update(version=99))
    assert "update the Drift add-on" in run_script()
    os.remove(path)
    assert "No such file" in run_script()
    shutil.copy(PLAN, path)

    # Opened again, Drift opens the .blend that follows the drawing: its plan is gone on with as
    # it was left, not imported again (which would bring back what was deleted here).
    fresh()
    assert run_script() == ""
    (root,) = plan.roots()
    lines = next(o for o in bpy.data.objects if o.get(plan.PART, "").startswith("lines "))
    bpy.data.objects.remove(lines)
    count = len(bpy.data.objects)
    bpy.context.scene.drift_auto_reload = False
    assert plan.MODEL_WANTED not in root
    note, kept = source.drift_note(), None
    if os.path.exists(note):
        with open(note, encoding="utf-8") as f:
            kept = f.read()
    assert run_script("wants-model", "drift=" + path) == ""
    assert source.drift_program() == path, "the Drift that asked is the one to open"
    if kept is None:
        os.remove(note)
    else:
        with open(note, "w", encoding="utf-8") as f:
            f.write(kept)
    assert len(plan.roots()) == 1 and len(bpy.data.objects) == count
    assert bpy.context.scene.drift_auto_reload, "it follows Drift again"
    # Drift draws views from the model: one is sent by itself, until Drift says otherwise.
    assert root[plan.MODEL_WANTED] and root.drift_plan_settings.send_model
    assert run_script() == ""
    assert plan.MODEL_WANTED not in root and not root.drift_plan_settings.send_model
    addon_utils.disable(name)
    repos.remove(repos["drift_new"])

    # Drift brings its own add-on: installed where there is none, and put in place of an older
    # one. (Where Blender keeps what is installed from a file: here, a folder of the test's.)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    repos = bpy.context.preferences.extensions.repos
    user = next(r for r in repos if r.module == "user_default")
    user.use_custom_directory, user.custom_directory = True, os.path.join(tmp, "user")
    os.makedirs(user.custom_directory)
    mine = "bl_ext.user_default.drift_profiles"
    manifest = os.path.join(user.custom_directory, "drift_profiles", "blender_manifest.toml")

    def version():
        with open(manifest, encoding="utf-8") as f:
            return next(line for line in f if line.startswith("version = ")).strip()

    older, ours = addon_zip(tmp, "0.0.9"), addon_zip(tmp)
    assert "isn't installed" in run_script("addon=" + os.path.join(tmp, "none.zip"))
    assert run_script("addon=" + older) == ""
    assert addon_utils.check(mine)[1] and version() == 'version = "0.0.9"'
    assert len([o for o in bpy.data.objects if o.get("drift_part") == "root"]) == 1
    assert run_script("addon=" + ours) == ""
    assert addon_utils.check(mine)[1] and version() != 'version = "0.0.9"'
    newest = version()
    # A newer one here is left alone.
    assert run_script("addon=" + older) == "" and version() == newest
    addon_utils.disable(mine)
    shutil.rmtree(tmp, ignore_errors=True)


def everything():
    run()
    drift_profiles.register()
    try:
        profiles()
        drawing()
        undo()
        undone_references()
        grows()
        owned()
        kept()
        heights()
        heights_from_before()
        linked()
        stacked()
        floors()
        doors()
        surfaces()
        faults()
        sent()
        sent_as_shown()
        sent_as_rendered()
        sent_on_saving()
        by_its_drawing()
        scene_sent()
        cameras_sent()
    finally:
        drift_profiles.unregister()
    opened_from_drift()


try:
    everything()
except Exception:
    traceback.print_exc()
    sys.exit(1)
print("Drift profiles: headless test passed")
