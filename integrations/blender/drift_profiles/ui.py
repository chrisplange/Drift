# SPDX-License-Identifier: GPL-3.0-or-later
"""File → Import → Drift (or a drawing dropped on the 3D view), the Drift tab in the 3D view's
sidebar, Drift in an object's properties, and following Drift's files as they change."""

import os
import subprocess
import time

import bpy
from bpy.props import (
    BoolProperty,
    CollectionProperty,
    EnumProperty,
    FloatProperty,
    FloatVectorProperty,
    IntProperty,
    PointerProperty,
    StringProperty,
)
from bpy.app.handlers import persistent
from bpy_extras.io_utils import ImportHelper
from mathutils import Matrix

from . import convert, curves, frames, materials, model, openings, plan, rooms, source, storeys

ORIENTATION_ITEMS = (
    ("XY", "XY · sweep", "Lay the profile flat, to sweep along a curve as its bevel object"),
    ("XZ", "XZ · lathe", "Stand the profile up, to spin round Z with a Screw modifier"),
)

#: What the file browser shows: the drawing, which stands for its files beside it, and those.
FILTER = "{};{};{}".format(
    convert.DRAWING_FILTER_GLOB, convert.FILTER_GLOB, convert.LINK_FILTER_GLOB
)

# How often Auto-reload looks at the files, in seconds: Drift rewrites them as often while the
# drawing changes, and on every save.
POLL = 0.1
# Where that takes a while, it takes at most one part in this many of Blender's time: looking
# (a slow network drive), and loading what changed (a big plan).
LOOKING, LOADING = 20, 4


def set_status(text):
    wm = bpy.context.window_manager
    if wm is None:
        return
    wm.drift_status = "{} · {}".format(text, time.strftime("%H:%M:%S"))
    for window in wm.windows:
        for area in window.screen.areas:
            if area.type == "VIEW_3D":
                area.tag_redraw()


def counted(n, what):
    return "{} {}{}".format(n, what, "" if n == 1 else "s")


#: Where a height comes from, beside its field.
HERE, PLANS, DRIFT, USUAL = "set here", "the plan's", "from Drift", "usual"
#: And a storey's level.
GROUND, BELOW = "the ground", "on the one below"


def length(metres, root):
    """A length as Blender's fields say it."""
    units = source.scene_of(root, bpy.context.scene).unit_settings
    if units.system == "NONE":
        return "{:.4g}".format(metres / (root.get(plan.SCALE) or 1.0))
    return bpy.utils.units.to_string(units.system, "LENGTH", metres, precision=4)


def in_object_mode():
    """Whether anything new can be made without mixing it into the undo steps of a mesh (or
    anything else) that is being edited."""
    layers = [w.view_layer for w in bpy.context.window_manager.windows]
    for layer in layers or [bpy.context.view_layer]:
        active = layer.objects.active
        if active is not None and active.mode != "OBJECT":
            return False
    return True


def moving():
    """Whether something is being moved, turned or scaled just now: what is under it is best
    left alone until that is done."""
    return any(
        op.bl_idname.startswith(("TRANSFORM_OT", "DRIFT_OT_drag"))
        for w in bpy.context.window_manager.windows
        for op in getattr(w, "modal_operators", ())
    )


def push_undo():
    """An undo step for what an update made: see ``plan``."""
    windows = bpy.context.window_manager.windows
    if windows:
        with bpy.context.temp_override(window=windows[0]):
            bpy.ops.ed.undo_push(message="Follow Drift")
    else:
        bpy.ops.ed.undo_push(message="Follow Drift")


def reload_and_report(objects, scene, always=False, make=True):
    """Reload the profiles and plans among ``objects`` (or all there are), and say so."""
    updated, missing, errors = curves.reload(objects, scene, always)
    plans = plan.reload(plan.roots(objects), scene, always, make)
    parts = []
    if updated:
        parts.append("Updated {}".format(counted(len(updated), "profile")))
    if plans[0]:
        parts.append("Updated {}".format(", ".join(r.name for r in plans[0])))
    missing = missing + plans[1]
    if missing:
        parts.append("{} missing in Drift".format(len(missing)))
    errors = errors + plans[2]
    parts.extend(errors)
    if parts:
        set_status(", ".join(parts))
    return updated + plans[0], missing, errors


class DRIFT_PG_choice(bpy.types.PropertyGroup):
    profile_id: StringProperty()
    use: BoolProperty(name="Import", default=True)
    orientation: EnumProperty(name="Orientation", items=ORIENTATION_ITEMS, default="XY")


def plan_changed(self, _context):
    if plan.is_root(self.id_data):
        plan.raise_all(self.id_data)


def set_here(own, changed):
    """What a height's field does when it is typed in: it is set here from then on (``own``)."""

    def update(self, context):
        if not plan._quiet:
            with plan.quietly():
                setattr(self, own, True)
            changed(self, context)

    return update


def ceilings_changed(self, _context):
    if plan.is_root(self.id_data):
        rooms.ceilings_changed(self.id_data, in_object_mode())


def building_changed(self, _context):
    if plan.is_root(self.id_data):
        storeys.join(self.id_data)


def buildings_there(_self, _context, _text):
    return sorted({name for name, _ in storeys.buildings()})


def level_changed(self, _context):
    if not plan._quiet and plan.is_root(self.id_data):
        storeys.settle(self.id_data)


def walls_changed(self, _context):
    obj = self.id_data
    # (Looking for the root takes a while: not for each height an update shows.)
    if plan._quiet or not plan.is_walls(obj):
        return
    root = plan.root_of(obj)
    if root is None:
        return
    if isinstance(self, DRIFT_PG_window):
        plan.keep_sill(root, self)
    plan.raise_all(root)


def model_changed(self, _context):
    plan.models_changed(self)


