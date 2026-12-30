# SPDX-License-Identifier: GPL-3.0-or-later
"""Which of Drift's files an object came from: where it is, and whether it has changed."""

import atexit
import hashlib
import json
import os
import tempfile
import time

import bpy
from bpy.app.handlers import persistent

# Custom properties on each object that follows a file.
SOURCE = "drift_source"
# The same file as seen from the .blend's folder, so the two can be moved together.
RELATIVE = "drift_source_relative"
# The file's modification time (ns, as text) when the object was last loaded from it.
MTIME = "drift_mtime"
# Set while what the object shows is no longer in the file (deleted or unmarked in Drift).
MISSING = "drift_missing"
# On a curve or a mesh: what it was last made from, to leave it alone when only others have
# changed. (On the data, not its object: Blender's undo can put one back without the other.)
SHAPE = "drift_shape"

GONE = "gone"

#: Beside a drawing, the .blend that follows it: what Drift's Open in Blender opens again.
BLEND_FORMAT = "drift-blend"
BLEND_END = "-blend.json"
LINK_END = "-link.json"

#: How long a file that couldn't be opened is left alone (seconds): another program may have
#: it for a moment.
RETRY = 1.0
_retry_at = {}


def unit_scale(scene):
    return scene.unit_settings.scale_length or 1.0


def mtime(path):
    """The file's modification time as text, or ``GONE``."""
    try:
        return str(os.stat(path).st_mtime_ns)
    except OSError:
        return GONE


def path_of(obj):
    return os.path.normpath(bpy.path.abspath(obj[SOURCE]))


def set_path(obj, path):
    obj[SOURCE] = os.path.abspath(path)
    remember_relative(obj, bpy.data.filepath)


def digest(*what):
    """A short text that is the same only for the same things."""
    return hashlib.md5(json.dumps(what, sort_keys=True).encode("utf-8")).hexdigest()


def edited(obj):
    """Whether the object's shape is open for editing: Blender would put its own back over
    anything loaded meanwhile."""
    return obj.mode != "OBJECT" or getattr(obj.data, "is_editmode", False)


def changed(objects):
    """Those of ``objects`` whose file has changed since they were loaded. Each file is
    looked at once, however many objects follow it."""
    stamps = {}
    now = time.monotonic()
    out = []
    for obj in objects:
        path = path_of(obj)
        if path not in stamps:
            stamps[path] = None if _retry_at.get(path, 0.0) > now else mtime(path)
        if stamps[path] is not None and stamps[path] != obj.get(MTIME):
            out.append(obj)
    return out


def local(ids):
    """Those that are this .blend's own: what is linked from another can't be changed here. That goes
    for a library override of it too, and for an object made local without its shape: Blender crashes
    when a shape that is linked is made anew."""
    return [x for x in ids if is_local(x) and is_local(getattr(x, "data", None))]


def is_local(x):
    return x is None or (x.library is None and x.override_library is None)


def scene_of(obj, scene):
    """The scene an object is in: ``scene``, if it is in that or in none."""
    scenes = obj.users_scene
    return scene if not scenes or scene in scenes else scenes[0]


def followed(objects, scene):
    """Those of ``objects`` in a scene with Auto-reload on."""
    return [o for o in objects if scene_of(o, scene).drift_auto_reload]


def profiles_from(path):
    """Whether any profile here follows the profiles file at ``path``."""
    path = os.path.normpath(os.path.abspath(path))
    return any(
        o.type == "CURVE" and SOURCE in o and path_of(o) == path for o in local(bpy.data.objects)
    )


def failed(path, objects, stamp, error):
    """The file couldn't be read or used. One that isn't as it should be won't be until it
    changes; one that couldn't be opened may be in a moment."""
    if isinstance(error, OSError):
        _retry_at[path] = time.monotonic() + RETRY
    else:
        for obj in objects:
            obj[MTIME] = stamp


def remember_relative(obj, blend):
    """Note where the object's file is from the folder of the .blend at ``blend``."""
    relative = ""
    if blend:
        try:
            relative = os.path.relpath(obj[SOURCE], os.path.dirname(blend))
        except ValueError:  # On another drive.
            pass
    obj[RELATIVE] = relative


#: How often Blender says that it still has a .blend with a plan open (seconds). Drift takes one
#: said less than three times as long ago to be open, and doesn't start another Blender on it.
BEAT = 2.0
_beat = {"at": None, "said": None}


