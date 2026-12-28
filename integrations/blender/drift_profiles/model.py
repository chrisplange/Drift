# SPDX-License-Identifier: GPL-3.0-or-later
"""The model going back to Drift: a plan with what was built round it, written beside the drawing for
Drift to cut and look at (see ``obj`` for the file).

**What goes.** Everything in the plan's own collection and those in it, and in one other collection the
user chooses (a roof, the site, or one with every storey of the building in it). The plans of other
storeys are not the plan's own, even where their collections are in its collection. What isn't
rendered stays out: what has its camera icon off, and collections that are unticked. What is only
hidden in the 3D view goes, or a roof lifted off to look inside would be missing from the next
section. Lines without faces have nothing to cut, so a layer's lines and block symbols never go.

**As it shows.** With modifiers, and with instances as what they show, relative to the plan's root:
in the drawing's own coordinates, wherever the plan was put. For that Blender has to work out things that
are hidden, which it doesn't in the user's own view layer. They are put in a scene of their own for the
moment, which is gone again before anything else happens: no undo step sees it.

**Names.** An object has its own. What a block copy, a door or a window shows has that of the copy, and
where that is a model of the user's, the object's in it too (``D01 Handle``), as each of them is cut by
itself in Drift. Things strewn by an object are one with that object's name and theirs.
"""

import contextlib
import os
import traceback

import bpy

from . import curves, obj, plan, source, storeys

# What each plan's last failure was, to say it once.
_said = {}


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
    text = obj.write(plan.stem(link) + ".drift", shapes(root))
    if not text:
        raise ModelError("nothing with faces to send")
    return obj.save(path_of(root), text)


def send_all():
    """The .blend was saved: write the models of the plans that ask for it. Returns what to say, if
    anything. Never raises: the .blend is saved, whatever becomes of these."""
    said = []
    for root in plan.roots():
        if root.drift_plan_settings.send_model:
            text = try_to_send(root)[1]
            if text:
                said.append(text)
    return ", ".join(said)


def try_to_send(root):
    """:func:`send`, and what to say of it: ``(whether it is there now, text)``. A failure that has been
    said has no text."""
    try:
        changed, wrong = send(root), None
    except (OSError, ModelError) as e:
        changed, wrong = False, getattr(e, "strerror", None) or str(e)
    except Exception as e:  # A fault in the add-on.
        traceback.print_exc()
        changed, wrong = False, str(e)
    before = _said.pop(root[plan.PLAN], None)
    if wrong:
        _said[root[plan.PLAN]] = wrong
        return False, "" if wrong == before else unsent(root, wrong)
    if changed:
        return True, "Sent {}'s model to Drift".format(root.name)
    return True, up_to_date(root) if before else ""


def unsent(root, wrong=None):
    return "{}'s model wasn't sent: {}".format(root.name, wrong or _said.get(root[plan.PLAN], ""))


def up_to_date(root):
    return "Drift has {}'s model as it is".format(root.name)


def forget():
    """Another .blend was opened."""
    _said.clear()


def is_library(collection):
    """Whether it has a plan's symbols, which show only as copies."""
    return plan.PLAN in collection and collection.get(plan.PART) in ("blocks", "openings")


def things(root):
    """The objects that go, by what the module says."""
    scene = source.scene_of(root, bpy.context.scene)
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
            if own and below.get(plan.PART) == "home" and below.get(plan.PLAN) != root[plan.PLAN]:
                continue
            add(child, own)

    homes = plan.of_plan(bpy.data.collections, root[plan.PLAN]).get("home", [])
    for top, own in [(c, True) for c in homes[:1]] + [(root.drift_plan_settings.around, False)]:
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
def scene_of_their_own(objects, frame):
    """A depsgraph with these objects in it, hidden in the 3D view or not."""
    hidden = [x for x in with_their_models(objects) if x.hide_viewport]
    scene = bpy.data.scenes.new("Drift model")
    try:
        scene.frame_current = frame
        for x in hidden:
            x.hide_viewport = False
        for x in objects:
            scene.collection.objects.link(x)
        layer = scene.view_layers[0]
        layer.update()
        yield layer.depsgraph
    finally:
        bpy.data.scenes.remove(scene)
        for x in hidden:
            x.hide_viewport = True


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
    chosen = things(root)
    scale = storeys.scale_of(root)
    instanced, meshes, out = Instanced(), {}, {}
    frame = source.scene_of(root, bpy.context.scene).frame_current
    with scene_of_their_own(list(dict.fromkeys([root] + chosen)), frame) as dg:
        chosen = set(chosen)
        try:
            home = root.evaluated_get(dg).matrix_world.inverted()
        except ValueError:
            raise ModelError("the plan is scaled to nothing") from None
        # (Each is only good until the next one is asked for.)
        for i in dg.object_instances:
            thing = i.object
            what = thing.original
            top = i.parent.original if i.is_instance else what
            if top not in chosen or (i.is_instance and instanced.left_out(top, what)):
                continue
            key = (what, thing.type, thing.data.as_pointer()) if thing.data is not None else None
            if key is None:
                continue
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
            name = (top.name, "" if its_own else what.name, *libraries)
            out.setdefault(name, []).append((vertices, faces, materials))
    return out


def mesh_of(thing):
    """An evaluated object's vertices, faces and each face's material, or None if it has no faces."""
    try:
        mesh = thing.to_mesh()
    except RuntimeError:
        # A light, a camera, hair…
        return None
    try:
        if mesh is None or not mesh.polygons:
            return None
        slots = [s.material for s in thing.material_slots] or list(mesh.materials)
        slots = [m.name if m is not None else None for m in slots] or [None]
        vertices = [tuple(v.co) for v in mesh.vertices]
        faces = obj.outward(vertices, [tuple(p.vertices) for p in mesh.polygons])
        # (A face in a slot there isn't shows the last.)
        materials = [slots[min(p.material_index, len(slots) - 1)] for p in mesh.polygons]
        return vertices, faces, materials
    finally:
        thing.to_mesh_clear()