def may_be_model(_self, collection):
    # (One of a plan's own could end up showing itself inside itself.)
    return plan.PLAN not in collection


def may_be_around(_self, collection):
    # (Another plan's own can be, for a storey.)
    return plan.PLAN not in collection or collection.get(plan.PART) == "home"


def sent_unless_said(self, value, is_set):
    """Until it is ticked or unticked here, a plan's model goes where Drift draws views from one and
    has one to draw: the drawing has a section or an elevation mark, or a camera here is a view."""
    if is_set:
        return value
    root = self.id_data
    if not root.get(plan.MODEL_WANTED):
        return False
    return bool(root.get(plan.MARKS)) or model.has_view(source.scene_of(root, bpy.context.scene))


class DRIFT_PG_plan(bpy.types.PropertyGroup):
    own_height: BoolProperty(
        name="Own Wall Height",
        description="Set the height of all the plan's walls here. Without, it is as Drift has it",
        default=False,
        update=plan_changed,
    )
    wall_height: FloatProperty(
        name="Wall Height",
        description="How tall the plan's walls are (a run of walls can have a height of its own)",
        subtype="DISTANCE",
        min=0.001,
        default=plan.WALL_HEIGHT,
        update=set_here("own_height", plan_changed),
    )
    own_sill: BoolProperty(
        name="Own Window Sill",
        description="Set the sill of all the plan's windows here. Without, each is as Drift has it",
        default=False,
        update=plan_changed,
    )
    sill_height: FloatProperty(
        name="Window Sill",
        description="How far off the floor windows start (a window can have a sill of its own)",
        subtype="DISTANCE",
        min=0.0,
        default=plan.SILL_HEIGHT,
        update=set_here("own_sill", plan_changed),
    )
    ceilings: BoolProperty(
        name="Ceilings",
        description="Give each room a ceiling at the plan's wall height",
        default=False,
        update=ceilings_changed,
    )
    building: StringProperty(
        name="Building",
        description="Plans with the same name here are storeys of one building, each on top of the "
        "one below",
        update=building_changed,
        search=buildings_there,
    )
    # Where it comes in its building, from the lowest.
    storey: IntProperty(options={"HIDDEN"})
    own_level: BoolProperty(
        name="Own Floor Level",
        description="Set this storey's level here. Without, it stands on the walls of the one below",
        default=False,
        update=level_changed,
    )
    level: FloatProperty(
        name="Floor Level",
        description="How high this storey's floor is",
        subtype="DISTANCE",
        default=0.0,
        update=set_here("own_level", level_changed),
    )
    send_model: BoolProperty(
        name="Send Model to Drift",
        description="Each time the .blend is saved, write the plan as it stands here, with what is "
        "built round it, beside the drawing: Drift draws sections and elevations from it. On by "
        "itself for a plan opened from a Drift that draws them, once the drawing has a section or an "
        "elevation mark, or a camera is sent as a view",
        default=False,
        get_transform=sent_unless_said,
    )
    around: PointerProperty(
        name="With",
        description="Another collection to send with the plan's own: a roof, stairs, the site, or one "
        "with all the storeys in it",
        type=bpy.types.Collection,
        poll=may_be_around,
    )


class DRIFT_PG_send(bpy.types.PropertyGroup):
    """A scene sent to Drift as it is: nothing in it has to have come from Drift."""

    on: BoolProperty(
        name="Send Scene to Drift",
        description="Each time the .blend is saved, write the scene as a model for Drift, beside the "
        ".blend. Import that in Drift once: from then on Drift says when it has changed, and draws "
        "its views again in place",
        default=False,
    )
    collection: PointerProperty(
        name="Only",
        description="Send only what is in this collection. Empty: all of the scene that is rendered",
        type=bpy.types.Collection,
    )


def own_frame_changed(self, context):
    """Ticked for the first time, it starts as the frame is."""
    if self.own_frame and not self.is_property_set("width"):
        thing = self.id_data
        self.own_frame = False
        now = model.camera_of(thing, context.scene, Matrix.Identity(4), 1.0)
        if now is not None:
            self.width, self.height = now["width"], now["height"]
        else:
            self.width = self.width
        self.own_frame = True


class DRIFT_PG_camera(bpy.types.PropertyGroup):
    """What an orthographic camera is to Drift. (The two are apart: a camera can frame a view of
    everything, or only keep the rest of a big scene out of the file.)"""

    view: BoolProperty(
        name="Send as a View",
        description="Send this camera with the model: Drift can draw what it sees, as it frames it",
        default=False,
    )
    limit: BoolProperty(
        name="Limit What Is Sent",
        description="Send only the objects this camera may see: those that reach into its frame, "
        "between its clip start and end. Each goes whole or not at all. With several such cameras, "
        "what any of them sees",
        default=False,
    )
    own_frame: BoolProperty(
        name="Own Frame",
        description="Give this camera a frame of its own for Drift, whatever the scene's render "
        "size is. Renders are as before",
        default=False,
        update=own_frame_changed,
    )
    width: FloatProperty(
        name="Width", description="How wide its frame is", subtype="DISTANCE", min=0.001, default=1.0
    )
    height: FloatProperty(
        name="Height", description="How high its frame is", subtype="DISTANCE", min=0.001, default=1.0
    )
    shift: FloatVectorProperty(
        name="Shift",
        description="How far to the right and up the middle of its frame is from the camera's own",
        subtype="TRANSLATION",
        size=2,
        default=(0.0, 0.0),
    )


class DRIFT_PG_window(bpy.types.PropertyGroup):
    mark: StringProperty()
    own_sill: BoolProperty(
        name="Own Sill",
        description="Give this window a sill height of its own",
        default=False,
        update=walls_changed,
    )
    sill: FloatProperty(
        name="Sill",
        description="How far off the floor this window starts",
        subtype="DISTANCE",
        min=0.0,
        default=plan.SILL_HEIGHT,
        update=set_here("own_sill", walls_changed),
    )


