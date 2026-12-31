# SPDX-License-Identifier: GPL-3.0-or-later
"""The frame a camera has for Drift, in the 3D view: drawn there, as Blender shows only the render's, and
fitted by hand. Each side and corner has a handle; dragged, it goes to the corner of what is modelled that
is under the pointer, as Blender's own vertex snapping has it, or freely with Ctrl held.

A side moves by itself: the opposite one stays, so the frame's middle moves too. That is kept beside the
frame's size (``shift``), and the camera, its lens and the render are left as they are.
"""

import bpy
import gpu
import numpy
from bpy.props import EnumProperty
from bpy_extras import view3d_utils
from gpu_extras.batch import batch_for_shader
from mathutils import Matrix, Vector

from . import model

ORANGE = (1.0, 0.616, 0.165)
#: How near the pointer a corner has to be (pixels, before the interface's scale).
NEAR = 14.0
#: How far outside the frame its handles are, looking through the camera.
AWAY = 14.0
#: No more of the scene's corners than this are looked at.
MOST = 3_000_000
#: The least a frame can be, in Blender's units: as its fields have it.
LEAST = 0.001

#: The handles: which side each moves, across and up.
HANDLES = {
    "LEFT": (-1, 0),
    "RIGHT": (1, 0),
    "BOTTOM": (0, -1),
    "TOP": (0, 1),
    "BOTTOM_LEFT": (-1, -1),
    "BOTTOM_RIGHT": (1, -1),
    "TOP_LEFT": (-1, 1),
    "TOP_RIGHT": (1, 1),
}


def has_frame(thing):
    """Whether a camera has a frame of its own for Drift."""
    return model.is_ortho(thing) and thing.drift_camera.own_frame


def corners(thing, scene):
    """The corners of a camera's frame in the world, from the bottom left round, or None."""
    camera = model.camera_of(thing, scene, Matrix.Identity(4), 1.0)
    if camera is None:
        return None
    at, right, up = (Vector(camera[key]) for key in ("at", "right", "up"))
    right, up = right * camera["width"] / 2.0, up * camera["height"] / 2.0
    return [at - right - up, at + right - up, at + right + up, at - right + up]


def looked_through(thing, context):
    """Whether the 3D view is what this camera sees."""
    seen = context.region_data
    return seen is not None and seen.view_perspective == "CAMERA" and context.space_data.camera == thing


def in_view(thing, context):
    """The same as a 3D view is to show them: seen through the camera itself, the frame would be nearer
    than it starts to see, and so not be there. (Straight ahead of a camera without a lens, it looks the
    same however far off it is.)"""
    at = corners(thing, context.scene)
    if at is None or not looked_through(thing, context):
        return at
    near, far = thing.data.clip_start, thing.data.clip_end
    ahead = thing.matrix_world.to_3x3() @ Vector((0.0, 0.0, -(near + (far - near) * 0.001)))
    return [p + ahead for p in at]


def draw():
    """The frames, in the 3D view."""
    context = bpy.context
    space = context.space_data
    if space is None or not space.overlay.show_overlays:
        return
    lines = []
    for thing in context.visible_objects:
        at = in_view(thing, context) if has_frame(thing) else None
        if at is not None:
            lines += [p for i in range(4) for p in (at[i], at[(i + 1) % 4])]
    if not lines:
        return
    shader = gpu.shader.from_builtin("POLYLINE_UNIFORM_COLOR")
    shader.bind()
    shader.uniform_float("viewportSize", gpu.state.viewport_get()[2:])
    shader.uniform_float("lineWidth", 2.0 * context.preferences.system.ui_scale)
    shader.uniform_float("color", (*ORANGE, 1.0))
    batch_for_shader(shader, "LINES", {"pos": lines}).draw(shader)


def pulled(low, high, side, to):
    """A frame's two sides along one of its axes, with the one that ``side`` says (-1 or 1; 0 for
    neither) at ``to``. It never passes the other."""
    if side < 0:
        low = min(to, high - LEAST)
    elif side > 0:
        high = max(to, low + LEAST)
    return low, high


def scene_corners(depsgraph, skip=None):
    """Every corner of the meshes that show in the scene, copies' too, in the world: an array of
    three across."""
    found, count = [numpy.empty((0, 3), numpy.float32)], 0
    meshes = {}
    for shown in depsgraph.object_instances:
        thing = shown.object
        if thing.type != "MESH" or not shown.show_self or thing.original == skip:
            continue
        data = thing.data
        n = len(data.vertices)
        if not n or count + n > MOST:
            continue
        key = data.as_pointer()
        if key not in meshes:
            own = numpy.empty(n * 3, numpy.float32)
            data.vertices.foreach_get("co", own)
            meshes[key] = own.reshape(-1, 3)
        m = numpy.array(shown.matrix_world, numpy.float32)
        found.append(meshes[key] @ m[:3, :3].T + m[:3, 3])
        count += n
    return numpy.concatenate(found)


