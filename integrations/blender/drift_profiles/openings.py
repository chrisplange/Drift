# SPDX-License-Identifier: GPL-3.0-or-later
"""What stands in a plan's doors and windows.

Each is an instance, as a block copy is: of a collection of its own with a simple door or window in
it (see ``fittings``), sized from the file and from the sill and head it is given here, or of a model
the user gave to its type or its family. Those are given to collections too, one for a family and
one for each of its types that the plan has, the opening's own going by its type and the type by its
family (``plan.BASE``). So one rule finds the model for blocks and for these.

They stand where a copy would, but on their sill. A plain or a cased opening has nothing in it.
"""

import functools
import json

import bpy

from . import fittings, materials, plan, solids, source


def update(u):
    """Bring what is in a plan's openings up to date, its walls being so already."""
    held = set(u.data.get("held", []))
    levels = levels_by_wall(u.seen, u.root)
    for group in u.data["walls"]:
        for o in group["openings"]:
            if o["kind"] != "opening" and "symbol" in o:
                opening(u, o, levels(o.get("wall")))
    u.stay_with(held, "opening ")
    # (Those that stay go on being shown what they are.)
    for part in [p for p in u.parts if p.startswith("opening ")]:
        key = part.split(" ", 1)[1]
        while key:
            found = u.collections.get("symbol {}".format(key))
            u.parts.add("symbol {}".format(key))
            key = found[0].get(plan.BASE) if found else None


def by_wall(objects):
    """The walls objects among ``objects``, by each wall in them."""
    return {w: o for o in objects if plan.is_walls(o) for w in plan.own_walls(o)}


def levels_by_wall(objects, root):
    """A function that gives what ``plan.levels_of`` does for the walls object, of those among
    ``objects``, that a wall is in. (Once for each: a run can have a building's openings in it.)"""
    walls = by_wall(objects)
    levels = functools.lru_cache(maxsize=None)(lambda obj: plan.levels_of(obj, root))
    return lambda wall: levels(walls.get(wall))


def opening(u, record, levels):
    part = "opening {}".format(record["id"])
    if part not in u.objects and part in u.known and not u.always:
        # Deleted here.
        u.parts.add(part)
        return
    symbol = record["symbol"]
    base = kind(u, symbol)
    mark = record.get("mark") or record["id"]
    # (Its shape is made below, where it is known how tall it is.)
    own = u.symbol(record["id"], mark, base, "openings", draw=lambda _: None)
    obj = u.instance(part, mark)
    if obj is None:
        return
    u.stand(obj, dict(symbol, scale=1.0))
    obj[plan.OF] = json.dumps([record.get("wall", "")])
    obj[plan.RECORD] = json.dumps(record)
    obj[plan.SYMBOL] = record["id"]
    if own is not None:
        for drawn in drawings(own, record["id"]):
            u.dress(drawn, [u.layer_material(symbol["layer"])] * 2)
        size(obj, own, levels, u.scale, u.always)
        if obj.type == "EMPTY":
            plan.show_model(obj, own, u.collections, u.may_refer)
    u.place(obj, symbol["layer"])


def kind(u, symbol):
    """The collections a model for its family, and for its type, is given to. Returns which it goes
    by first."""
    family = symbol["family"]
    u.symbol(family, symbol["name"], "", "openings")
    if not symbol.get("type"):
        return family
    key = "{}/{}".format(family, symbol["type"])
    u.symbol(key, "{} · {}".format(symbol["name"], symbol["type"]), family, "openings")
    return key


def drawings(own, opening):
    """The meshes in an opening's own collection that are its simple door or window."""
    part = "drawn {}".format(opening)
    return [o for o in source.local(own.objects) if o.get(plan.PART) == part and o.type == "MESH"]


def size(obj, own, levels, scale, always=False):
    """Set an opening's object on its sill, and make its simple door or window as tall as it is to
    be. ``levels`` are what ``plan.levels_of`` gives."""
    record = json.loads(obj[plan.RECORD])
    low, high = levels(record)
    # Raised or lowered here, it stays that far off its sill.
    lift = low / scale
    if obj.get(plan.LIFT) != lift:
        obj.location.z += lift - obj.get(plan.LIFT, 0.0)
        obj[plan.LIFT] = lift
    boxes = fittings.fitting(record, high - low) if high - low >= solids.SAME else []
    shape = source.digest(boxes, scale)
    for drawn in drawings(own, record["id"]):
        mesh = drawn.data
        if mesh.get(source.SHAPE) == shape and not always:
            continue
        vertices, faces, parts = fittings.surface(boxes)
        uvs = solids.flat_uvs(vertices, faces)
        vertices = [tuple(v / scale for v in p) for p in vertices]
        materials.ready(drawn, 2)
        materials.give(mesh, vertices, faces, uvs, [materials.FITTING_SLOTS[p] for p in parts])
        mesh[source.SHAPE] = shape


def resize(root, objects, scale):
    """The plan's doors and windows again, after a change to its heights. ``objects`` are the
    plan's, by part."""
    levels = levels_by_wall(objects.get("walls", []), root)
    collections = plan.of_plan(bpy.data.collections, root[plan.PLAN])
    for part, objs in objects.items():
        if not part.startswith("opening "):
            continue
        own = collections.get("symbol {}".format(objs[0].get(plan.SYMBOL)))
        if own:
            wall = json.loads(objs[0].get(plan.OF, "[null]"))[0]
            size(objs[0], own[0], levels(wall), scale)


def is_opening(obj):
    return obj is not None and str(obj.get(plan.PART, "")).startswith("opening ")


def models_for(obj):
    """What a model for an opening can be given to: its family, then its type if it has one."""
    collections = plan.of_plan(bpy.data.collections, obj.get(plan.PLAN))
    out = []
    symbol = plan.symbol_of(obj)
    while symbol is not None and symbol.get(plan.BASE):
        symbol = next(iter(collections.get("symbol {}".format(symbol[plan.BASE]), [])), None)
        if symbol is not None:
            out.insert(0, symbol)
    return out
