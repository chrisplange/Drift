# SPDX-License-Identifier: GPL-3.0-or-later
"""The model going back to Drift: a plan with what was built round it, written beside the drawing for
Drift to cut and look at (see ``obj`` for the file).

**What goes.** Everything in the plan's own collection and those in it, and in one other collection the
user chooses (a roof, the site, or one with every storey of the building in it). The plans of other
storeys are not the plan's own, even where their collections are in its collection. What isn't
rendered stays out: what has its camera icon off, and collections that are unticked. What is only
hidden in the 3D view goes, or a roof lifted off to look inside would be missing from the next
section. Lines without faces have nothing to cut, so a layer's lines and block symbols never go.

**As it renders.** With modifiers as they are in a render, and with instances as what they show, relative
to the plan's root: in the drawing's own coordinates, wherever the plan was put. For that Blender has to
work out things that are hidden, which it doesn't in the user's own view layer. They are put in a scene
of their own for the moment, which is gone again before anything else happens: no undo step sees it. It
is a copy of the plan's scene, as drivers go by what a scene has: one that doesn't find it there is
broken in the user's scene too, until the .blend is opened again.

**Without a plan.** A scene that has nothing of Drift's can be sent too (``send_scene``): all of it, or
one collection, as it stands in the world, to ``<name of the .blend>.drift-model.obj`` beside the .blend.
Drift draws views of that as of any model, keeps where the file is, and offers to draw them again when
it has changed.

**Cameras.** An orthographic camera can be sent as a view (Drift draws what it sees, as it frames it) and
can limit what is sent to what it may see: two ticks of its own, in its object's properties. A limit never
cuts an object: what reaches into any limiting camera's frame, between where it starts and stops seeing,
goes whole, and the rest not at all. A perspective camera is neither. The frame is the render's shape, or
the camera's own for Drift.

**While a camera moves** its view in Drift moves too, without the model being sent again: a plan that is sent
says where its cameras are now in a small file beside the model's (``Plan.drift-cameras``: the model
file's own lines of them), until the model is sent next, which has them. What a limiting camera lets
through is only worked out with the model: until then its view is of what went last.

**Names.** An object has its own. What a block copy, a door or a window shows has that of the copy, and
where that is a model of the user's, the object's in it too (``D01 Handle``), as each of them is cut by
itself in Drift. Things strewn by an object are one with that object's name and theirs.
"""

import contextlib
import os
import time
import traceback

import bpy
from mathutils import Matrix

from . import curves, obj, plan, source, storeys

# What a modifier has for the 3D view and, by itself, for renders; in every one, and by its type.
IN_VIEW_AND_RENDER = {
    "": ("show_viewport", "show_render"),
    "SUBSURF": ("levels", "render_levels"),
    "MULTIRES": ("levels", "render_levels"),
    "SCREW": ("steps", "render_steps"),
    "OCEAN": ("viewport_resolution", "resolution"),
}

# What each plan's last failure was, to say it once.
_said = {}

# The cameras' lines as Drift was last told of them, by plan; and the names of each scene's cameras.
_told, _cameras = {}, {}
# How long those names are gone by (seconds): a camera can come into a scene unseen.
LOOK_AGAIN = 1.0


class ModelError(ValueError):
    """Why there is no model to send."""


def path_of(root):
    """Where a plan's model goes: beside its link file, and so beside the drawing."""
    link = source.path_of(root)
    return os.path.join(os.path.dirname(link), plan.stem(link) + obj.EXTENSION)


def send(root):
    """Write a plan's model for Drift. Returns whether it changed. Raises OSError or ``ModelError``."""
    link = source.path_of(root)
    if not os.path.isfile(link):
        raise ModelError("{} isn't there: link the drawing in Drift".format(os.path.basename(link)))
    # (Changing the scenes under a render can crash it.)
    if bpy.app.is_job_running("RENDER"):
        raise ModelError("not while a render runs")
    scene = source.scene_of(root, bpy.context.scene)
    text = with_cameras(
        plan.stem(link) + ".drift", shapes(root), scene, root, storeys.scale_of(root)
    )
    changed = obj.save(path_of(root), text)
    stop_telling(root)
    _told[root[plan.PLAN]] = obj.cameras_in(path_of(root))
    return changed