class DRIFT_PG_walls(bpy.types.PropertyGroup):
    own_height: BoolProperty(
        name="Own Height",
        description="Give these walls a height of their own",
        default=False,
        update=walls_changed,
    )
    height: FloatProperty(
        name="Height",
        description="How tall these walls are",
        subtype="DISTANCE",
        min=0.001,
        default=plan.WALL_HEIGHT,
        update=set_here("own_height", walls_changed),
    )
    windows: CollectionProperty(type=DRIFT_PG_window)


class DRIFT_OT_import_profiles(bpy.types.Operator, ImportHelper):
    """Import a drawing linked from Drift, or profiles to sweep or lathe; they follow Drift"""

    bl_idname = "import_curve.drift_profiles"
    bl_label = "Import from Drift"
    bl_options = {"REGISTER", "UNDO"}

    filename_ext = ".drift"
    filter_glob: StringProperty(default=FILTER, options={"HIDDEN"})
    # (Not kept from one time to the next: a path that is given is a file dropped, or Drift's.)
    filepath: StringProperty(subtype="FILE_PATH", options={"SKIP_SAVE"})

    def invoke(self, context, _event):
        if self.properties.is_property_set("filepath") and self.filepath:
            return self.execute(context)
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        link = profiles = None
        try:
            if convert.is_drawing(self.filepath):
                link, profiles = convert.beside(self.filepath)
                if link is None and profiles is None:
                    raise convert.ProfileError(
                        "{} isn't linked to Blender yet: in Drift, choose File → Export → Link to "
                        "Blender".format(os.path.basename(self.filepath))
                    )
            elif convert.is_link(self.filepath):
                link = self.filepath
            else:
                profiles = self.filepath
            if link is not None:
                root = plan.import_plan(context, link)
                follow(context, root)
                select(context, [root])
                set_status("Imported {}".format(root.name))
                self.report({"INFO"}, "Imported {}, which follows Drift".format(root.name))
                # (A drawing's profiles are asked about once, with the plan: not at each import.)
                if profiles is not None and source.profiles_from(profiles):
                    profiles = None
            if profiles is not None:
                convert.read(profiles)
        except (OSError, convert.ProfileError) as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        if profiles is not None:
            bpy.ops.drift.choose_profiles("INVOKE_DEFAULT", filepath=profiles)
        return {"FINISHED"}


class DRIFT_FH_drawing(bpy.types.FileHandler):
    """A drawing dropped on the 3D view is imported"""

    bl_idname = "DRIFT_FH_drawing"
    bl_label = "Drift"
    bl_import_operator = "import_curve.drift_profiles"
    bl_file_extensions = ".drift"

    @classmethod
    def poll_drop(cls, context):
        return context.area is not None and context.area.type == "VIEW_3D"


class DRIFT_OT_choose_profiles(bpy.types.Operator):
    """Choose which of the file's profiles to import, and how each is laid"""

    bl_idname = "drift.choose_profiles"
    bl_label = "Import Drift Profiles"
    bl_options = {"REGISTER", "UNDO", "INTERNAL"}

    filepath: StringProperty(subtype="FILE_PATH", options={"HIDDEN"})
    choices: CollectionProperty(type=DRIFT_PG_choice)

    def invoke(self, context, event):
        try:
            data = convert.read(self.filepath)
        except (OSError, convert.ProfileError) as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        if not data["profiles"]:
            self.report({"WARNING"}, "The file has no profiles")
            return {"CANCELLED"}
        self.choices.clear()
        for p in data["profiles"]:
            c = self.choices.add()
            c.name = p["name"]
            c.profile_id = p["id"]
            c.orientation = "XZ" if convert.is_lathe(p) else "XY"
        return context.window_manager.invoke_props_dialog(self, width=360)

    def draw(self, context):
        layout = self.layout
        layout.label(text=os.path.basename(self.filepath))
        for c in self.choices:
            row = layout.row()
            row.prop(c, "use", text=c.name)
            row.prop(c, "orientation", text="")

    def execute(self, context):
        chosen = {c.profile_id: c.orientation for c in self.choices if c.use}
        objs = import_profiles(context, self.filepath, chosen)
        if objs is None:
            self.report({"ERROR"}, "Could not read {}".format(self.filepath))
            return {"CANCELLED"}
        self.report({"INFO"}, "Imported {} Drift profile(s)".format(len(objs)))
        return {"FINISHED"}


def follow(context, obj):
    """Something new follows Drift: turn Auto-reload on in its scene."""
    source.scene_of(obj, context.scene).drift_auto_reload = True


def select(context, objs):
    for o in context.view_layer.objects:
        o.select_set(False)
    selected = []
    for o in objs:
        try:
            o.select_set(True)
            selected.append(o)
        except RuntimeError:
            # In another scene, or a collection left out of the view.
            pass
    if selected:
        context.view_layer.objects.active = selected[0]


def import_profiles(context, path, chosen):
    """Import the profiles ``chosen`` (id → orientation) from the file at ``path``, picked.
    Returns the new objects, or None if the file can't be read."""
    stamp = source.mtime(path)
    try:
        data = convert.read(path)
    except (OSError, convert.ProfileError):
        return None
    objs = [
        curves.new_object(context, path, p, chosen[p["id"]], stamp)
        for p in data["profiles"]
        if p["id"] in chosen
    ]
    if objs:
        follow(context, objs[0])
        select(context, objs)
        set_status("Imported {} from {}".format(len(objs), os.path.basename(path)))
    return objs


