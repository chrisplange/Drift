# SPDX-License-Identifier: GPL-3.0-or-later
"""A whole drawing in the scene, from its link file, and kept in step with it.

A plan is an empty named after the drawing (its root) and a collection of the same name with
one for each of Drift's layers. In those, moving with the root:

- a layer's curves, as one mesh of edges (a Blender curve this size takes minutes to change);
- the block copies, as instances of a collection for the block (and for its type). Those
  collections are in ``<plan> blocks``, left out of the view. Giving one a model (another
  collection) shows that in place of the symbol, on every copy;
- each run of joined walls, as a solid with its openings cut (see ``materials`` for its slots);
- what is in each door and window, simple or a model of the user's (see ``openings``);
- a floor for each room, one under each doorway, and ceilings if they are wanted (see ``rooms``).

Everything goes by Drift's ids, so an update changes what is there in place and only what has
changed. Names, materials, modifiers and what is added in Blender stay. What is deleted in Drift
is hidden, not deleted, so undoing that in Drift brings it back as it was. What is deleted here
stays deleted until Reload All, and what is duplicated here is the user's own: it doesn't follow.

How high walls and sills are goes by what was set here, first for the run of walls or the window and
then for the plan; else by the file, first for the wall or the opening and then for the drawing; else
it is a usual height. The fields here always have the height there is, set here (``own_height``,
``own_sill``) or not.

**Blender's undo.** Updates come from a timer, outside any undo step. Changing the values of what is
there (where it is, its shape, its properties) is fine: after an undo it is looked over and put
right. Making something isn't, and nor is having what is there refer to something else (what is in a
collection, what an instance shows, what is in a material slot). Undo leaves alone what didn't
change between two steps, so with no step of its own the reference stays when what it is to has
gone, and Blender crashes. So whoever calls :func:`reload` from a timer pushes a step when
:data:`made` has gone up (see ``Update.may_make`` and ``Update.may_refer``), and neither is done again
once the user undoes it, until its file changes: each Ctrl+Z would only take back the step
that did it again.
"""

import contextlib
import functools
import json
import math
import os
import traceback
import uuid

import bpy
from mathutils.geometry import tessellate_polygon

from . import convert, materials, openings, rooms, solids, source, storeys
from .source import MISSING, MTIME, SHAPE, SOURCE

# Custom properties. Which plan it belongs to, on everything of a plan's.
PLAN = "drift_plan"
# What it is there, on each object and collection: "root", "lines l0", "copy i4",
# "walls", "home", "layer l0", "floor h2", "ceiling h2", "doorway o3", "opening o3", "floors",
# "ceilings", "openings", "blocks", "symbol b2/3" (a type), "symbol b2/own i4" (the values of that
# copy's own, by the copy: Drift numbers them anew at each change), "symbol door.single" and
# "symbol o3" (what is in an opening). On materials: "material l0" (a layer's) and
# "material fill 5a5a5a" (a wall fill's, by its color).
PART = "drift_part"
# The name it was given here, and the one Drift has for it.
NAME = "drift_name"
WANTED = "drift_wanted"
# A copy: where Drift had it, and the symbol it shows.
PLACE = "drift_place"
SYMBOL = "drift_symbol"
# How high off the floor an opening's sill put what is in it.
LIFT = "drift_lift"
# A symbol: the one a copy's own values change. An opening's: its type's, and a type's its family's.
BASE = "drift_base"
# Walls: which, and the record they were raised from.
WALLS = "drift_walls"
RECORD = "drift_record"
# What is by an opening: the wall and rooms it is of, to stay as it is while they can't be made.
OF = "drift_of"
# A layer's collection: whether Drift shows it, and an object's: Drift's layer.
VISIBLE = "drift_visible"
LAYER = "drift_layer"
# The scene's unit scale the plan was last loaded at.
SCALE = "drift_unit_scale"
# The root: how high the drawing says its walls are, in metres (0 where it doesn't).
SAID = "drift_wall_height"
# The root: how many section and elevation marks the drawing has, and whether Drift draws views at
# them from a model (it says so when it opens the plan here).
MARKS = "drift_marks"
MODEL_WANTED = "drift_model_wanted"
# The root: the level it was put at, as a storey of a building.
LEVEL = "drift_level"
# The root: the building it is in, as last looked at, and the one it was in before, with its number
# there: what is renamed on one storey after another is still one building.
BUILDING = "drift_building"
CAME_FROM = "drift_came_from"
# The root: what the file had when last loaded (what isn't here any more was deleted here), and
# the sills windows were given, by opening, through whatever becomes of their walls.
KNOWN = "drift_known"
SILLS = "drift_sills"
# The home collection: the file, to find the plan by if its root is deleted.
HOME = "drift_home"
# How an object was hidden before it was hidden for being gone.
HIDDEN = "drift_hidden"

OURS = (
    PLAN, PART, NAME, WANTED, PLACE, SYMBOL, LIFT, BASE, WALLS, RECORD, OF, VISIBLE, LAYER, SCALE,
    SAID, MARKS, MODEL_WANTED, LEVEL, BUILDING, CAME_FROM, KNOWN, SILLS, HOME, HIDDEN, MISSING, MTIME, SOURCE, source.RELATIVE, materials.COLOR,
    materials.LOOK,
)