def moved_path(root):
    """Where a plan says that its cameras have moved."""
    return path_of(root)[: -len(obj.EXTENSION)] + obj.MOVED


def tell_moved(root):
    """Tell Drift where the cameras are, if that isn't as it was told last. Only of a plan that is
    sent, and was. Returns whether it was told. Raises OSError."""
    key = root[plan.PLAN]
    if not root.drift_plan_settings.send_model:
        if _told.pop(key, None) is not None:
            stop_telling(root)
        return False
    if key not in _told:
        try:
            _told[key] = last_told(root)
        except FileNotFoundError:
            return False
    scene = source.scene_of(root, bpy.context.scene)
    views, _ = cameras_of(scene, root, storeys.scale_of(root), cameras_in(scene))
    now = obj.camera_lines(views)
    if now == _told[key]:
        return False
    obj.put(moved_path(root), obj.MOVED_HEAD + "".join(now))
    _told[key] = now
    return True


def last_told(root):
    """The cameras' lines as Drift has them: of the file that says they moved, if that is there and no
    older than the model's (the .blend may have been closed since without being saved). Raises OSError."""
    sent = os.stat(path_of(root)).st_mtime_ns
    try:
        if os.stat(moved_path(root)).st_mtime_ns >= sent:
            return obj.cameras_in(moved_path(root))
    except FileNotFoundError:
        pass
    return obj.cameras_in(path_of(root))


def stop_telling(root):
    try:
        os.remove(moved_path(root))
    except OSError:
        pass  # (There is none, most often; and Drift passes over one older than the model.)


def is_told(root):
    """Whether Drift is told of this plan's cameras as they move."""
    return root[plan.PLAN] in _told


def cameras_in(scene):
    """The scene's cameras without a lens. (Looked for among all it has only now and then, and when
    something came or went: this is asked ten times a second, and by each drawing of a 3D view.)"""
    if not any(c.type == "ORTHO" for c in bpy.data.cameras):
        return []
    have = (len(bpy.data.objects), len(bpy.data.cameras))
    known = _cameras.get(scene.name)
    if known is not None and known[0] == have and time.monotonic() - known[1] < LOOK_AGAIN:
        there = [scene.objects.get(name) for name in known[2]]
        if None not in there:
            return [thing for thing in there if is_ortho(thing)]
    there = [thing for thing in scene.objects if thing.type == "CAMERA"]
    _cameras[scene.name] = (have, time.monotonic(), [thing.name for thing in there])
    return [thing for thing in there if is_ortho(thing)]


def is_ortho(thing):
    """Whether an object is a camera Drift can have as a view: an orthographic one."""
    return thing is not None and thing.type == "CAMERA" and thing.data.type == "ORTHO"


def has_view(scene):
    """Whether a camera of a scene is sent as a view."""
    return any(is_ortho(thing) and thing.drift_camera.view for thing in cameras_in(scene))


def cameras_of(scene, root, scale, cameras=None):
    """The orthographic cameras of a scene that are ticked for Drift, as :mod:`obj` has them, from where
    ``root`` stands (or as they stand in the world): ``(those sent as views, those that limit)``. One
    that is rendered or not goes all the same: it is asked for by its own ticks. (They are as the
    user's own scene last had them: working that out afresh here would be in its way.)"""
    try:
        home = root.matrix_world.inverted() if root else Matrix.Identity(4)
    except ValueError:
        return [], []
    views, limits = [], []
    if cameras is None:
        cameras = [thing for thing in scene.objects if is_ortho(thing)]
    for thing in sorted(cameras, key=lambda o: o.name):
        ticks = thing.drift_camera
        if not (ticks.view or ticks.limit):
            continue
        camera = camera_of(thing, scene, home, scale)
        if camera is None:
            continue
        if ticks.view:
            views.append(camera)
        if ticks.limit:
            limits.append(camera)
    return views, limits