class DRIFT_OT_reload(bpy.types.Operator):
    """Reload from Drift's files, in place, undoing changes made here to what Drift draws"""

    bl_idname = "drift.reload_profiles"
    bl_label = "Reload from Drift"
    bl_options = {"REGISTER", "UNDO"}

    selected_only: BoolProperty(name="Selected Only", default=False)

    def execute(self, context):
        objects = context.selected_objects if self.selected_only else None
        updated, missing, errors = reload_and_report(objects, context.scene, always=True)
        if not (updated or missing or errors):
            set_status("Nothing from Drift to reload")
        for e in errors:
            self.report({"ERROR"}, e)
        if missing:
            self.report(
                {"WARNING"},
                "Not in Drift's file any more: {}".format(", ".join(o.name for o in missing)),
            )
        return {"FINISHED"}


class DRIFT_OT_relink(bpy.types.Operator, ImportHelper):
    """Follow Drift's file in another place, for everything here that follows the same one"""

    bl_idname = "drift.relink"
    bl_label = "Relink to Drift's File"
    bl_options = {"REGISTER", "UNDO"}

    filename_ext = ".drift"
    filter_glob: StringProperty(default=FILTER, options={"HIDDEN"})

    @classmethod
    def poll(cls, context):
        return followed(context.active_object) is not None

    def execute(self, context):
        obj = followed(context.active_object)
        if convert.is_drawing(self.filepath):
            # The drawing stands for its file of the same kind.
            there = convert.beside(self.filepath)[0 if plan.is_root(obj) else 1]
            if there is None:
                self.report(
                    {"ERROR"},
                    "{} has no file of that kind beside it".format(os.path.basename(self.filepath)),
                )
                return {"CANCELLED"}
            self.filepath = there
        try:
            if convert.is_link(self.filepath) != plan.is_root(obj):
                kind = "link" if plan.is_root(obj) else "profiles"
                self.report({"ERROR"}, "{} follows a {} file".format(obj.name, kind))
                return {"CANCELLED"}
        except (OSError, convert.ProfileError) as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        old = source.path_of(obj)
        same = [o for o in bpy.data.objects if source.SOURCE in o and source.path_of(o) == old]
        for o in same:
            source.set_path(o, self.filepath)
        _, _, errors = reload_and_report(same, context.scene)
        for e in errors:
            self.report({"ERROR"}, e)
        return {"FINISHED"}


class DRIFT_OT_set_type(bpy.types.Operator):
    """Show this type of the block, as Drift has it"""

    bl_idname = "drift.set_type"
    bl_label = "Set Profile Type"
    bl_options = {"REGISTER", "UNDO"}

    type_id: StringProperty()

    @classmethod
    def poll(cls, context):
        return curves.is_profile(context.active_object) and context.mode == "OBJECT"

    def execute(self, context):
        try:
            curves.reshape(context.active_object, context.scene, **{curves.TYPE: self.type_id})
        except convert.ProfileError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        return {"FINISHED"}


class DRIFT_MT_type(bpy.types.Menu):
    bl_idname = "DRIFT_MT_type"
    bl_label = "Type"

    def draw(self, context):
        for type_id, name in [("", "As drawn")] + curves.types_of(context.active_object):
            self.layout.operator(
                DRIFT_OT_set_type.bl_idname, text=name, translate=False
            ).type_id = type_id


class DRIFT_OT_sweep(bpy.types.Operator):
    """Sweep the profile along the other selected curves (or a new straight one)"""

    bl_idname = "drift.sweep"
    bl_label = "Sweep Profile"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and curves.profile_objects(context.selected_objects)

    def execute(self, context):
        chosen = curves.profile_objects(context.selected_objects)
        if len(chosen) > 1:
            self.report({"ERROR"}, "Select one profile, and the curves to sweep it along")
            return {"CANCELLED"}
        paths = [o for o in context.selected_objects if o.type == "CURVE" and o != chosen[0]]
        try:
            paths = curves.sweep(context, chosen[0], paths)
        except convert.ProfileError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        select(context, paths)
        return {"FINISHED"}


class DRIFT_OT_lathe(bpy.types.Operator):
    """Turn the selected profiles round their base points' upright, with a Screw modifier"""

    bl_idname = "drift.lathe"
    bl_label = "Lathe Profile"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and curves.profile_objects(context.selected_objects)

    def execute(self, context):
        try:
            for obj in curves.profile_objects(context.selected_objects):
                curves.lathe(context, obj)
        except convert.ProfileError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        return {"FINISHED"}


class DRIFT_OT_clear_gone(bpy.types.Operator):
    """Delete what is hidden here because it was deleted in Drift"""

    bl_idname = "drift.clear_gone"
    bl_label = "Delete What Is Gone from Drift"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and plan.root_of(context.active_object) is not None

    def execute(self, context):
        n = plan.clear_gone(plan.root_of(context.active_object))
        self.report({"INFO"}, "Deleted {}".format(counted(n, "object")))
        return {"FINISHED"}


class DRIFT_OT_move_storey(bpy.types.Operator):
    """Move this storey past the next one in its building"""

    bl_idname = "drift.move_storey"
    bl_label = "Move Storey"
    bl_options = {"REGISTER", "UNDO"}

    up: BoolProperty(name="Up", default=True)

    @classmethod
    def poll(cls, context):
        root = plan.root_of(context.active_object)
        return root is not None and bool(storeys.building_of(root))

    def execute(self, context):
        root = plan.root_of(context.active_object)
        return {"FINISHED"} if storeys.move(root, 1 if self.up else -1) else {"CANCELLED"}


def sent_from(context):
    """The plans whose models are sent from here: the active object's, or, with a camera active, those of
    the scene (a camera is of no plan, but it is sent with each)."""
    thing = context.active_object
    root = plan.root_of(thing)
    if root is not None:
        return [root]
    if thing is None or thing.type != "CAMERA":
        return []
    return [r for r in local_plans() if context.scene in r.users_scene]