#: How many objects, meshes, collections and materials updates have made, and how often they had
#: what was there refer to something else.
made = 0

# What each plan was last brought up to date with (its file's modification time), in this session
# and out of undo's reach; the same for one that couldn't have everything made yet; and the plans
# to look over because of an undo, or walls that were open for editing.
_applied = {}
_partial = {}
_again = set()
# The materials each plan has that weren't saved, while the .blend is: see before_save.
_unsaved = {}

#: Usual sizes, in metres, for walls and windows neither Drift nor anyone here says the height of.
WALL_HEIGHT = 2.4
SILL_HEIGHT = 0.9


_quiet = False


@contextlib.contextmanager
def quietly():
    """Settings changed inside this don't raise their walls again."""
    global _quiet
    was, _quiet = _quiet, True
    try:
        yield
    finally:
        _quiet = was


def after_undo():
    """Blender undid or redid something: every plan is to be looked over."""
    _again.update(r[PLAN] for r in roots())


def forget():
    """Another .blend was opened."""
    _applied.clear()
    _partial.clear()
    _again.clear()


def is_root(obj):
    return obj is not None and source.is_local(obj) and SOURCE in obj and obj.get(PART) == "root"


def roots(objects=None):
    """The roots of the plans ``objects`` belong to (all of the file's, by default)."""
    if objects is None:
        return [o for o in bpy.data.objects if is_root(o)]
    plans = {o.get(PLAN) for o in objects if PLAN in o}
    return [r for r in roots() if r[PLAN] in plans]


def root_of(obj):
    """The root of the plan an object belongs to, or None."""
    if obj is None or PLAN not in obj:
        return None
    return next(iter(roots([obj])), None)


def is_walls(obj):
    return obj is not None and obj.type == "MESH" and obj.get(PART) == "walls"


def is_copy(obj):
    return obj is not None and str(obj.get(PART, "")).startswith("copy ")


def of_plan(ids, plan):
    """The objects, collections or materials of a plan, by what they are. All its walls are "walls"."""
    out = {}
    for x in source.local(ids):
        if x.get(PLAN) == plan and PART in x:
            out.setdefault(x[PART], []).append(x)
    return out


def disown(x):
    """Leave an object or collection to the user: it doesn't follow any more."""
    for key in OURS:
        if key in x:
            del x[key]


def disown_duplicates():
    """What was duplicated in Blender has everything its original says of itself. Only the
    first made goes on following; the others are the user's."""
    for ids in (bpy.data.objects, bpy.data.collections, bpy.data.materials):
        first = {}
        # (One that is showing before one hidden for being gone.)
        for x in sorted(source.local(ids), key=lambda x: (bool(x.get(MISSING)), x.session_uid)):
            if PLAN not in x or PART not in x:
                continue
            key = (x[PLAN], x[PART], x.get(WALLS))
            if first.setdefault(key, x) != x:
                disown(x)


def tag(x, plan, part):
    x[PLAN], x[PART], x[NAME] = plan, part, x.name


def rename(x, name):
    """Follow a name from Drift, unless it was renamed here."""
    if x.get(NAME) == x.name and WANTED in x and x[WANTED] != name:
        x.name = name
        # (Which Blender may number or cut short.)
        x[NAME] = x.name
    x[WANTED] = name


def stem(path):
    name = os.path.basename(path)
    end = convert.LINK_EXTENSION
    return name[: -len(end)] if name.endswith(end) else os.path.splitext(name)[0]


def import_plan(context, path):
    """Bring in the drawing whose link file is at ``path``. If its plan is here already, that
    is brought up to date, with what was deleted here. Returns its root. Raises OSError or
    ``ProfileError``."""
    path = os.path.normpath(os.path.abspath(path))
    stamp = source.mtime(path)
    data = convert.read_link(path)
    disown_duplicates()
    root = next((r for r in roots() if source.path_of(r) == path), None)
    if root is None:
        root = new_root(context.scene, path)
    if busy(root):
        raise convert.ProfileError("{} is open for editing: leave that first".format(root.name))
    update(root, data, context.scene, always=True)
    applied(root, stamp)
    return root


def new_root(scene, path):
    """A root for the drawing at ``path``: for a plan that is new, or whose root was deleted."""
    name = stem(path)
    planned = {r[PLAN] for r in roots()}
    home = next(
        (
            c
            for c in source.local(bpy.data.collections)
            if c.get(HOME) == path and c.get(PLAN) not in planned
        ),
        None,
    )
    if home is None:
        home = bpy.data.collections.new(name)
        tag(home, uuid.uuid4().hex, "home")
        scene.collection.children.link(home)
    plan = home[PLAN]
    root = bpy.data.objects.new(name, None)
    root.empty_display_type = "PLAIN_AXES"
    tag(root, plan, "root")
    source.set_path(root, path)
    home.objects.link(root)
    scale = source.unit_scale(source.scene_of(root, scene))
    root[SCALE] = scale
    root[SAID] = 0.0
    show_heights(root)
    for part, objects in of_plan(bpy.data.objects, plan).items():
        for obj in objects:
            if part != "root" and not part.startswith("drawn ") and obj.parent is None:
                obj.parent = root
    return root


def busy(root):
    """Whether any of a plan is open for editing."""
    return any(o.get(PLAN) == root[PLAN] and source.edited(o) for o in bpy.data.objects)