def camera_of(thing, scene, home, scale):
    """One camera as :mod:`obj` has them, or None for one scaled to nothing."""
    m = home @ thing.matrix_world
    axes = [m.col[i].xyz for i in range(3)]
    sizes = [axis.length for axis in axes]
    if min(sizes) < 1e-9:
        return None
    right, up, toward = (axis / size for axis, size in zip(axes, sizes))
    # The frame as the camera has it, in its own space: its size, the render's shape and the shift.
    frame = thing.data.view_frame(scene=scene)
    xs, ys = [c.x for c in frame], [c.y for c in frame]
    middle = axes[0] * ((min(xs) + max(xs)) / 2.0) + axes[1] * ((min(ys) + max(ys)) / 2.0)
    wide, high = (max(xs) - min(xs)) * sizes[0], (max(ys) - min(ys)) * sizes[1]
    ticks = thing.drift_camera
    if ticks.own_frame:
        wide, high = ticks.width, ticks.height
        middle += right * ticks.shift[0] + up * ticks.shift[1]
    return {
        "name": thing.name,
        "at": tuple((m.translation + middle) * scale),
        "right": tuple(right),
        "up": tuple(up),
        "toward": tuple(toward),
        "width": wide * scale,
        "height": high * scale,
        "near": thing.data.clip_start * sizes[2] * scale,
        "far": thing.data.clip_end * sizes[2] * scale,
    }


def with_cameras(source_name, shapes, scene, root, scale):
    """The file's text of ``shapes``, as the scene's cameras have it: only what the limiting ones may
    see, and with a line for each that is a view. Raises ``ModelError`` if that leaves nothing."""
    views, limits = cameras_of(scene, root, scale)
    seen = obj.limited(shapes, limits)
    text = obj.write(source_name, seen, views)
    if not text:
        if shapes and limits:
            raise ModelError(
                "nothing is in sight of {}, which limits what is sent".format(
                    " or ".join(c["name"] for c in limits)
                )
            )
        raise ModelError("nothing with faces to send")
    return text


def scene_path(scene):
    """Where a scene's model goes: beside the .blend, by its name. Raises ``ModelError`` while there is
    no such place, or it is a plan's own."""
    blend = bpy.data.filepath
    if not blend:
        raise ModelError("save the .blend first: the model goes beside it")
    path = os.path.splitext(blend)[0] + obj.EXTENSION
    for root in source.local(plan.roots()):
        if os.path.normcase(path_of(root)) == os.path.normcase(path):
            raise ModelError(
                "{} is where the plan {} sends its model: send that, with the rest in With".format(
                    os.path.basename(path), root.name
                )
            )
    return path


def send_scene(scene):
    """Write a scene's model for Drift: what is in the collection chosen for it, or all of it. Returns
    whether it changed. Raises OSError or ``ModelError``."""
    path = scene_path(scene)
    if bpy.app.is_job_running("RENDER"):
        raise ModelError("not while a render runs")
    top = scene.drift_send.collection or scene.collection
    chosen = things_in(scene, [(top, None)])
    scale = source.unit_scale(scene)
    shapes = shapes_of(scene, chosen, None, scale)
    text = with_cameras(os.path.basename(bpy.data.filepath), shapes, scene, None, scale)
    return obj.save(path, text)


def send_all():
    """The .blend was saved: write the models of the plans and scenes that ask for it. Returns what to
    say, if anything. Never raises: the .blend is saved, whatever becomes of these."""
    said = []
    for root in plan.roots():
        if root.drift_plan_settings.send_model:
            text = try_to_send(root)[1]
            if text:
                said.append(text)
    for scene in source.local(bpy.data.scenes):
        if scene.drift_send.on:
            text = try_to_send_scene(scene)[1]
            if text:
                said.append(text)
    return ", ".join(said)