class DRIFT_OT_send_model(bpy.types.Operator):
    """Write the plan's model beside the drawing now, for Drift to draw views of"""

    bl_idname = "drift.send_model"
    bl_label = "Send Model to Drift"
    bl_options = {"REGISTER"}

    @classmethod
    def poll(cls, context):
        return bool(sent_from(context))

    def execute(self, context):
        roots = sent_from(context)
        # (Of several, those that are sent.)
        if len(roots) > 1:
            roots = [r for r in roots if r.drift_plan_settings.send_model]
            if not roots:
                self.report({"ERROR"}, "Tick the plans to send first")
                return {"CANCELLED"}
        said, failed = [], False
        for root in roots:
            sent, text = model.try_to_send(root)
            failed |= not sent
            said.append(text or (model.up_to_date(root) if sent else model.unsent(root)))
        text = ", ".join(said)
        set_status(text)
        self.report({"ERROR" if failed else "INFO"}, text)
        return {"CANCELLED"} if failed else {"FINISHED"}


def send_scene_and_say(operator, scene):
    """Write the scene's model now. Where it is, or None, with the reason reported."""
    sent, text = model.try_to_send_scene(scene)
    if not sent:
        text = text or model.scene_unsent(scene)
        set_status(text)
        operator.report({"ERROR"}, text)
        return None
    text = text or "Drift has {}'s model as it is".format(scene.name)
    set_status(text)
    operator.report({"INFO"}, text)
    return model.scene_path(scene)


class DRIFT_OT_send_scene(bpy.types.Operator):
    """Write the scene's model beside the .blend now, for Drift to draw views of"""

    bl_idname = "drift.send_scene"
    bl_label = "Send Scene to Drift"
    bl_options = {"REGISTER"}

    def execute(self, context):
        return {"FINISHED"} if send_scene_and_say(self, context.scene) else {"CANCELLED"}


class DRIFT_OT_open_in_drift(bpy.types.Operator):
    """Write the scene's model, and open it in Drift to choose the views to draw"""

    bl_idname = "drift.open_in_drift"
    bl_label = "Open in Drift"
    bl_options = {"REGISTER"}

    def execute(self, context):
        path = send_scene_and_say(self, context.scene)
        if path is None:
            return {"CANCELLED"}
        program = source.drift_program()
        name = os.path.basename(path)
        if program is None:
            # Drift says where it is when it opens a drawing here: until then, by hand.
            self.report(
                {"WARNING"},
                "Drop {} on Drift's window, or choose File → Import there (it is beside the "
                ".blend)".format(name),
            )
            return {"FINISHED"}
        try:
            # (The program alone, with the file as its one argument: no shell reads either.)
            subprocess.Popen(
                [program, path],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                cwd=os.path.dirname(program) or None,
            )
        except OSError as e:
            self.report({"ERROR"}, "Could not start Drift: {}".format(e.strerror or e))
            return {"CANCELLED"}
        self.report({"INFO"}, "Opening {} in Drift".format(name))
        return {"FINISHED"}


def followed(obj):
    """The object that says which file ``obj`` follows: itself, or its plan's root."""
    return obj if curves.is_profile(obj) else plan.root_of(obj)


def anything_follows():
    """Whether anything in the .blend follows Drift."""
    return bool(curves.profile_objects() or plan.roots())


class DRIFT_MT_follow(bpy.types.Menu):
    """What is seldom needed: following Drift needs none of it"""

    bl_idname = "DRIFT_MT_follow"
    bl_label = "Drift"

    def draw(self, context):
        layout = self.layout
        layout.operator(DRIFT_OT_import_profiles.bl_idname, text="Import…", icon="IMPORT")
        layout.separator()
        layout.prop(
            context.scene, "drift_auto_reload", text="Pause Following", invert_checkbox=True
        )
        layout.operator(DRIFT_OT_reload.bl_idname, text="Reload All", icon="FILE_REFRESH")
        op = layout.operator(DRIFT_OT_reload.bl_idname, text="Reload Selected")
        op.selected_only = True
        layout.operator(DRIFT_OT_relink.bl_idname, text="Relink…", icon="FILE_FOLDER")
        layout.separator()
        layout.operator(DRIFT_OT_clear_gone.bl_idname, text="Delete What Is Gone from Drift")


def draw_cameras(layout, scene):
    """Which of the scene's cameras go with a model, and which limit it: set on each camera."""
    ticked = [o for o in scene.objects if model.is_ortho(o)]
    views = [o.name for o in ticked if o.drift_camera.view]
    limits = [o.name for o in ticked if o.drift_camera.limit]
    if views:
        layout.label(text="Views: {}".format(", ".join(views)), icon="CAMERA_DATA")
    if limits:
        layout.label(text="Only what {} see{}".format(", ".join(limits), "s" * (len(limits) == 1)))
    if not (views or limits):
        layout.label(text="A camera's properties have Drift's ticks", icon="CAMERA_DATA")


def draw_file(layout, obj):
    row = layout.row(align=True)
    row.label(text=os.path.basename(obj[source.SOURCE]), icon="FILE")
    row.operator(DRIFT_OT_relink.bl_idname, text="", icon="FILE_FOLDER")


def draw_own(layout, of, own, value, text, otherwise):
    """A height that can be set here, and where the one there is comes from."""
    row = layout.row(align=True)
    row.prop(of, own, text="")
    field = row.row(align=True)
    # (Dimmed, but it can be typed in: that ticks it.)
    field.active = getattr(of, own)
    field.prop(of, value, text=text)
    field.label(text=HERE if getattr(of, own) else otherwise)


def draw_said(layout, heights, root):
    """What Drift has, where that isn't the whole of what is shown."""
    texts = [length(h, root) for h in heights]
    layout.label(text="Drift says {}".format(" to ".join(texts)))


