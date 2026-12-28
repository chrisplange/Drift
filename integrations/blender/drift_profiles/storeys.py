# SPDX-License-Identifier: GPL-3.0-or-later
"""Plans stacked as the storeys of a building.

Plans of one scene with the same building's name are its storeys, in an order of their own (a number
on each, so nothing can stand on itself). The lowest is at 0, and each of the others at the level below's
top, its level and its wall height, unless it was given a level here (``own_level``).

A plan's level is how high its root is: the rest of the plan moves with that. The root goes up and down
as its level changes, so where it was moved to sideways stays, and one raised or lowered by hand
stays that far off its level until it is given one. Nothing says when a plan is deleted, or its
heights change in a way that isn't told here, so the timer looks too (:func:`stack` changes only what
isn't where it should be, and makes nothing: see ``plan`` on Blender's undo).
"""

import bpy

from . import plan, source


def building_of(root):
    """The name of the building a plan is in, or an empty text."""
    return root.drift_plan_settings.building.strip()


def buildings():
    """The storeys of every building, lowest first: ``{(scene, name): [root, …]}``."""
    first = {}
    # (A plan duplicated here is still both, until it is looked over: only the first is one.)
    for root in sorted(plan.roots(), key=lambda r: r.session_uid):
        first.setdefault(root[plan.PLAN], root)
    out = {}
    for root in first.values():
        name = building_of(root)
        if name:
            scene = source.scene_of(root, bpy.context.scene)
            out.setdefault((scene.name if scene else "", name), []).append(root)
    for storeys in out.values():
        storeys.sort(key=lambda r: (r.drift_plan_settings.storey, r[plan.PLAN]))
    return out


def storeys_of(root):
    """The storeys of the building a plan is in, lowest first (none, if it is in none)."""
    return next((s for s in buildings().values() if root in s), [])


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
    for storeys in buildings().values():
        for root, level in levels(storeys):
            raise_to(root, level / scale_of(root))


def after_undo():
    """Blender undid or redid something. It puts back where a storey was, but one the timer had moved
    since goes on being drawn there, with all that hangs on it, until it is told of."""
    for storeys in buildings().values():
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
    """A plan was put in another building, on top of what is there, or in none, to stay where it is."""
    others = [r for r in storeys_of(root) if r != root]
    if others:
        with plan.quietly():
            root.drift_plan_settings.storey = others[-1].drift_plan_settings.storey + 1
    settle(root)


def move(root, by):
    """Move a storey up or down past the next one. Returns whether there was one."""
    storeys = storeys_of(root)
    i = storeys.index(root) if root in storeys else -1
    if i < 0 or not 0 <= i + by < len(storeys):
        return False
    storeys[i], storeys[i + by] = storeys[i + by], storeys[i]
    for n, storey in enumerate(storeys):
        storey.drift_plan_settings.storey = n
    stack()
    return True