def applied(root, stamp):
    root[MTIME] = stamp
    root[MISSING] = False
    _applied[root[PLAN]] = stamp
    _partial.pop(root[PLAN], None)


def reload(found, scene, always=False, make=True):
    """Bring plans (their roots) up to date with their files. Without ``make``, only what is
    there is changed: the rest is made at the next chance. Returns ``(updated, missing,
    errors)``, as ``curves.reload`` does."""
    updated, missing, errors = [], [], []
    if found:
        disown_duplicates()
        # (One of them may have been a duplicate.)
        found = [r for r in found if is_root(r)]
    for root in found:
        plan, name = root[PLAN], root.name
        if busy(root):
            errors.append("{} is open for editing: leave that first".format(name))
            continue
        _again.discard(plan)
        path = source.path_of(root)
        stamp = source.mtime(path)
        # Loaded already, and undone here (or only to be looked over).
        undone = not always and _applied.get(plan) == stamp
        try:
            data = convert.read_link(path)
        except FileNotFoundError:
            # The link was stopped in Drift: what is here stays as it is.
            raise_all(root)
            applied(root, stamp)
            root[MISSING] = True
            missing.append(root)
            continue
        except (OSError, convert.ProfileError) as e:
            source.failed(path, [root], stamp, e)
            if not isinstance(e, OSError):
                _applied[plan] = stamp
            errors.append("{}: {}".format(os.path.basename(path), e))
            continue
        try:
            left = update(root, data, scene, always, make and not undone)
        except Exception as e:
            # A fault in the add-on: said once, and everything else goes on following.
            traceback.print_exc()
            applied(root, stamp)
            errors.append("{} could not be updated: {}".format(name, e))
            continue
        if undone:
            if left:
                errors.append("{} was undone here: Reload All brings it back".format(name))
        elif left:
            _partial[plan] = stamp
        else:
            applied(root, stamp)
            updated.append(root)
    return updated, missing, errors


def changed(scene, make=True):
    """The roots of the plans to be brought up to date: their files have changed, or something
    here has been undone. (Not those with a part open for editing, which wait.)"""
    found = source.followed(roots(), scene)
    out = [r for r in found if r[PLAN] in _again]
    for root in source.changed([r for r in found if r not in out]):
        stamp = source.mtime(source.path_of(root))
        if _applied.get(root[PLAN]) != stamp and (make or _partial.get(root[PLAN]) != stamp):
            out.append(root)
    return [r for r in out if not busy(r)]