class DriftTab:
    """A panel of the Drift tab, in the 3D view's sidebar: what is about the plan or the profile.
    What is about one wall, door or block copy is with the object's own properties."""

    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Drift"


class DRIFT_PT_profiles(DriftTab, bpy.types.Panel):
    bl_label = "Drift"
    bl_idname = "DRIFT_PT_profiles"

    def draw_header_preset(self, _context):
        self.layout.menu(DRIFT_MT_follow.bl_idname, text="", icon="DOWNARROW_HLT")

    def draw(self, context):
        layout = self.layout
        if not anything_follows():
            layout.label(text="Nothing from Drift is here yet")
            layout.operator(DRIFT_OT_import_profiles.bl_idname, text="Import…", icon="IMPORT")
        elif not context.scene.drift_auto_reload:
            row = layout.row(align=True)
            row.label(text="Paused", icon="PAUSE")
            row.prop(context.scene, "drift_auto_reload", text="Follow Drift", toggle=True)
        status = context.window_manager.drift_status
        if status:
            layout.label(text=status)
        missing = [
            o for o in curves.profile_objects() + plan.roots() if o.get(source.MISSING)
        ]
        if missing:
            box = layout.box()
            box.label(text="Not in Drift's file any more:", icon="ERROR")
            for o in missing:
                box.label(text=o.name)
        obj = context.active_object
        if obj is not None and plan.PLAN in obj and followed(obj) is None:
            text = "Import the drawing again to follow it"
            if not source.local([obj]):
                text = "Linked: it follows Drift in its own .blend"
            layout.box().label(text=text, icon="INFO")


class DRIFT_PT_profile(DriftTab, bpy.types.Panel):
    bl_label = "Profile"
    bl_idname = "DRIFT_PT_profile"
    bl_parent_id = DRIFT_PT_profiles.bl_idname

    @classmethod
    def poll(cls, context):
        return curves.is_profile(context.active_object)

    def draw(self, context):
        layout, obj = self.layout, context.active_object
        layout.label(text="{} · {}".format(obj.get(curves.NAME, obj.name), obj[curves.PROFILE_ID]))
        draw_file(layout, obj)
        if curves.types_of(obj):
            layout.menu(DRIFT_MT_type.bl_idname, text=curves.type_name(obj), translate=False)
        layout.label(text="Laid in {}".format(curves.orientation_of(obj)))
        row = layout.row(align=True)
        row.operator(DRIFT_OT_sweep.bl_idname, text="Sweep")
        row.operator(DRIFT_OT_lathe.bl_idname, text="Lathe")


class PlanPanel(DriftTab):
    """A panel about the plan that the active object is of."""

    bl_parent_id = DRIFT_PT_profiles.bl_idname

    @classmethod
    def poll(cls, context):
        return plan.root_of(context.active_object) is not None


class DRIFT_PT_plan(PlanPanel, bpy.types.Panel):
    bl_label = "Plan"
    bl_idname = "DRIFT_PT_plan"

    def draw(self, context):
        layout, root = self.layout, plan.root_of(context.active_object)
        layout.label(text=root.name, icon="HOME")
        draw_file(layout, root)
        settings = root.drift_plan_settings
        said = root.get(plan.SAID)
        draw_own(
            layout, settings, "own_height", "wall_height", "Wall Height", DRIFT if said else USUAL
        )
        if said and settings.own_height:
            draw_said(layout, [said], root)
        draw_own(layout, settings, "own_sill", "sill_height", "Window Sill", USUAL)
        layout.prop(settings, "ceilings")
        gone = len(plan.gone(root))
        if gone:
            layout.operator(
                DRIFT_OT_clear_gone.bl_idname, text="Delete {} Gone from Drift".format(gone)
            )


class DRIFT_PT_storeys(PlanPanel, bpy.types.Panel):
    bl_label = "Storeys"
    bl_idname = "DRIFT_PT_storeys"

    def draw(self, context):
        layout, root = self.layout, plan.root_of(context.active_object)
        settings = root.drift_plan_settings
        layout.prop(settings, "building")
        there = storeys.storeys_of(root)
        if not there:
            return
        below = GROUND if root == there[0] else BELOW
        draw_own(layout, settings, "own_level", "level", "Floor Level", below)
        scale = storeys.scale_of(root)
        off = storeys.off_level(root) * scale
        if abs(off) > 1e-4:
            layout.label(text="Moved {} from its level".format(length(off, root)))
        # The highest at the top.
        for storey, level in reversed(storeys.levels(there)):
            row = layout.row(align=True)
            row.label(
                text="{} · {}".format(storey.name, length(level, storey)),
                icon="RADIOBUT_ON" if storey == root else "RADIOBUT_OFF",
            )
            if storey == root and len(there) > 1:
                row.operator(DRIFT_OT_move_storey.bl_idname, text="", icon="TRIA_UP").up = True
                row.operator(DRIFT_OT_move_storey.bl_idname, text="", icon="TRIA_DOWN").up = False


class DRIFT_PT_send(PlanPanel, bpy.types.Panel):
    bl_label = "Send Model to Drift"
    bl_idname = "DRIFT_PT_send"

    @classmethod
    def poll(cls, context):
        return bool(sent_from(context))

    def draw_header(self, context):
        roots = sent_from(context)
        if len(roots) == 1:
            self.layout.prop(roots[0].drift_plan_settings, "send_model", text="")

    def draw(self, context):
        layout, roots = self.layout, sent_from(context)
        column = layout.column()
        column.active = any(r.drift_plan_settings.send_model for r in roots)
        column.label(text="With each save of the .blend")
        if len(roots) == 1:
            column.prop(roots[0].drift_plan_settings, "around")
        else:
            for root in roots:
                layout.prop(root.drift_plan_settings, "send_model", text=root.name)
        draw_cameras(layout, source.scene_of(roots[0], context.scene))
        layout.operator(DRIFT_OT_send_model.bl_idname, text="Send Now", icon="EXPORT")


