# SPDX-License-Identifier: GPL-3.0-or-later
"""A plan's floors and ceilings, from the rooms in its link file.

A room's outline stops at the wall faces, so the floor under each doorway is a piece of its own:
not part of either room's (whose floor is the size Drift says the room is, and which may be
of another material), nor one for the whole plan (which could have one material only). It goes by the
opening's id, so what is done to it here lasts as long as the door does.

Floors lie at the plan's zero and ceilings at its wall height (a run of walls with a height of its
own doesn't change them: a room can have walls of several runs). Both are in the mesh, not in where the
object is, so one moved up or down here stays moved.
"""

import json

import bpy

from . import materials, plan, solids, source


def update(u):
    """Bring a plan's floors, and its ceilings if it has them, up to date."""
    rooms = u.data.get("rooms", [])
    doorways = [
        (group, o) for group in u.data["walls"] for o in group["openings"]
        # (Under one that Drift has a sill for, or a window, the wall goes on.)
        if o.get("sill", 0.0 if o["kind"] != "window" else None) == 0.0 and o.get("rooms")
    ]
    if rooms:
        u.group("floors", "{} floors")
    for room in rooms:
        floor(u, room)
    for group, opening in doorways:
        doorway(u, group, opening)
    held = set(u.data.get("held", []))
    for room in held:
        u.stay("floor {}".format(room))
    u.stay_with(held, "doorway ")
    if u.root.drift_plan_settings.ceilings:
        ceilings(u, rooms)
        for room in held:
            u.stay("ceiling {}".format(room))


def title(room):
    """As Drift names it: ``101 Kitchen``, or whichever of the two it has."""
    return "{} {}".format(room["number"], room["name"]).strip() or "Room"


def mesh_of(u, part, name, where):
    """The object of a floor or a ceiling, made if there is none, or None."""
    obj = u.found(part, mesh=True)
    if obj is None:
        if not u.may_make(part):
            return None
        obj = u.add(part, name, bpy.data.meshes.new(name))
    plan.rename(obj, name)
    u.place(obj, where)
    return obj


def points_of(outline):
    return [solids.flatten(loop) for loop in [outline["outer"]] + outline["holes"]]


def floor(u, room):
    obj = mesh_of(u, "floor {}".format(room["id"]), title(room), "floors")
    if obj is None:
        return
    # (What its ceiling is made from, should that be wanted.)
    obj[plan.RECORD] = json.dumps(room)
    lay(obj, points_of(room["outline"]), 0.0, True, u.scale, u.always)


def doorway(u, group, opening):
    part = "doorway {}".format(opening["id"])
    obj = mesh_of(u, part, "{} floor".format(opening.get("mark") or opening["id"]), "floors")
    if obj is None:
        return
    # What it stays for, while that can't be made: see ``Update.stay_with``.
    obj[plan.OF] = json.dumps(opening["rooms"] + [opening.get("wall", "")])
    there, back = (solids.flatten(side) for side in opening["sides"])
    lay(obj, [there + back], 0.0, True, u.scale, u.always)


def ceilings(u, rooms):
    if rooms:
        u.group("ceilings", "{} ceilings")
    for room in rooms:
        name = "{} ceiling".format(title(room))
        obj = mesh_of(u, "ceiling {}".format(room["id"]), name, "ceilings")
        if obj is not None:
            obj[plan.RECORD] = json.dumps(room)
            obj[plan.SCALE] = u.scale
            raise_ceiling(obj, u.root, u.always)


def raise_ceiling(obj, root, always=False):
    """Put a ceiling at the plan's wall height, if it isn't there."""
    try:
        room = json.loads(obj.get(plan.RECORD, ""))
    except (TypeError, ValueError):
        return
    scale = obj.get(plan.SCALE, 1.0) or 1.0
    lay(obj, points_of(room["outline"]), plan.height_of(root), False, scale, always)


def is_ceiling(part):
    return part.startswith("ceiling ")


def ceilings_changed(root, make):
    """Ceilings were asked for, or not wanted any more (then they are hidden, to be the same ones
    if they are wanted again). They are made from the floors here: the file may be gone. Without
    ``make``, those there aren't yet are left to the next update."""
    there = plan.of_plan(bpy.data.objects, root[plan.PLAN])
    if not root.drift_plan_settings.ceilings:
        for part, objects in there.items():
            for obj in objects if is_ceiling(part) else ():
                plan.hide(obj)
        return
    if not make:
        plan.ask_again(root)
        return
    records = []
    for part, objects in there.items():
        if part.startswith("floor ") and not objects[0].get(plan.MISSING):
            records.append(json.loads(objects[0].get(plan.RECORD, "null")))
    u = plan.Update(root, {}, bpy.context.scene, False, True)
    u.home = u.home_collection()
    ceilings(u, [r for r in records if r])
    plan.remember(root, u.known | u.parts)


def lay(obj, loops, z, up, scale, always=False):
    """Give a mesh this outline (metres) filled in, flat at ``z``, if it doesn't have it. Its
    materials stay."""
    shape = source.digest(loops, z, up, scale)
    mesh = obj.data
    if mesh.get(source.SHAPE) == shape and not always:
        return
    vertices, faces = solids.sheet(loops, z, up, plan.tessellate)
    uvs = solids.flat_uvs(vertices, faces)
    materials.give(mesh, [tuple(v / scale for v in p) for p in vertices], faces, uvs)
    mesh[source.SHAPE] = shape