def tried(key, name, send):
    """``send()``, and what to say of it: ``(whether it is there now, text)``. A failure that has been
    said has no text."""
    try:
        changed, wrong = send(), None
    except (OSError, ModelError) as e:
        changed, wrong = False, getattr(e, "strerror", None) or str(e)
    except Exception as e:  # A fault in the add-on.
        traceback.print_exc()
        changed, wrong = False, str(e)
    before = _said.pop(key, None)
    if wrong:
        _said[key] = wrong
        return False, "" if wrong == before else "{}'s model wasn't sent: {}".format(name, wrong)
    if changed:
        return True, "Sent {}'s model to Drift".format(name)
    return True, "Drift has {}'s model as it is".format(name) if before else ""


def try_to_send(root):
    """:func:`send`, and what to say of it: see :func:`tried`."""
    return tried(root[plan.PLAN], root.name, lambda: send(root))


def try_to_send_scene(scene):
    """:func:`send_scene`, and what to say of it: see :func:`tried`."""
    return tried(scene_key(scene), scene.name, lambda: send_scene(scene))


def scene_key(scene):
    return "scene " + scene.name


def unsent(root, wrong=None):
    return "{}'s model wasn't sent: {}".format(root.name, wrong or _said.get(root[plan.PLAN], ""))


def up_to_date(root):
    return "Drift has {}'s model as it is".format(root.name)


def scene_unsent(scene):
    return "{}'s model wasn't sent: {}".format(scene.name, _said.get(scene_key(scene), ""))


def forget():
    """Another .blend was opened."""
    for known in (_said, _told, _cameras):
        known.clear()


def is_library(collection):
    """Whether it has a plan's symbols, which show only as copies."""
    return plan.PLAN in collection and collection.get(plan.PART) in ("blocks", "openings")


def things(root):
    """The objects of a plan that go, by what the module says."""
    scene = source.scene_of(root, bpy.context.scene)
    homes = plan.of_plan(bpy.data.collections, root[plan.PLAN]).get("home", [])
    tops = [(c, root[plan.PLAN]) for c in homes[:1]] + [(root.drift_plan_settings.around, None)]
    return things_in(scene, tops)


def things_in(scene, tops):
    """The objects that go of each of ``tops``: a collection, and the plan that it is the own one of,
    or None."""
    out = {}

    def add(at, own):
        # (A layer collection, which knows whether it is ticked, or just the collection.)
        collection = getattr(at, "collection", at)
        for thing in collection.objects:
            # A profile lies flat somewhere for others to sweep, unless it is turned.
            if not thing.hide_render and not (curves.is_profile(thing) and not thing.modifiers):
                out[thing] = True
        for child in at.children:
            below = getattr(child, "collection", child)
            if getattr(child, "exclude", False) or below.hide_render or is_library(below):
                continue
            if own and below.get(plan.PART) == "home" and below.get(plan.PLAN) != own:
                continue
            add(child, own)

    for top, own in tops:
        if top is None:
            continue
        # Chosen, it goes even if it is unticked itself: which of those in it were isn't told then.
        for at in ticked(scene, top) or [top]:
            add(at, own)
    return list(out)


def ticked(scene, collection):
    """Where a collection is in a scene's view layers, if it isn't unticked there."""
    found = []

    def find(at):
        if at.collection == collection and not at.exclude:
            found.append(at)
        for child in at.children:
            find(child)

    for layer in scene.view_layers:
        find(layer.layer_collection)
    return found