class Update:
    """One plan being brought up to date."""

    def __init__(self, root, data, scene, always, make):
        self.root, self.data, self.always, self.make = root, data, always, make
        self.scene = source.scene_of(root, scene)
        self.plan = root[PLAN]
        self.scale = source.unit_scale(self.scene)
        self.objects = of_plan(bpy.data.objects, self.plan)
        self.collections = of_plan(bpy.data.collections, self.plan)
        self.materials = of_plan(bpy.data.materials, self.plan)
        # (An object's own ``users_collection`` looks through every collection there is.)
        self.linked = {o for c in bpy.data.collections for o in c.objects}
        self.linked.update(o for s in bpy.data.scenes for o in s.collection.objects)
        self.layers = {}
        self.colors = {}
        self.seen = set()
        # What the file has, what it had when last loaded, and how much wasn't made.
        self.parts = set()
        self.known = known_of(root)
        self.left = 0

    def run(self):
        self.rescale()
        self.home = self.home_collection()
        if self.home is None:
            return
        self.root[SAID] = float(self.data.get("wall_height", 0.0))
        self.root[MARKS] = len(self.data.get("marks", []))
        show_heights(self.root)
        # (Those deleted here aren't made again.)
        self.parts |= {p for p in self.known if p.startswith("material ")}
        for layer in self.data["layers"]:
            self.layer(layer)
            self.color(layer)
        for c in self.data["curves"]:
            self.lines(c)
        self.symbols()
        for c in self.data["copies"]:
            self.copy(c)
        self.walls()
        rooms.update(self)
        openings.update(self)
        storeys.stack()
        self.hide_the_rest()
        if self.make:
            remember(self.root, self.parts)

    def may_make(self, part):
        """Whether to make a part there isn't one of. Not one that was deleted here."""
        if part in self.known and not self.always:
            return False
        if not self.make:
            self.left += 1
        return self.make

    def may_refer(self):
        """Whether what is there may be made to refer to something else: as much in need of an undo
        step as making something."""
        global made
        if self.make:
            made += 1
        else:
            self.left += 1
        return self.make

    def rescale(self):
        """Sizes kept here stay the same size when the scene's unit scale changes."""
        adopt(self.root)
        old = self.root.get(SCALE) or self.scale
        if old == self.scale:
            return
        k = old / self.scale
        settings = self.root.drift_plan_settings
        with quietly():
            settings.wall_height *= k
            settings.sill_height *= k
            settings.level *= k
            for obj in self.objects.get("walls", []):
                obj.drift_walls_settings.height *= k
        sills = {o: (own, sill * k) for o, (own, sill) in sills_of(self.root).items()}
        self.root[SILLS] = json.dumps(sills)
        self.root[SCALE] = self.scale

    def new_collection(self, part, name, parent):
        global made
        made += 1
        collection = bpy.data.collections.new(name)
        tag(collection, self.plan, part)
        parent.children.link(collection)
        return collection

    def home_collection(self):
        found = self.collections.get("home")
        if found:
            home = found[0]
        elif self.make:
            # (Deleted here, which left the plan nowhere to be.)
            home = self.new_collection("home", self.root.name, self.scene.collection)
        else:
            self.left += 1
            return None
        path = source.path_of(self.root)
        if home.get(HOME) != path:
            home[HOME] = path
        return home

    def layer(self, layer):
        part = "layer {}".format(layer["id"])
        self.parts.add(part)
        found = self.collections.get(part)
        if found:
            collection = found[0]
        elif self.may_make(part):
            collection = self.new_collection(part, layer["name"], self.home)
        else:
            return
        rename(collection, layer["name"])
        # Only when Drift's changes: it can be hidden here on its own.
        if collection.get(VISIBLE) != layer["visible"]:
            if VISIBLE in collection or not layer["visible"]:
                collection.hide_viewport = not layer["visible"]
                collection.hide_render = not layer["visible"]
            collection[VISIBLE] = layer["visible"]
        self.layers[layer["id"]] = collection

    def color(self, layer):
        """Keep a layer's material as Drift has the layer, until it is changed here: from then on
        it follows nothing."""
        name, color = layer["name"], layer.get("color")
        self.colors[layer["id"]] = (name, color)
        for m in self.materials.get("material {}".format(layer["id"]), []):
            if m.get(WANTED) == name and list(m.get(materials.COLOR, [])) == (color or []):
                continue
            if m.name == m.get(NAME) and materials.look(m) == m.get(materials.LOOK):
                rename(m, name)
                materials.paint(m, color)

    def layer_material(self, layer):
        """How to get a layer's material: see :meth:`dress`."""
        name, color = self.colors.get(layer, ("Drift", None))
        return functools.partial(self.material, "material {}".format(layer), name, color)

    def material(self, part, name, color):
        """A material of the plan's, made if there never was one, or None."""
        global made
        found = self.materials.get(part)
        if not found:
            if not self.may_make(part):
                return None
            made += 1
            found = self.materials[part] = [materials.new(name, color)]
            tag(found[0], self.plan, part)
            rename(found[0], name)
        self.parts.add(part)
        return found[0]

    def dress(self, obj, wanted):
        """See that an object has its slots, each with its material (a function that gets it) if it
        is new. ``always``, those that are empty get theirs too."""
        materials.ready(obj, len(wanted))
        if self.always or SHAPE not in obj.data:
            for slot, material in zip(obj.material_slots, wanted):
                found = material() if slot.material is None else None
                if found is not None and self.may_refer():
                    slot.material = found

    def group(self, part, name):
        """A collection of the plan's own beside its layers, for :meth:`place` to put things in
        by the same name. ``name`` has a place for the plan's."""
        self.parts.add(part)
        found = self.collections.get(part)
        if found:
            self.layers[part] = found[0]
        elif self.may_make(part):
            name = name.format(stem(self.root[SOURCE]))
            self.layers[part] = self.new_collection(part, name, self.home)

    def stay(self, part):
        """Leave a part as it is: Drift can't make it just now."""
        self.parts.add(part)
        self.seen.update(o for o in self.objects.get(part, []) if not o.get(MISSING))

    def stay_with(self, held, prefix):
        """:meth:`stay`, for the parts by openings (their names start with ``prefix``) that
        aren't in the file because a wall or a room of theirs is ``held``."""
        for part, objs in self.objects.items():
            if part.startswith(prefix) and part not in self.parts:
                if any(held.intersection(json.loads(o.get(OF, "[]"))) for o in objs):
                    self.stay(part)
        if held:
            # (Which of those deleted here were of them isn't known: none is made again.)
            self.parts |= {p for p in self.known if p.startswith(prefix)}

    def found(self, part, mesh=False):
        """The object there is for a part, back in sight if it was hidden, or None."""
        self.parts.add(part)
        for obj in self.objects.get(part, []):
            if mesh and obj.type != "MESH":
                # Converted to something else here: it is the user's now.
                disown(obj)
                continue
            self.back(obj)
            return obj
        return None

    def back(self, obj):
        self.seen.add(obj)
        if obj.get(MISSING):
            before = list(obj.get(HIDDEN, (False, False)))
            obj.hide_viewport, obj.hide_render = bool(before[0]), bool(before[1])
            obj[MISSING] = False

    def add(self, part, name, data):
        global made
        made += 1
        obj = bpy.data.objects.new(name, data)
        tag(obj, self.plan, part)
        obj[MISSING] = False
        obj.parent = self.root
        self.seen.add(obj)
        return obj

    def place(self, obj, layer):
        """Put an object in its layer's collection, when it is new or Drift has moved it to
        another layer."""
        if obj.get(LAYER) == layer and obj in self.linked:
            return
        if not self.may_refer():
            return
        old = self.layers.get(obj.get(LAYER))
        if old is not None and obj.name in old.objects:
            old.objects.unlink(obj)
        new = self.layers.get(layer, self.home)
        if obj.name not in new.objects:
            new.objects.link(obj)
            self.linked.add(obj)
        obj[LAYER] = layer

    def draw(self, obj, loops):
        """Give a mesh these loops as edges, flat on XY, if it doesn't have them."""
        shape = source.digest(loops, self.scale)
        if self.always or obj.data.get(SHAPE) != shape:
            points, edges = solids.outlines(loops)
            obj.data.clear_geometry()
            obj.data.from_pydata([(x / self.scale, y / self.scale, 0.0) for x, y in points], edges, [])
            obj.data.update()
            obj.data[SHAPE] = shape

    def lines(self, record):
        part = "lines {}".format(record["layer"])
        layer = self.layers.get(record["layer"])
        name = "{} lines".format(layer.get(NAME) if layer else "Drift")
        obj = self.found(part, mesh=True)
        if obj is None:
            if not self.may_make(part):
                return
            obj = self.add(part, name, bpy.data.meshes.new(name))
        rename(obj, name)
        self.dress(obj, [self.layer_material(record["layer"])])
        self.draw(obj, record["loops"])
        self.place(obj, record["layer"])

    def symbols(self):
        """A collection for each way a block is drawn. ``shown`` has each, with its name, by
        block and set."""
        self.shown = {}
        if not self.data["blocks"]:
            return
        first = {}
        for c in self.data["copies"]:
            first.setdefault((c["block"], c["set"]), c["id"])
        for block in self.data["blocks"]:
            for s in block["sets"]:
                shown = (block["id"], s["id"])
                key = "{}/{}".format(*shown)
                if s.get("base") and shown in first:
                    key = "{}/own {}".format(block["id"], first[shown])
                name = symbol_name(block, s)
                self.shown[shown] = (None, key, name)
                base = s.get("base")
                base = "{}/{}".format(block["id"], base) if base else ""
                draw = functools.partial(self.draw, loops=s["loops"])
                self.shown[shown] = (self.symbol(key, name, base, "blocks", draw), key, name)

    def symbol(self, key, name, base, library, draw=None):
        """The collection for a symbol, made in the plan's ``library`` of them if there is none.
        ``base`` is the one whose model it goes by without one of its own. ``draw`` is given the
        mesh object in it that is its shape."""
        part = "symbol {}".format(key)
        self.parts.add(part)
        found = self.collections.get(part)
        if not found:
            # (Deleted here or not: what shows it needs it.)
            if not self.make:
                self.left += 1
                return None
            if library not in self.collections:
                title = "{} {}".format(stem(self.root[SOURCE]), library)
                kept = self.new_collection(library, title, self.home)
                self.collections[library] = [kept]
                leave_out(kept)
            collection = self.new_collection(part, name, self.collections[library][0])
            self.collections[part] = [collection]
        else:
            collection = found[0]
            other = collection.get(MISSING) and collection.get(WANTED) != name
            if other and collection.drift_model is not None:
                # Another type with the number of one that was deleted: not its model.
                if not self.may_refer():
                    # (Still missing until then, or it would be taken for the same.)
                    self.parts.discard(part)
                    return None
                collection.drift_model = None
        rename(collection, name)
        if collection.get(BASE) != base:
            collection[BASE] = base
        if draw is None:
            return collection
        name = "{} symbol".format(name)
        drawn = [o for o in self.objects.get("drawn {}".format(key), []) if o.type == "MESH"]
        # (Not one that was deleted here, for a model in its place, before Reload All.)
        if (not found or self.always) and self.may_refer():
            if not drawn:
                obj = bpy.data.objects.new(name, bpy.data.meshes.new(name))
                tag(obj, self.plan, "drawn {}".format(key))
                drawn = [obj]
            # (Deleting a collection leaves what was in it.)
            for obj in drawn:
                if obj.name not in collection.objects:
                    collection.objects.link(obj)
        for obj in drawn:
            rename(obj, name)
            draw(obj)
        return collection

    def instance(self, part, name):
        """The object that shows a symbol, made if there is none, or None."""
        obj = self.found(part)
        if obj is None:
            if not self.may_make(part):
                return None
            obj = self.add(part, name, None)
            obj.empty_display_size = 0.1 / self.scale
            obj.instance_type = "COLLECTION"
        rename(obj, name)
        return obj

    def stand(self, obj, record):
        """Put a symbol where Drift has it: only when Drift has moved it, and never up or down,
        which is Blender's."""
        place = [record[k] for k in ("at", "angle", "scale", "mirror")] + [self.scale]
        place = json.dumps(place)
        if self.always or obj.get(PLACE) != place:
            obj.location.x = record["at"][0] / self.scale
            obj.location.y = record["at"][1] / self.scale
            obj.rotation_euler.z = math.radians(record["angle"])
            k = record["scale"]
            obj.scale = (-k if record["mirror"] else k, k, k)
            obj[PLACE] = place

    def copy(self, record):
        part = "copy {}".format(record["id"])
        symbol, key, name = self.shown.get(
            (record["block"], record["set"]), (None, "", "Drift block")
        )
        obj = self.instance(part, name)
        if obj is None:
            return
        self.stand(obj, record)
        obj[SYMBOL] = key
        if symbol is not None and obj.type == "EMPTY":
            show_model(obj, symbol, self.collections, self.may_refer)
        self.place(obj, record["layer"])

    def walls(self):
        objects = []
        for obj in self.objects.get("walls", []):
            if obj.type == "MESH":
                objects.append(obj)
            else:
                disown(obj)
        records = self.data["walls"]
        record_of_wall = {}
        for k, record in enumerate(records):
            for w in record["walls"]:
                record_of_wall.setdefault(w, set()).add(k)
        here = {w for o in objects for w in own_walls(o)}
        # Joining and parting walls makes other runs of them: each object goes on with the
        # run that has most of its walls.
        pairs = []
        for i, obj in enumerate(objects):
            mine = set(own_walls(obj))
            for k in set().union(*(record_of_wall.get(w, ()) for w in mine)):
                theirs = set(records[k]["walls"])
                pairs.append((mine != theirs, -len(mine & theirs), i, k))
        run_of, taken = {}, set()
        for _, _, i, k in sorted(pairs):
            if i not in run_of and k not in taken:
                run_of[i] = k
                taken.add(k)
        for i, k in run_of.items():
            self.raise_walls(objects[i], records[k])
        # Those Drift can't make just now stay as they were.
        held = set(self.data.get("held", []))
        self.parts |= {"wall {}".format(w) for w in held}
        for i, obj in enumerate(objects):
            if i not in run_of and held & set(own_walls(obj)) and not obj.get(MISSING):
                self.seen.add(obj)
        for k, record in enumerate(records):
            parts = {"wall {}".format(w) for w in record["walls"]}
            self.parts |= parts
            if k in taken:
                continue
            if parts <= self.known and here.isdisjoint(record["walls"]) and not self.always:
                # Deleted here.
                continue
            if not self.make:
                self.left += 1
                continue
            self.raise_walls(self.add("walls", "Walls", bpy.data.meshes.new("Walls")), record)

    def raise_walls(self, obj, record):
        self.back(obj)
        text = json.dumps(record)
        if obj.get(RECORD) != text or obj.get(SCALE) != self.scale:
            keep_windows(obj, record, self.root)
            obj[WALLS] = json.dumps(record["walls"])
            obj[RECORD] = text
            obj[SCALE] = self.scale
        layer = self.layer_material(record["layer"])
        fill = record.get("fill")
        tops = layer
        if fill:
            part = "material fill {:02x}{:02x}{:02x}".format(*fill)
            tops = functools.partial(self.material, part, "Wall fill", fill)
        self.dress(obj, [layer, layer, tops, layer])
        raise_solid(obj, self.root, self.always)
        self.place(obj, record["layer"])

    def hide_the_rest(self):
        """What isn't in the drawing any more."""
        for part, objs in self.objects.items():
            if part == "root" or part.startswith("drawn "):
                continue
            for obj in objs:
                if obj not in self.seen and PLAN in obj:
                    hide(obj)
        for part, collections in self.collections.items():
            if part.startswith(("symbol ", "layer ")):
                missing = part not in self.parts
                for c in collections:
                    if bool(c.get(MISSING)) != missing:
                        c[MISSING] = missing


