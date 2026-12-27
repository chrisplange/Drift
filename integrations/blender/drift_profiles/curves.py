# SPDX-License-Identifier: GPL-3.0-or-later
"""Profile curves in the scene: making them, reloading them in place from Drift's file, and
sweeping and lathing with them."""

import json
import os

import bpy

from . import convert, source
from .source import GONE, MISSING, MTIME, SHAPE, SOURCE, mtime, path_of, unit_scale  # noqa: F401

# Custom properties on each profile object, besides those that say which file it follows.
PROFILE_ID = "drift_profile_id"
ORIENTATION = "drift_orientation"
NAME = "drift_profile_name"
# The type of the block it shows ("" for the block as drawn), and the types there are, as a
# JSON list of [id, name].
TYPE = "drift_type"
TYPES = "drift_types"

SCREW = "Lathe"
#: Steps round a turned shape.
STEPS = 64


def is_profile(obj):
    return obj is not None and obj.type == "CURVE" and SOURCE in obj and PROFILE_ID in obj


def profile_objects(objects=None):
    """The profile curves among ``objects`` (all of the file's, by default)."""
    if objects is None:
        objects = bpy.data.objects
    return [o for o in source.local(objects) if is_profile(o)]


def fill(curve, splines):
    """Replace the curve's splines, leaving the curve and everything else about it as is."""
    curve.splines.clear()
    for s in splines:
        spline = curve.splines.new("BEZIER")
        points = s["points"]
        spline.bezier_points.add(len(points) - 1)
        # (Blender works the whole curve out again each time one of these is set.)
        for bp in spline.bezier_points:
            if bp.handle_left_type != "FREE":
                bp.handle_left_type = "FREE"
            if bp.handle_right_type != "FREE":
                bp.handle_right_type = "FREE"
        for key, attribute in (("co", "co"), ("left", "handle_left"), ("right", "handle_right")):
            spline.bezier_points.foreach_set(attribute, [v for p in points for v in p[key]])
        if s["cyclic"]:
            spline.use_cyclic_u = True
    curve.update_tag()


def lay(curve, orientation):
    if orientation == "XY":
        # Filled, so holes show and the profile reads as a section.
        curve.dimensions = "2D"
        curve.fill_mode = "BOTH"
    else:
        curve.dimensions = "3D"


def orientation_of(obj):
    orientation = obj.get(ORIENTATION, "XY")
    return orientation if orientation in convert.ORIENTATIONS else "XY"


def types_of(obj):
    """The types an object's profile has, as ``[(id, name)]``."""
    try:
        return [(str(i), str(n)) for i, n in json.loads(obj.get(TYPES, "[]"))]
    except (TypeError, ValueError):
        return []


def type_name(obj):
    """What the object shows, for a menu: a type's name, or the block as drawn."""
    shown = obj.get(TYPE, "")
    return next((name for i, name in types_of(obj) if i == shown), "As drawn")


def show(obj, profile, scale, always=False):
    """Give the object its profile's curves as they are in Drift now, if they aren't what it
    has (or ``always``). Returns whether they are still there."""
    obj[TYPES] = json.dumps([[t["id"], t["name"]] for t in profile.get("types", [])])
    loops = convert.type_loops(profile, obj.get(TYPE, ""))
    if loops is None:
        return False
    orientation = orientation_of(obj)
    shape = source.digest(loops, orientation, scale)
    if always or obj.data.get(SHAPE) != shape:
        lay(obj.data, orientation)
        fill(obj.data, convert.loop_splines(loops, orientation, scale))
        obj.data[SHAPE] = shape
    return True


def new_object(context, path, profile, orientation, stamp):
    """A curve object for a profile, its origin at the profile's base point, at the 3D cursor."""
    curve = bpy.data.curves.new(profile["name"], "CURVE")
    obj = bpy.data.objects.new(profile["name"], curve)
    obj.location = context.scene.cursor.location
    source.set_path(obj, path)
    obj[PROFILE_ID] = profile["id"]
    obj[ORIENTATION] = orientation
    obj[NAME] = profile["name"]
    obj[TYPE] = ""
    obj[MTIME] = stamp
    obj[MISSING] = False
    show(obj, profile, unit_scale(context.scene), always=True)
    context.collection.objects.link(obj)
    return obj