class Instanced:
    """What the collections shown as instances have in them, and what of it is rendered."""

    def __init__(self):
        self.of = {}

    def look(self, collection):
        """``(every object in it, those that are rendered)``, through the instances in it too."""
        if collection in self.of:
            return self.of[collection]
        every, shown = self.of[collection] = set(), set()

        def add(at, on):
            on = on and not at.hide_render
            for thing in at.objects:
                every.add(thing)
                if on and not thing.hide_render:
                    shown.add(thing)
                inner = shown_by(thing)
                if inner is not None:
                    there, seen = self.look(inner)
                    every.update(there)
                    if thing in shown:
                        shown.update(seen)
            for child in at.children:
                add(child, on)

        add(collection, True)
        return every, shown

    def left_out(self, top, thing):
        """Whether ``thing``, in what ``top`` shows, isn't rendered there. (What nodes strew is, whatever
        its own icons say.)"""
        collection = shown_by(top)
        if collection is None:
            return False
        every, shown = self.look(collection)
        return thing in every and thing not in shown


def shown_by(thing):
    """The collection an object shows an instance of, or None."""
    return thing.instance_collection if thing.instance_type == "COLLECTION" else None


@contextlib.contextmanager
def scene_of_their_own(like, objects):
    """A depsgraph with these objects in it, hidden in the 3D view or not, as the scene ``like`` renders
    them."""
    before = []

    def put(x, name, value):
        was = getattr(x, name)
        if was != value:
            before.append((x, name, was))
            setattr(x, name, value)

    scene = like.copy()
    try:
        inside = scene.collection
        for x in list(inside.children):
            inside.children.unlink(x)
        for x in list(inside.objects):
            inside.objects.unlink(x)
        inside.hide_viewport = False
        scene.background_set = None
        scene.render.simplify_subdivision = scene.render.simplify_subdivision_render
        layer = scene.view_layers.get(bpy.context.view_layer.name) or scene.view_layers[0]
        # (Emptied first, or what is hidden with the eye there would be here.)
        layer.update()
        for x in with_their_models(objects):
            put(x, "hide_viewport", False)
        for x in objects:
            inside.objects.link(x)
        # Those of what cuts one of them or is strewn by it, too: Blender only looks at that once the
        # modifier is on, and then lists what it is made of, not the object.
        seen, new = set(), True
        while new:
            layer.update()
            there = {x.original for x in layer.depsgraph.ids}
            new = [x for x in bpy.data.objects if x.data in there and x not in seen]
            seen.update(new)
            for x in new:
                for modifier in x.modifiers:
                    for kind in ("", modifier.type):
                        if kind in IN_VIEW_AND_RENDER:
                            shown, rendered = IN_VIEW_AND_RENDER[kind]
                            put(modifier, shown, getattr(modifier, rendered))
        yield layer.depsgraph
    finally:
        bpy.data.scenes.remove(scene)
        for x, name, was in reversed(before):
            setattr(x, name, was)


def with_their_models(objects):
    """The objects, and all the objects and collections that they show."""
    out, left = {}, list(objects)
    while left:
        x = left.pop()
        if x in out:
            continue
        out[x] = True
        if isinstance(x, bpy.types.Collection):
            left += [*x.objects, *x.children]
        elif shown_by(x) is not None:
            left.append(x.instance_collection)
    return list(out)


def shapes(root):
    """What goes, for :func:`obj.write`: the pieces of each object by its name, and the libraries it is from."""
    scene = source.scene_of(root, bpy.context.scene)
    return shapes_of(scene, things(root), root, storeys.scale_of(root))