def hide(obj):
    """Put an object out of sight, to be as it was if it comes back (see ``Update.back``)."""
    if not obj.get(MISSING):
        obj[HIDDEN] = [obj.hide_viewport, obj.hide_render]
        obj.hide_viewport = obj.hide_render = True
        obj[MISSING] = True


def known_of(root):
    """What a plan's file had when it was last loaded."""
    try:
        return set(json.loads(root.get(KNOWN, "[]")))
    except (TypeError, ValueError):
        return set()


def remember(root, parts):
    known = json.dumps(sorted(parts))
    if root.get(KNOWN) != known:
        root[KNOWN] = known


def before_save():
    """Blender doesn't save a material that nothing uses. That isn't deleting it, so the .blend is not
    to say that there was one: opened again, it is made for what is new."""
    global _unsaved
    _unsaved = {}
    for root in roots():
        found = of_plan(bpy.data.materials, root[PLAN]).items()
        unused = known_of(root) & {part for part, ms in found if not any(m.users for m in ms)}
        if unused:
            _unsaved[root[PLAN]] = unused
            remember(root, known_of(root) - unused)


def after_save():
    """They are all still here, and may yet be deleted."""
    for root in roots():
        if root[PLAN] in _unsaved:
            remember(root, known_of(root) | _unsaved.pop(root[PLAN]))