def reload(objects, scene, always=False):
    """Reload profile objects from their files, in place: only the curve's splines change, so
    the object, its transform, modifiers and materials, and whatever uses it (a bevel object,
    a Screw modifier) stay as they are. One whose profile hasn't changed is left alone (unless
    ``always``), so what is swept with it isn't worked out again.

    Returns ``(updated, missing, errors)``: objects updated, objects whose profile is no
    longer in its file, and messages for files that couldn't be read.
    """
    by_file = {}
    for obj in profile_objects(objects):
        if not source.edited(obj):
            by_file.setdefault(path_of(obj), []).append(obj)
    updated, missing, errors = [], [], []
    for path, objs in sorted(by_file.items()):
        stamp = mtime(path)
        try:
            data = convert.read(path)
        except FileNotFoundError:
            # Drift deletes the file when no block is a profile any more.
            for obj in objs:
                obj[MISSING] = True
                obj[MTIME] = stamp
            missing.extend(objs)
            continue
        except (OSError, convert.ProfileError) as e:
            source.failed(path, objs, stamp, e)
            errors.append("{}: {}".format(os.path.basename(path), e))
            continue
        for obj in objs:
            obj[MTIME] = stamp
            profile = convert.find(data, obj[PROFILE_ID])
            before = obj.data.get(SHAPE)
            scale = unit_scale(source.scene_of(obj, scene))
            if profile is None or not show(obj, profile, scale, always):
                obj[MISSING] = True
                missing.append(obj)
                continue
            # Renamed in Drift: follow, unless the object was renamed here.
            renamed = obj.get(NAME) != profile["name"]
            if renamed:
                if obj.name == obj.get(NAME):
                    obj.name = profile["name"]
                obj[NAME] = profile["name"]
            if always or renamed or obj.data[SHAPE] != before or obj.get(MISSING):
                updated.append(obj)
            obj[MISSING] = False
    return updated, missing, errors


_undone = False


def after_undo():
    """Blender undid or redid something: what follows Drift may be as it was before."""
    global _undone
    _undone = True


def changed(objects=None):
    """The profile objects whose file has changed since they were loaded (but for any open for
    editing, which wait). After an undo, all of them are looked over."""
    global _undone
    found = profile_objects(objects)
    stale, _undone = found if _undone else source.changed(found), False
    return [o for o in stale if not source.edited(o)]


def reshape(obj, scene, **properties):
    """Change which type an object shows, or how it is laid, and load it that way. Raises
    ``ProfileError`` (leaving it as it was) if that can't be read from its file."""
    path = path_of(obj)
    try:
        profile = convert.find(convert.read(path), obj[PROFILE_ID])
    except OSError as e:
        raise convert.ProfileError("could not read {}: {}".format(path, e.strerror)) from None
    if profile is None:
        raise convert.ProfileError("{} is not in Drift's file any more".format(obj.name))
    if convert.type_loops(profile, properties.get(TYPE, obj.get(TYPE, ""))) is None:
        raise convert.ProfileError("that type is not in Drift's file any more")
    if obj.data.users > 1:
        # A linked duplicate shares its curve: this one is to differ.
        obj.data = obj.data.copy()
    for key, value in properties.items():
        obj[key] = value
    show(obj, profile, unit_scale(source.scene_of(obj, scene)), always=True)


def sweep(context, profile, paths):
    """Sweep the profile along each of ``paths`` (curves), or along a new straight one a metre
    long at the 3D cursor if there are none. Returns the paths."""
    if orientation_of(profile) != "XY":
        reshape(profile, context.scene, **{ORIENTATION: "XY"})
    if not paths:
        name = "{} sweep".format(profile.name)
        curve = bpy.data.curves.new(name, "CURVE")
        spline = curve.splines.new("POLY")
        spline.points.add(1)
        spline.points[1].co = (1.0 / unit_scale(context.scene), 0.0, 0.0, 1.0)
        path = bpy.data.objects.new(name, curve)
        path.location = context.scene.cursor.location
        context.collection.objects.link(path)
        paths = [path]
    for path in paths:
        path.data.dimensions = "3D"
        path.data.bevel_mode = "OBJECT"
        path.data.bevel_object = profile
        path.data.use_fill_caps = True
    return paths


def lathe(context, profile):
    """Turn the profile round its upright axis with a Screw modifier. Returns the modifier."""
    if orientation_of(profile) != "XZ":
        reshape(profile, context.scene, **{ORIENTATION: "XZ"})
    screw = next((m for m in profile.modifiers if m.type == "SCREW"), None)
    if screw is None:
        screw = profile.modifiers.new(SCREW, "SCREW")
        screw.steps = STEPS
        screw.render_steps = STEPS
    screw.axis = "Z"
    screw.screw_offset = 0.0
    # The ends on the axis would each be a ring of points in one place.
    screw.use_merge_vertices = True
    return screw