def shapes_of(scene, chosen, root, scale):
    """The same of the objects ``chosen``: from where ``root`` stands, or as they stand in the world."""
    meshes, out = {}, {}
    with scene_of_their_own(scene, list(dict.fromkeys(([root] if root else []) + chosen))) as dg:
        try:
            home = root.evaluated_get(dg).matrix_world.inverted() if root else Matrix.Identity(4)
        except ValueError:
            raise ModelError("the plan is scaled to nothing") from None
        chosen = set(chosen)
        see_that_drift_takes(dg, chosen)
        for i, thing, what, top in rendered(dg, chosen):
            key = key_of(thing)
            if key not in meshes:
                meshes[key] = mesh_of(thing)
            if meshes[key] is None:
                continue
            vertices, faces, materials = meshes[key]
            m = home @ i.matrix_world
            if m.determinant() < 0.0:
                faces = obj.turned(faces)
            (a, b, c, d), (e, f, g, h), (j, k, n, o) = (
                [x * scale for x in row] for row in m[:3]
            )
            vertices = [
                (a * x + b * y + c * z + d, e * x + f * y + g * z + h, j * x + k * y + n * z + o)
                for x, y, z in vertices
            ]
            # (The simple door in an opening is the opening's.)
            its_own = what == top or str(what.get(plan.PART, "")).startswith("drawn ")
            libraries = [x.library.filepath if x.library else "" for x in (top, what)]
            # (What a plan made is Drift's own: it has lines for that already.)
            drifts = "drift" if plan.PLAN in top else ""
            name = (top.name, "" if its_own else what.name, *libraries, drifts)
            out.setdefault(name, []).append((vertices, faces, materials))
    return out


def rendered(dg, chosen):
    """Each thing that is rendered of the objects ``chosen``, or of what they show: ``(its instance, the
    evaluated object, its own object, the one of the chosen it is of)``. Each is only good until the next
    one is asked for."""
    instanced = Instanced()
    for i in dg.object_instances:
        thing = i.object
        what = thing.original
        top = i.parent.original if i.is_instance else what
        if thing.data is None or top not in chosen:
            continue
        if not (i.is_instance and instanced.left_out(top, what)):
            yield i, thing, what, top


def key_of(thing):
    """What tells an evaluated object's shape from others: nodes can give one object several."""
    return thing.original, thing.type, thing.data.as_pointer()


def see_that_drift_takes(dg, chosen):
    """Raise ``ModelError`` if the model has more triangles than Drift reads, and say what most of them
    are in: before they are worked out and written, which takes a while."""
    counts, total, most = {}, 0, {}
    for _, thing, what, _ in rendered(dg, chosen):
        key = key_of(thing)
        if key not in counts:
            with as_mesh(thing) as mesh:
                counts[key] = len(mesh.loops) - 2 * len(mesh.polygons) if mesh else 0
        total += counts[key]
        # (Copies that share their mesh together.)
        of = most.setdefault(what.data or what, [0, 0, what.name])
        of[0] += counts[key]
        of[1] += 1
    if total <= obj.MOST:
        return
    n, times, name = max(most.values(), key=lambda of: of[0])
    raise ModelError(
        "it has {:,} triangles, and Drift takes {:,} at most. {:,} are in {}{}".format(
            total, obj.MOST, n, name, " and its {:,} copies".format(times - 1) if times > 1 else ""
        )
    )


@contextlib.contextmanager
def as_mesh(thing):
    """An evaluated object as a mesh, for as long as this lasts, or None if it has no faces."""
    try:
        mesh = thing.to_mesh()
    except RuntimeError:
        # A light, a camera, hair…
        yield None
        return
    try:
        yield mesh if mesh is not None and mesh.polygons else None
    finally:
        thing.to_mesh_clear()


def mesh_of(thing):
    """An evaluated object's vertices, faces and each face's material, or None if it has no faces."""
    with as_mesh(thing) as mesh:
        if mesh is None:
            return None
        slots = [s.material for s in thing.material_slots] or list(mesh.materials)
        slots = [m.name if m is not None else None for m in slots] or [None]
        vertices = [tuple(v.co) for v in mesh.vertices]
        faces = obj.outward(vertices, [tuple(p.vertices) for p in mesh.polygons])
        # (A face in a slot there isn't shows the last.)
        materials = [slots[min(p.material_index, len(slots) - 1)] for p in mesh.polygons]
        return vertices, faces, materials