def ask_again(root):
    """Have the plan brought up to date though its file hasn't changed."""
    root[MTIME] = ""
    _applied.pop(root[PLAN], None)


def update(root, data, scene, always=False, make=True):
    """Bring a plan up to date with its file's ``data``. Returns how much there was to make
    that wasn't, without ``make``."""
    u = Update(root, data, scene, always, make)
    u.run()
    return u.left


def symbol_name(block, s):
    """As Drift names it: Bed, Bed · Queen, and Bed · Queen · changed for a copy's own values."""
    names = {x["id"]: x.get("name") for x in block["sets"]}
    parts = [block["name"], s.get("name") or names.get(s.get("base"))]
    if s.get("base"):
        parts.append("changed")
    return " · ".join(p for p in parts if p)


def leave_out(collection):
    """Leave a collection out of every view layer (its instances still show)."""

    def find(layer):
        if layer.collection == collection:
            layer.exclude = True
        for child in layer.children:
            find(child)

    for scene in bpy.data.scenes:
        for view_layer in scene.view_layers:
            find(view_layer.layer_collection)


def symbol_of(obj):
    """The collection with the symbol of a copy, or of what is in an opening."""
    part = "symbol {}".format(obj.get(SYMBOL))
    plan = obj.get(PLAN)
    return next(
        (c for c in source.local(bpy.data.collections) if c.get(PLAN) == plan and c.get(PART) == part), None
    )