def draw_state(layout, context, obj):
    """Whether a camera's view in Drift moves with it, and what that waits for."""
    if not obj.drift_camera.view:
        return
    roots = sent_from(context)
    if not roots:
        layout.label(text="Goes with Send Scene to Drift, on saving")
        return
    on = [r for r in roots if r.drift_plan_settings.send_model]
    if not on:
        layout.label(text="Not sent: Send Model to Drift is off", icon="ERROR")
        if len(roots) == 1:
            layout.prop(roots[0].drift_plan_settings, "send_model")
    elif not any(model.is_told(r) for r in on):
        layout.label(text="Send it once: then its view follows", icon="INFO")
    else:
        layout.label(text="Its view follows it, where Drift", icon="CHECKMARK")
        layout.label(text="updates views from Blender by itself", icon="BLANK1")
    layout.operator(DRIFT_OT_send_model.bl_idname, text="Send Now", icon="EXPORT")


class DRIFT_PT_send_scene(DriftTab, bpy.types.Panel):
    """A scene with nothing of Drift's in it goes too: all of it, or one collection."""

    bl_label = "Send Scene to Drift"
    bl_idname = "DRIFT_PT_send_scene"
    bl_parent_id = DRIFT_PT_profiles.bl_idname
    bl_options = {"DEFAULT_CLOSED"}

    def draw_header(self, context):
        self.layout.prop(context.scene.drift_send, "on", text="")

    def draw(self, context):
        layout, settings = self.layout, context.scene.drift_send
        column = layout.column()
        column.active = settings.on
        column.label(text="With each save of the .blend")
        layout.prop(settings, "collection")
        if not bpy.data.filepath:
            layout.label(text="Save the .blend first: the model goes beside it", icon="INFO")
        else:
            name = os.path.splitext(os.path.basename(bpy.data.filepath))[0]
            layout.label(text=name + model.obj.EXTENSION, icon="FILE")
        draw_cameras(layout, context.scene)
        row = layout.row(align=True)
        row.operator(DRIFT_OT_send_scene.bl_idname, text="Send Now", icon="EXPORT")
        row.operator(DRIFT_OT_open_in_drift.bl_idname, text="Open in Drift")


class DRIFT_PT_object(bpy.types.Panel):
    """Properties → Object: what is set for this one run of walls, door, window or block copy, and
    what a camera is to Drift."""

    bl_label = "Drift"
    bl_idname = "DRIFT_PT_object"
    bl_space_type = "PROPERTIES"
    bl_region_type = "WINDOW"
    bl_context = "object"

    @classmethod
    def poll(cls, context):
        obj = context.object
        if obj is None:
            return False
        if obj.type == "CAMERA":
            return True
        if plan.root_of(obj) is None:
            return False
        return plan.is_walls(obj) or plan.is_copy(obj) or openings.is_opening(obj)

    def draw(self, context):
        obj = context.object
        if obj.type == "CAMERA":
            self.draw_camera(self.layout, obj, context)
        elif plan.is_walls(obj):
            self.draw_walls(self.layout, obj)
        elif plan.is_copy(obj):
            self.draw_copy(self.layout, obj)
        else:
            self.draw_opening(self.layout, obj)

    def draw_camera(self, layout, obj, context):
        if not model.is_ortho(obj):
            layout.label(text="Drift draws orthographic views", icon="INFO")
            layout.prop(obj.data, "type")
            return
        layout.prop(obj.drift_camera, "view")
        layout.prop(obj.drift_camera, "limit")
        layout.prop(obj.drift_camera, "own_frame")
        if obj.drift_camera.own_frame:
            column = layout.column(align=True)
            column.prop(obj.drift_camera, "width")
            column.prop(obj.drift_camera, "height")
            column.prop(obj.drift_camera, "shift")
            layout.operator(frames.DRIFT_OT_fit_frame.bl_idname, icon="FULLSCREEN_EXIT")
            layout.label(text="Or drag its handles in the 3D view")
        draw_state(layout, context, obj)

    def draw_walls(self, layout, obj):
        own = obj.drift_walls_settings
        root = plan.root_of(obj)
        settings = root.drift_plan_settings
        heights, whole, sills = plan.said_of(obj, root)
        there = PLANS if settings.own_height else DRIFT if heights and whole else USUAL
        draw_own(layout, own, "own_height", "height", "Height", there)
        if heights and (own.own_height or settings.own_height or len(heights) > 1 or not whole):
            draw_said(layout, heights, root)
        for w in own.windows:
            there = PLANS if settings.own_sill else DRIFT if w.name in sills else USUAL
            draw_own(layout, w, "own_sill", "sill", "{} Sill".format(w.mark), there)
            if w.name in sills and (w.own_sill or settings.own_sill):
                draw_said(layout, [sills[w.name]], root)
        if materials.SLOTS in obj.data:
            for slot, text in zip(obj.material_slots, materials.WALL_SLOTS):
                layout.prop(slot, "material", text=text)

    def draw_copy(self, layout, obj):
        symbol = plan.symbol_of(obj)
        if symbol is not None:
            layout.label(text=symbol.name, icon="OUTLINER_OB_GROUP_INSTANCE")
            layout.prop(symbol, "drift_model", text="Model")

    def draw_opening(self, layout, obj):
        for symbol, text in zip(openings.models_for(obj), ("Model", "Model for This Type")):
            layout.label(text=symbol.name)
            layout.prop(symbol, "drift_model", text=text)


#: Every panel, a parent before what is in it.
PANELS = (
    DRIFT_PT_profiles,
    DRIFT_PT_profile,
    DRIFT_PT_plan,
    DRIFT_PT_storeys,
    DRIFT_PT_send,
    DRIFT_PT_send_scene,
    DRIFT_PT_object,
)