def on_screen(points, matrix, width, height):
    """Where points of the world are in a 3D view of this size and perspective matrix, in pixels. What
    is behind it is nowhere (NaN)."""
    m = numpy.array(matrix, numpy.float64)
    at = points @ m[:3, :3].T + m[:3, 3]
    w = points @ m[3, :3] + m[3, 3]
    with numpy.errstate(divide="ignore", invalid="ignore"):
        x = numpy.where(w > 1e-9, (at[:, 0] / w + 1.0) * width / 2.0, numpy.nan)
        y = numpy.where(w > 1e-9, (at[:, 1] / w + 1.0) * height / 2.0, numpy.nan)
    return numpy.stack((x, y), axis=1)


def nearest(places, pointer, within):
    """Which of ``places`` on the screen is nearest the pointer, no further than ``within``, or None."""
    if not len(places):
        return None
    far = numpy.hypot(places[:, 0] - pointer[0], places[:, 1] - pointer[1])
    far = numpy.where(numpy.isnan(far), numpy.inf, far)
    best = int(far.argmin())
    return best if far[best] <= within else None


class Held:
    """A camera's frame while a side or a corner of it is dragged."""

    def __init__(self, thing, scene, handle):
        self.thing, self.sides = thing, HANDLES[handle]
        ticks = thing.drift_camera
        self.before = (ticks.width, ticks.height, *ticks.shift)
        camera = model.camera_of(thing, scene, Matrix.Identity(4), 1.0)
        self.at, self.right, self.up = (Vector(camera[k]) for k in ("at", "right", "up"))

    def handle(self):
        """Where the handle was, in the world."""
        wide, high = self.before[:2]
        x, y = self.sides
        return self.at + self.right * (x * wide / 2.0) + self.up * (y * high / 2.0)

    def pull(self, point):
        """Bring what is dragged to a point of the world, however far in front of the camera it is."""
        wide, high, sx, sy = self.before
        off = point - self.at
        left, right = pulled(-wide / 2.0, wide / 2.0, self.sides[0], off.dot(self.right))
        bottom, top = pulled(-high / 2.0, high / 2.0, self.sides[1], off.dot(self.up))
        self.put(
            right - left, top - bottom, sx + (left + right) / 2.0, sy + (bottom + top) / 2.0
        )

    def put(self, wide, high, sx, sy):
        ticks = self.thing.drift_camera
        ticks.width, ticks.height, ticks.shift = wide, high, (sx, sy)

    def let_go(self):
        self.put(*self.before)