def model_of(symbol, collections):
    """The model shown in a symbol's place: its own, or for a copy's own values, the one of
    the type they change."""
    seen = set()
    while symbol is not None and symbol.name not in seen:
        if symbol.drift_model is not None:
            return symbol.drift_model
        seen.add(symbol.name)
        base = symbol.get(BASE)
        symbol = next(iter(collections.get("symbol {}".format(base), [])), None) if base else None
    return None


def show_model(obj, symbol, collections, may_refer=lambda: True):
    shown = model_of(symbol, collections) or symbol
    if obj.instance_collection != shown and may_refer():
        obj.instance_collection = shown


def models_changed(symbol):
    """A symbol was given a model, or lost it: show that on everything that goes by it."""
    plan = symbol.get(PLAN)
    if not plan:
        return
    collections = of_plan(bpy.data.collections, plan)
    for obj in source.local(bpy.data.objects):
        if obj.get(PLAN) == plan and SYMBOL in obj and obj.type == "EMPTY":
            own = collections.get("symbol {}".format(obj.get(SYMBOL)))
            if own:
                show_model(obj, own[0], collections)


def own_walls(obj):
    try:
        return list(json.loads(obj.get(WALLS, "[]")))
    except (TypeError, ValueError):
        return []


def sills_of(root):
    """The sills windows were given of their own, by opening: ``(whether it is used, sill)``."""
    try:
        return {o: (bool(own), float(sill)) for o, (own, sill) in json.loads(root[SILLS]).items()}
    except (KeyError, TypeError, ValueError, AttributeError):
        return {}


def keep_sill(root, window):
    """A window was given a sill, or left to the plan's."""
    sills = sills_of(root)
    sills[window.name] = (window.own_sill, window.sill)
    root[SILLS] = json.dumps(sills)


def keep_windows(obj, record, root):
    """The walls' list of windows, each with the sill it was given."""
    rows = obj.drift_walls_settings.windows
    rows.clear()
    sills = sills_of(root)
    with quietly():
        for o in record["openings"]:
            if o["kind"] != "window":
                continue
            row = rows.add()
            row.name = o["id"]
            row.mark = o.get("mark") or o["id"]
            row.own_sill, row.sill = sills.get(
                o["id"], (False, root.drift_plan_settings.sill_height)
            )


def adopt(root):
    """A plan from before Drift had heights: one that isn't the usual was set here, so it goes on being
    that. One that is may only never have been set, and goes by what the drawing says once it says
    something."""
    if SAID in root:
        return
    root[SAID] = 0.0
    settings, scale = root.drift_plan_settings, root.get(SCALE) or 1.0
    with quietly():
        for own, value, usual in (
            ("own_height", settings.wall_height, WALL_HEIGHT),
            ("own_sill", settings.sill_height, SILL_HEIGHT),
        ):
            if not same(value * scale, usual):
                setattr(settings, own, True)


def same(a, b):
    """Whether two heights are one, as closely as Blender keeps them."""
    return abs(a - b) <= 1e-6 * max(abs(a), abs(b))


def show(settings, name, value):
    """Have a field say the height there is."""
    if not same(getattr(settings, name), value):
        with quietly():
            setattr(settings, name, value)


def show_heights(root):
    """Have the plan's fields say what is so, where they weren't set here."""
    settings, scale = root.drift_plan_settings, root.get(SCALE) or 1.0
    if not settings.own_height:
        show(settings, "wall_height", (root.get(SAID) or WALL_HEIGHT) / scale)
    if not settings.own_sill:
        show(settings, "sill_height", SILL_HEIGHT / scale)


def height_of(root):
    """How high the plan's walls are, in metres, but for those with a height of their own."""
    settings = root.drift_plan_settings
    if root.get(SAID) and not settings.own_height:
        # (To the nanometre, as its walls' own heights are.)
        return root[SAID]
    return settings.wall_height * (root.get(SCALE) or 1.0)


def record_of(obj):
    """What a walls object was raised from, or None."""
    try:
        return json.loads(obj.get(RECORD, ""))
    except (TypeError, ValueError):
        return None


def tessellate(loops):
    return tessellate_polygon([[(x, y, 0.0) for x, y in loop] for loop in loops])


def heights_of(walls, record, root):
    """How high a run of walls is, in metres; those of its walls that are as high as something else;
    and the sills of its windows, in Blender units: by its ``record``, unless they were set here."""
    settings, own = root.drift_plan_settings, walls.drift_walls_settings
    scale = walls.get(SCALE, 1.0) or 1.0
    if own.own_height:
        height, heights = own.height * scale, {}
    else:
        height = height_of(root)
        heights = {} if settings.own_height else record.get("heights", {})
    said = {o["id"]: o["sill"] / scale for o in record["openings"] if "sill" in o}
    sills = {}
    for w in own.windows:
        if w.own_sill:
            sills[w.name] = w.sill
        else:
            usual = settings.sill_height
            sills[w.name] = usual if settings.own_sill else said.get(w.name, usual)
    return height, heights, sills