def tell_moved():
    """Have the views of cameras in Drift move with them: also while one is being dragged. (Not while
    an animation plays: a file for each of its frames would be of no use.)"""
    if any(w.screen.is_animation_playing for w in bpy.context.window_manager.windows):
        return
    for root in local_plans():
        try:
            model.tell_moved(root)
        except (OSError, model.ModelError):
            pass  # (Tried again at the next look, and saving says what is wrong.)


def local_plans():
    """The plans that are this .blend's own."""
    return source.local(plan.roots())


def say_which_blend():
    """Beside each drawing a plan here follows: that this .blend follows it, and is open."""
    source.beat(local_plans, now=True)
    source.remember_blend([source.path_of(r) for r in local_plans()], bpy.data.filepath)


def auto_reload():
    """The timer: reload what follows a file that Drift has written since it was loaded."""
    began = time.monotonic()
    looked = None
    source.beat(local_plans)
    try:
        tell_moved()
        scene = bpy.context.scene
        # (Changing the scene under a render can crash it: that waits.)
        if scene is not None and not bpy.app.is_job_running("RENDER") and not moving():
            storeys.stack()
            make = in_object_mode()
            stale = source.followed(curves.changed(), scene) + plan.changed(scene, make)
            looked = time.monotonic()
            if stale:
                made = plan.made
                try:
                    reload_and_report(stale, scene, make=make)
                finally:
                    if plan.made != made:
                        push_undo()
    except Exception as e:  # A timer that raises is dropped: keep going.
        print("Drift auto-reload:", e)
    ended = time.monotonic()
    looked = looked or ended
    return max(POLL, LOOKING * (looked - began), LOADING * (ended - looked))


@persistent
def on_undo(*_):
    curves.after_undo()
    plan.after_undo()
    storeys.after_undo()


@persistent
def on_load(*_):
    plan.forget()
    model.forget()
    for root in plan.roots():
        plan.adopt(root)
    say_which_blend()


@persistent
def on_save(*_):
    # Which of two is the duplicate is only sure while the .blend stays open.
    plan.disown_duplicates()
    plan.before_save()


@persistent
def on_saved(*_):
    plan.after_save()
    text = model.send_all()
    if text:
        set_status(text)
    say_which_blend()


@persistent
def on_save_failed(*_):
    plan.after_save()


HANDLERS = (
    ("undo_post", on_undo),
    ("redo_post", on_undo),
    ("load_post", on_load),
    ("save_pre", on_save),
    ("save_post", on_saved),
    ("save_post_fail", on_save_failed),
)


def menu_import(self, context):
    self.layout.operator(DRIFT_OT_import_profiles.bl_idname, text="Drift (.drift)")


classes = (
    DRIFT_PG_choice,
    DRIFT_PG_plan,
    DRIFT_PG_send,
    DRIFT_PG_camera,
    DRIFT_PG_window,
    DRIFT_PG_walls,
    DRIFT_OT_import_profiles,
    DRIFT_FH_drawing,
    DRIFT_OT_choose_profiles,
    DRIFT_OT_reload,
    DRIFT_OT_relink,
    DRIFT_OT_set_type,
    DRIFT_MT_type,
    DRIFT_OT_sweep,
    DRIFT_OT_lathe,
    DRIFT_OT_clear_gone,
    DRIFT_OT_move_storey,
    DRIFT_OT_send_model,
    DRIFT_OT_send_scene,
    DRIFT_OT_open_in_drift,
    DRIFT_MT_follow,
    *frames.CLASSES,
    *PANELS,
)


def register():
    for cls in classes:
        bpy.utils.register_class(cls)
    bpy.types.Scene.drift_auto_reload = BoolProperty(
        name="Follow Drift",
        description="Follow Drift as it changes the files: as you draw, and on save. On for whatever "
        "is imported",
        default=False,
    )
    bpy.types.WindowManager.drift_status = StringProperty(name="Drift status")
    bpy.types.Scene.drift_send = PointerProperty(type=DRIFT_PG_send)
    bpy.types.Object.drift_camera = PointerProperty(type=DRIFT_PG_camera)
    bpy.types.Object.drift_plan_settings = PointerProperty(type=DRIFT_PG_plan)
    bpy.types.Object.drift_walls_settings = PointerProperty(type=DRIFT_PG_walls)
    bpy.types.Collection.drift_model = PointerProperty(
        name="Model",
        description="Shown on every copy in the plan, in place of the symbol or the simple door or "
        "window: a collection with its origin at the block's base point, or at the hinge jamb's foot "
        "on the face it swings to",
        type=bpy.types.Collection,
        poll=may_be_model,
        update=model_changed,
    )
    source.register()
    frames.register()
    for name, handler in HANDLERS:
        getattr(bpy.app.handlers, name).append(handler)
    bpy.types.TOPBAR_MT_file_import.append(menu_import)
    if not bpy.app.timers.is_registered(auto_reload):
        bpy.app.timers.register(auto_reload, first_interval=POLL, persistent=True)


def unregister():
    frames.unregister()
    if bpy.app.timers.is_registered(auto_reload):
        bpy.app.timers.unregister(auto_reload)
    bpy.types.TOPBAR_MT_file_import.remove(menu_import)
    for name, handler in HANDLERS:
        getattr(bpy.app.handlers, name).remove(handler)
    source.unregister()
    plan.forget()
    del bpy.types.Collection.drift_model
    del bpy.types.Object.drift_walls_settings
    del bpy.types.Object.drift_plan_settings
    del bpy.types.Object.drift_camera
    del bpy.types.Scene.drift_send
    del bpy.types.WindowManager.drift_status
    del bpy.types.Scene.drift_auto_reload
    for cls in reversed(classes):
        bpy.utils.unregister_class(cls)
