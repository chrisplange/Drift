# SPDX-License-Identifier: GPL-3.0-or-later
"""Plans stacked as the storeys of a building.

Plans with the same building's name are its storeys, if they share a scene (whichever is showing: a
plan can be in several, at one height), in an order of their own (a number on each, so nothing can
stand on itself). The lowest is at 0, and each of the others at the level below's
top, its level and its wall height, unless it was given a level here (``own_level``).

A plan's level is how high its root is: the rest of the plan moves with that. The root goes up and down
as its level changes, so where it was moved to sideways stays, and one raised or lowered by hand
stays that far off its level until it is given one. Nothing says when a plan is deleted, or its
heights change in a way that isn't told here, so the timer looks too (:func:`stack` changes only what
isn't where it should be, and makes nothing: see ``plan`` on Blender's undo).
"""

import json

import bpy

from . import plan


def building_of(root):
    """The name of the building a plan is in, or an empty text."""
    return root.drift_plan_settings.building.strip()


def buildings():
    """The storeys of every building, lowest first: ``[(name, [root, …])]``."""
    first = {}
    # (A plan duplicated here is still both, until it is looked over: only the first is one.)
    for root in sorted(plan.roots(), key=lambda r: r.session_uid):
        first.setdefault(root[plan.PLAN], root)
    found = []
    for root in first.values():
        name = building_of(root)
        if not name:
            continue
        one = (name, set(root.users_scene) or {bpy.context.scene}, [root])
        # (It can be in the scenes of two that had none in common so far.)
        for other in [b for b in found if b[0] == name and b[1] & one[1]]:
            found.remove(other)
            one[1].update(other[1])
            one[2].extend(other[2])
        found.append(one)
    for _, _, storeys in found:
        storeys.sort(key=lambda r: (r.drift_plan_settings.storey, r[plan.PLAN]))
    return [(name, storeys) for name, _, storeys in found]


def storeys_of(root):
    """The storeys of the building a plan is in, lowest first (none, if it is in none)."""
    return next((s for _, s in buildings() if root in s), [])


def levels(storeys):
    """Each storey with its level, in metres."""
    out, top = [], 0.0
    for root in storeys:
        settings = root.drift_plan_settings
        level = settings.level * scale_of(root) if settings.own_level else top
        out.append((root, level))
        top = level + plan.height_of(root)
    return out


def scale_of(root):
    return root.get(plan.SCALE) or 1.0


def stack():
    """See that every storey is at its level."""
    for name, storeys in buildings():
        for root, level in levels(storeys):
            raise_to(root, level / scale_of(root))
            if root.get(plan.BUILDING) != name:
                root[plan.BUILDING] = name


def after_undo():
    """Blender undid or redid something. It puts back where a storey was, but one the timer had moved
    since goes on being drawn there, with all that hangs on it, until it is told of."""
    for _, storeys in buildings():
        for root in storeys:
            root.update_tag(refresh={"OBJECT"})


def raise_to(root, level):
    settings, old = root.drift_plan_settings, root.get(plan.LEVEL)
    if not settings.own_level:
        plan.show(settings, "level", level)
    if old == level:
        return
    if old is None or abs(off_level(root)) < 1e-5 * max(1.0, abs(old)):
        root.location.z = level
    else:
        root.location.z += level - old
    root[plan.LEVEL] = level


def off_level(root):
    """How far from its level a storey was moved by hand."""
    return root.location.z - root.get(plan.LEVEL, root.location.z)


def settle(root):
    """Put a plan at its level, wherever it was moved to, and the others with it."""
    if plan.LEVEL in root:
        del root[plan.LEVEL]
    stack()


def join(root):
    """A plan was put in another building, on top of what is there, or in none, to stay where it is.

    A building is renamed by renaming it on each of its storeys, in any order: one that comes after
    others from the same building goes among them as it was there."""
    settings, name = root.drift_plan_settings, building_of(root)
    old, was = root.get(plan.BUILDING), settings.storey
    # (Its name was only typed again, with a space more.)
    if name == old:
        return stack()
    root[plan.BUILDING] = name
    root[plan.CAME_FROM] = json.dumps([old, was]) if old and name else ""
    others = [r for r in storeys_of(root) if r != root]
    place = len(others)
    if old:
        there = [(i, n) for i, (b, n) in enumerate(map(came_from, others)) if b == old]
        below = [i for i, n in there if n <= was]
        if there:
            place = below[-1] + 1 if below else there[0][0]
    put_in_order(others[:place] + [root] + others[place:])
    if all(b != old for b, _ in buildings()):
        # All of it is renamed. Another of that name has nothing to do with it.
        for r in [root] + others:
            if came_from(r)[0] == old:
                r[plan.CAME_FROM] = ""
    settle(root)


def came_from(root):
    """The building a storey was in before this one, and its number there."""
    try:
        name, storey = json.loads(root.get(plan.CAME_FROM, ""))
        return str(name), int(storey)
    except (TypeError, ValueError):
        return "", 0


def put_in_order(storeys):
    for n, storey in enumerate(storeys):
        storey.drift_plan_settings.storey = n


def move(root, by):
    """Move a storey up or down past the next one. Returns whether there was one."""
    storeys = storeys_of(root)
    i = storeys.index(root) if root in storeys else -1
    if i < 0 or not 0 <= i + by < len(storeys):
        return False
    storeys[i], storeys[i + by] = storeys[i + by], storeys[i]
    put_in_order(storeys)
    stack()
    return True