def show_run(walls, record, root):
    """Have a run's fields say what is so, where they weren't set here."""
    own = walls.drift_walls_settings
    height, heights, sills = heights_of(walls, record, root)
    if not own.own_height:
        every = [heights.get(w, height) for w in record["walls"]]
        show(own, "height", max(every) / (walls.get(SCALE, 1.0) or 1.0))
    for w in own.windows:
        if not w.own_sill:
            show(w, "sill", sills[w.name])


def said_of(walls, root):
    """What Drift says of a run of walls, in metres: the lowest and the highest of the heights its
    walls have (one, if they are the same), whether all of them have one, and the sills of its
    openings."""
    record = record_of(walls) or {"walls": [], "openings": []}
    heights = record.get("heights", {})
    every = [heights.get(w, root.get(SAID)) for w in record["walls"]]
    known = [h for h in every if h]
    ends = sorted({min(known), max(known)}) if known else []
    sills = {o["id"]: o["sill"] for o in record["openings"] if "sill" in o}
    return ends, len(known) == len(every), sills


def levels_of(walls, root):
    """A function that says where an opening in a run of walls starts and stops, in metres off
    the floor. The plan's own heights for None, walls that were deleted here."""
    scale = (walls if walls is not None else root).get(SCALE) or 1.0
    record = record_of(walls) if walls is not None else None
    settings = root.drift_plan_settings
    height, heights, sills = height_of(root), {}, {}
    if record is not None:
        height, heights, sills = heights_of(walls, record, root)

    def levels(opening):
        sill = sills.get(opening["id"])
        if sill is None:
            said = None if settings.own_sill else opening.get("sill")
            sill = settings.sill_height if said is None else said / scale
        return solids.levels(opening, heights.get(opening.get("wall"), height), sill * scale)

    return levels


def raise_solid(obj, root, always=False):
    """Make a walls object's solid from its record, at the heights it is to have, if that isn't
    what it has (or ``always``). Its materials stay, each on the faces its slot is for."""
    record = record_of(obj)
    if record is None:
        return
    show_run(obj, record, root)
    scale = obj.get(SCALE, 1.0) or 1.0
    height, heights, sills = heights_of(obj, record, root)
    # (With what a wall from before it had slots and UVs doesn't have.)
    what = ["slots", obj[RECORD], height, sorted(sills.items()), scale]
    shape = source.digest(*what, *([heights] if heights else []))
    if obj.data.get(SHAPE) == shape and not always:
        return

    vertices, faces, slots, uvs = solids.raise_walls(
        record, height, levels_of(obj, root), tessellate, heights
    )
    materials.ready(obj, len(materials.WALL_SLOTS))
    vertices = [tuple(v / scale for v in p) for p in vertices]
    materials.give(obj.data, vertices, faces, uvs, slots)
    obj.data[SHAPE] = shape


def raise_all(root):
    """The plan's walls, what is in them, and its ceilings again, after a change to its heights."""
    if _quiet:
        return
    adopt(root)
    show_heights(root)
    objects = of_plan(bpy.data.objects, root.get(PLAN))
    for part, objs in objects.items():
        raised = raise_solid if part == "walls" else rooms.raise_ceiling
        for obj in objs if part == "walls" or rooms.is_ceiling(part) else ():
            if obj.type != "MESH":
                continue
            if source.edited(obj):
                # Once that is done.
                _again.add(root[PLAN])
            else:
                raised(obj, root)
    if any(source.edited(o) for part, objs in objects.items() if part.startswith("drawn ") for o in objs):
        _again.add(root[PLAN])
    else:
        openings.resize(root, objects, root.get(SCALE) or 1.0)
    storeys.stack()


def gone(root):
    """What isn't in the drawing any more: the objects that are hidden for it, and the
    collections nothing needs."""
    plan = root[PLAN]
    objects = {
        o for part, objs in of_plan(bpy.data.objects, plan).items() for o in objs
        if part != "root" and o.get(MISSING)
        # (Ceilings that aren't wanted are hidden for that.)
        and (root.drift_plan_settings.ceilings or not rooms.is_ceiling(part))
    }
    used = {
        o.instance_collection
        for o in bpy.data.objects
        if o.instance_collection is not None and o not in objects
    }
    collections = []
    for part, found in of_plan(bpy.data.collections, plan).items():
        for c in found:
            if not c.get(MISSING) or c in used or c.children:
                continue
            if part.startswith("symbol "):
                # (With nothing of the user's in it.)
                if c.drift_model is None and all(
                    str(o.get(PART, "")).startswith("drawn ") for o in c.objects
                ):
                    collections.append(c)
            elif all(o in objects for o in c.objects):
                collections.append(c)
    return list(objects) + collections


def clear_gone(root):
    """Delete what :func:`gone` finds. Returns how many."""
    found = gone(root)
    objects = {x for x in found if isinstance(x, bpy.types.Object)}
    collections = [x for x in found if isinstance(x, bpy.types.Collection)]
    symbols = {o for c in collections for o in c.objects} - objects
    # (Each object's own ``children`` looks through every object there is.)
    for child in bpy.data.objects:
        if child.parent in objects:
            # What the user hung on it stays where it is.
            where = child.matrix_world.copy()
            child.parent = None
            child.matrix_world = where
    data = {o.data for o in objects | symbols if o.data is not None}
    bpy.data.batch_remove([*objects, *symbols, *collections])
    bpy.data.batch_remove([d for d in data if d.users == 0])
    return len(found)
