"""The add-on in a real Blender, without a window:

    blender --background --factory-startup --python-exit-code 1 --python integrations/blender/tests/blender_headless.py

Any Python with the ``bpy`` module (``pip install bpy``) runs it too. Imports the profiles
fixture, sweeps a rail with one profile and lathes the other, rewrites the file as
Drift would on saving, and checks that Auto-reload changes the curves in place: the sweep's
bevel object, the Screw modifier and the transforms survive, and the swept shape follows. Then
the same for a whole plan: its walls, block copies and curves.
"""

import json
import os
import shutil
import sys
import tempfile
import traceback

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))

import drift_profiles  # noqa: E402
from drift_profiles import convert, curves, plan, source, ui  # noqa: E402

FIXTURE = os.path.join(HERE, "fixtures", "Trim.drift-profiles.json")
PLAN = os.path.join(HERE, "fixtures", "Plan.drift-link.json")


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

    def box(self):
        return Layout(self.shown)

    def row(self, align=False):
        return Layout(self.shown)

    def label(self, text="", icon="NONE"):
        self.shown.append(text)

    def prop(self, data, name, text=""):
        assert name in data.bl_rna.properties, name
        self.shown.append(text or data.bl_rna.properties[name].name)

    def operator(self, idname, text="", icon="NONE", translate=True):
        module, name = idname.split(".")
        assert name in dir(getattr(bpy.ops, module)), idname
        self.shown.append(text)
        return Layout(self.shown)

    def menu(self, idname, text="", translate=True):
        assert hasattr(bpy.types, idname), idname
        self.shown.append(text)


def panel(obj):
    """What the Drift tab says with ``obj`` active."""
    ui.select(bpy.context, [obj])
    cls = ui.DRIFT_PT_profiles

    class Panel:
        layout = Layout([])

    for name in ("draw", "draw_file", "draw_profile", "draw_plan", "draw_walls", "draw_own", "draw_copy"):
        setattr(Panel, name, getattr(cls, name))
    Panel().draw(bpy.context)
    return Panel.layout.shown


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
        assert plan.changed() == [root]
        ui.auto_reload()
        assert plan.changed() == []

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
    ]
    assert "Bed symbol" in bpy.data.objects and "Bed symbol" not in scene_objects()
    bed = part("copy i13")
    assert bed.instance_collection.name == "Bed · Queen", bed.instance_collection
    ctx.view_layer.update()
    dg = ctx.evaluated_depsgraph_get()
    shown = [
        (i.parent.original.name, i.object.original.name, i.matrix_world.copy())
        for i in dg.object_instances
        if i.is_instance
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
    house.data.materials.append(paint)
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
    assert {"Walls", "Height", "W01 Sill", "Delete 1 Gone from Drift"} <= set(panel(house))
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
        a, b = data["walls"]
        a["walls"] += b["walls"]
        a["regions"] += b["regions"]
        a["openings"] += b["openings"]
        data["walls"] = [a]

    follow(join)
    assert plan.own_walls(house) == ["w1", "w2", "w3"] and bow.hide_viewport
    assert len(house.drift_walls_settings.windows) == 2
    follow(lambda data: data.update(walls=first["walls"]))
    assert plan.own_walls(house) == ["w1", "w2"] and not bow.hide_viewport
    assert walls("w3") == bow and len(parts("walls")) == 2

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
    assert plan.changed() == []
    bpy.ops.object.mode_set(mode="OBJECT")
    assert plan.changed() == [root]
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


def everything():
    run()
    drift_profiles.register()
    try:
        profiles()
        drawing()
    finally:
        drift_profiles.unregister()


try:
    everything()
except Exception:
    traceback.print_exc()
    sys.exit(1)
print("Drift profiles: headless test passed")