def marker():
    """Where this Blender says which .blend it has open: a file of its own, among the system's
    temporary ones. (Not beside the drawing: a folder that is synced would send every beat.)"""
    return os.path.join(tempfile.gettempdir(), "drift-blender-{}.open".format(os.getpid()))


def beat(has_plans, now=None):
    """Say that the .blend is still open, if it has a plan, every :data:`BEAT` seconds: the file at
    :func:`marker` names it, and is as new as the last beat. ``has_plans`` is asked only then.
    ``now`` (a monotonic time) makes it due. Never raises."""
    at = time.monotonic()
    if now is None and _beat["at"] is not None and at - _beat["at"] < BEAT:
        return
    _beat["at"] = at
    try:
        blend = bpy.data.filepath if has_plans() else ""
        if not blend:
            stop_beat()
        elif _beat["said"] != blend:
            with open(marker(), "w", encoding="utf-8", newline="\n") as f:
                f.write(blend)
            _beat["said"] = blend
        else:
            os.utime(marker())
    except OSError:
        _beat["said"] = None


def stop_beat():
    """No .blend with a plan is open here any more: Blender quits, or the add-on is turned off."""
    if _beat["said"] is not None:
        _beat["said"] = None
        try:
            os.remove(marker())
        except OSError:
            pass


#: Where Drift says which program it is, when it opens a drawing here: Open in Drift starts that.
DRIFT_NOTE = "drift.json"


def drift_note():
    """The file Drift's word is kept in, among this Blender's settings."""
    return os.path.join(bpy.utils.user_resource("CONFIG"), DRIFT_NOTE)


def drift_program():
    """The Drift that last opened a drawing in this Blender: its program, if it is still there."""
    try:
        with open(drift_note(), encoding="utf-8") as f:
            program = json.load(f).get("program")
    except (OSError, ValueError, AttributeError):
        return None
    if isinstance(program, str) and os.path.isabs(program) and os.path.isfile(program):
        return program
    return None


def remember_blend(links, blend):
    """The .blend at ``blend`` was saved with plans that follow the link files ``links``: say so
    beside each drawing (``Plan.drift-blend.json``), for Drift to open this .blend again and not a
    new one, or none while this Blender still has it open. Where two .blends follow one drawing, it
    is the one saved or opened last. Never raises."""
    if not blend:
        return
    for link in set(links):
        if not link.endswith(LINK_END) or not os.path.isfile(link):
            continue
        relative = ""
        try:
            relative = os.path.relpath(blend, os.path.dirname(link)).replace("\\", "/")
        except ValueError:  # On another drive.
            pass
        said = {
            "format": BLEND_FORMAT,
            "version": 1,
            "blend": blend,
            "relative": relative,
            # Where this Blender says that it still has it open: see ``beat``.
            "open": marker(),
        }
        text = json.dumps(said, indent=1, ensure_ascii=False) + "\n"
        path = link[: -len(LINK_END)] + BLEND_END
        try:
            with open(path, encoding="utf-8") as f:
                if f.read() == text:
                    continue
        except (OSError, UnicodeDecodeError):
            pass
        try:
            with open(path, "w", encoding="utf-8", newline="\n") as f:
                f.write(text)
        except OSError:
            pass


@persistent
def on_save(filepath, *_):
    """Before the .blend is saved at ``filepath``: note where each file is from there."""
    blend = filepath if isinstance(filepath, str) and filepath else bpy.data.filepath
    for obj in local(bpy.data.objects):
        if SOURCE in obj:
            remember_relative(obj, blend)


@persistent
def on_load(*_):
    """After a .blend is opened: a file that is where it was from the .blend is the one, even
    if both have been moved or copied somewhere else."""
    if not bpy.data.filepath:
        return
    folder = os.path.dirname(bpy.data.filepath)
    for obj in local(bpy.data.objects):
        relative = obj.get(RELATIVE)
        if SOURCE not in obj or not relative:
            continue
        # (Written on Windows, read elsewhere.)
        path = os.path.normpath(os.path.join(folder, relative.replace("\\", os.sep)))
        if path != obj[SOURCE] and os.path.isfile(path):
            obj[SOURCE] = path


def register():
    bpy.app.handlers.save_pre.append(on_save)
    bpy.app.handlers.load_post.append(on_load)
    atexit.register(stop_beat)


def unregister():
    bpy.app.handlers.save_pre.remove(on_save)
    bpy.app.handlers.load_post.remove(on_load)
    atexit.unregister(stop_beat)
    stop_beat()