class DRIFT_OT_drag_frame(bpy.types.Operator):
    """Drag this side of the camera's frame for Drift. It snaps to the corners of what is modelled; hold
    Ctrl to drag it freely"""

    bl_idname = "drift.drag_frame"
    bl_label = "Fit Drift Frame"
    bl_options = {"REGISTER", "UNDO", "BLOCKING", "INTERNAL"}

    handle: EnumProperty(items=[(k, k.replace("_", " ").title(), "") for k in HANDLES])

    @classmethod
    def poll(cls, context):
        return has_frame(context.object) and context.region_data is not None

    def invoke(self, context, event):
        self.held = Held(context.object, context.scene, self.handle)
        self.points = scene_corners(context.evaluated_depsgraph_get())
        self.seen_as = None
        self.snapped = None
        # (What is dragged is the frame, wherever its handle was taken.)
        pointer = Vector((event.mouse_region_x, event.mouse_region_y))
        at = view3d_utils.location_3d_to_region_2d(
            context.region, context.region_data, self.held.handle()
        )
        self.taken = at - pointer if at else Vector((0.0, 0.0))
        self.mark = bpy.types.SpaceView3D.draw_handler_add(
            self.draw_mark, (), "WINDOW", "POST_VIEW"
        )
        context.workspace.status_text_set("Drag to fit the frame · Ctrl: without snapping · Esc: cancel")
        context.window_manager.modal_handler_add(self)
        return {"RUNNING_MODAL"}

    def modal(self, context, event):
        context.area.tag_redraw()
        if event.type in {"MOUSEMOVE", "LEFT_CTRL", "RIGHT_CTRL"}:
            self.follow(context, event)
        elif event.type in {"ESC", "RIGHTMOUSE"}:
            self.held.let_go()
            self.end(context)
            return {"CANCELLED"}
        elif event.type == "LEFTMOUSE" and event.value == "RELEASE":
            self.follow(context, event)
            self.end(context)
            return {"FINISHED"}
        return {"RUNNING_MODAL"}

    def cancel(self, context):
        self.held.let_go()
        self.end(context)

    def follow(self, context, event):
        region, seen = context.region, context.region_data
        pointer = Vector((event.mouse_region_x, event.mouse_region_y)) + self.taken
        self.snapped = None if event.ctrl else self.under(region, seen, pointer, context)
        to = self.snapped
        if to is None:
            to = view3d_utils.region_2d_to_location_3d(region, seen, pointer, self.held.handle())
        self.held.pull(to)

    def under(self, region, seen, pointer, context):
        """The corner of what is modelled that is under the pointer, or None."""
        matrix = seen.perspective_matrix
        now = (region.width, region.height, *(v for row in matrix for v in row))
        if now != self.seen_as:
            self.places = on_screen(self.points, matrix, region.width, region.height)
            self.seen_as = now
        within = NEAR * context.preferences.system.ui_scale
        found = nearest(self.places, pointer, within)
        return None if found is None else Vector(self.points[found].tolist())

    def draw_mark(self):
        if self.snapped is None:
            return
        shader = gpu.shader.from_builtin("POINT_UNIFORM_COLOR")
        shader.bind()
        gpu.state.point_size_set(10.0)
        gpu.state.depth_test_set("NONE")
        shader.uniform_float("color", (*ORANGE, 1.0))
        batch_for_shader(shader, "POINTS", {"pos": [self.snapped]}).draw(shader)

    def end(self, context):
        bpy.types.SpaceView3D.draw_handler_remove(self.mark, "WINDOW")
        context.workspace.status_text_set(None)
        context.area.tag_redraw()


class DRIFT_GGT_frame(bpy.types.GizmoGroup):
    """The handles of the frame of the camera that is active."""

    bl_idname = "DRIFT_GGT_frame"
    bl_label = "Drift Frame"
    bl_space_type = "VIEW_3D"
    bl_region_type = "WINDOW"
    bl_options = {"3D", "PERSISTENT", "SHOW_MODAL_ALL"}

    @classmethod
    def poll(cls, context):
        thing = context.object
        return has_frame(thing) and thing.select_get() and context.mode == "OBJECT"

    def setup(self, context):
        self.handles = {}
        for name in HANDLES:
            g = self.gizmos.new("GIZMO_GT_move_3d")
            g.draw_style = "RING_2D"
            g.draw_options = {"FILL", "ALIGN_VIEW"}
            g.color, g.alpha = ORANGE, 0.8
            g.color_highlight, g.alpha_highlight = (1.0, 1.0, 1.0), 1.0
            g.scale_basis = 0.08
            g.target_set_operator(DRIFT_OT_drag_frame.bl_idname).handle = name
            self.handles[name] = g

    def draw_prepare(self, context):
        at = in_view(context.object, context)
        if at is None:
            return
        middle, right, up = sum(at, Vector()) / 4.0, (at[1] - at[0]) / 2.0, (at[3] - at[0]) / 2.0
        # Looked through, the camera has a border of Blender's own to drag, in the same place to begin
        # with: the handles are just outside.
        out = Vector((0.0, 0.0))
        if looked_through(context.object, context):
            pixels = AWAY * context.preferences.system.ui_scale
            out = Vector([across(context, middle, side, pixels) for side in (right, up)])
        for name, (x, y) in HANDLES.items():
            place = middle + right * (x * (1.0 + out.x)) + up * (y * (1.0 + out.y))
            self.handles[name].matrix_basis = Matrix.Translation(place)


def across(context, middle, side, pixels):
    """How much of ``side`` (from the middle) so many pixels are, or 0 where that isn't seen."""
    a, b = (
        view3d_utils.location_3d_to_region_2d(context.region, context.region_data, p)
        for p in (middle, middle + side)
    )
    long = (b - a).length if a and b else 0.0
    return pixels / long if long > 1.0 else 0.0


CLASSES = (DRIFT_OT_drag_frame, DRIFT_GGT_frame)
_drawn = None


def register():
    global _drawn
    if not bpy.app.background:
        _drawn = bpy.types.SpaceView3D.draw_handler_add(draw, (), "WINDOW", "POST_VIEW")


def unregister():
    global _drawn
    if _drawn is not None:
        bpy.types.SpaceView3D.draw_handler_remove(_drawn, "WINDOW")
        _drawn = None
