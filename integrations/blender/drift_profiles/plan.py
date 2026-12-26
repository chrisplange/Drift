# SPDX-License-Identifier: GPL-3.0-or-later
"""A whole drawing in the scene, from its link file, and kept in step with it.

A plan is an empty named after the drawing (its root) and a collection of the same name with
one for each of Drift's layers. In those, moving with the root:

- a layer's curves, as one mesh of edges (a Blender curve this size takes minutes to change);
- the block copies, as instances of a collection for the block (and for its type). Those
  collections are in ``<plan> blocks``, left out of the view. Giving one a model (another
  collection) shows that in place of the symbol, on every copy;
- each run of joined walls, as a solid with its openings cut.

Everything goes by Drift's ids, so an update changes what is there in place and only what has
changed. Names, materials, modifiers and what is added in Blender stay. What is deleted in Drift
is hidden, not deleted, so undoing that in Drift brings it back as it was.
"""

import contextlib
import json
import math
import os
import uuid

import bpy
from mathutils.geometry import tessellate_polygon

from . import convert, solids, source
from .source import MISSING, MTIME, SHAPE, SOURCE

# Custom properties. Which plan it belongs to, on everything of a plan's.
PLAN = "drift_plan"
# What it is there, on each object and collection: "root", "lines l0", "copy i4",
# "walls", "layer l0", "blocks", "symbol b2/3".
PART = "drift_part"
# The name Drift gave it.
NAME = "drift_name"
# A copy: where Drift had it, and the symbol it shows.
PLACE = "drift_place"
SYMBOL = "drift_symbol"
# A symbol: the one a copy's own values change.
BASE = "drift_base"
# Walls: which, and the record they were raised from.
WALLS = "drift_walls"
RECORD = "drift_record"
# A layer's collection: whether Drift shows it, and an object's: Drift's layer.
VISIBLE = "drift_visible"
LAYER = "drift_layer"
# The scene's unit scale the plan was last loaded at.
SCALE = "drift_unit_scale"

#: Usual sizes, in metres, for a plan's walls until they are set.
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


def is_root(obj):
    return obj is not None and SOURCE in obj and obj.get(PART) == "root"


def roots(objects=None):
    """The roots of the plans ``objects`` belong to (all of the file's, by default)."""
    if objects is None:
        return [o for o in bpy.data.objects if is_root(o)]
    plans = {o.get(PLAN) for o in objects if PLAN in o}
    return [o for o in bpy.data.objects if is_root(o) and o[PLAN] in plans]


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
    """The objects or collections of a plan, by what they are. (One duplicated in Blender is
    there twice, and both follow.)"""
    out = {}
    for x in ids:
        if x.get(PLAN) == plan and PART in x:
            out.setdefault(x[PART], []).append(x)
    return out


def tag(x, plan, part, name):
    x[PLAN], x[PART], x[NAME] = plan, part, name


def rename(x, name):
    """Follow a name from Drift, unless it was renamed here."""
    if x.get(NAME) != name:
        # (Blender numbers names that are taken: Bed.001.)
        head, _, tail = x.name.rpartition(".")
        if x.name == x.get(NAME) or (tail.isdigit() and head == x.get(NAME)):
            x.name = name
        x[NAME] = name


def stem(path):
    name = os.path.basename(path)
    end = convert.LINK_EXTENSION
    return name[: -len(end)] if name.endswith(end) else os.path.splitext(name)[0]


def import_plan(context, path):
    """Bring in the drawing whose link file is at ``path``. If its plan is here already, that
    is brought up to date. Returns its root. Raises OSError or ``ProfileError``."""
    path = os.path.abspath(path)
    data = convert.read_link(path)
    stamp = source.mtime(path)
    root = next((r for r in roots() if source.path_of(r) == os.path.normpath(path)), None)
    if root is None:
        name = stem(path)
        plan = uuid.uuid4().hex
        home = bpy.data.collections.new(name)
        tag(home, plan, "home", name)
        context.scene.collection.children.link(home)
        root = bpy.data.objects.new(name, None)
        root.empty_display_type = "PLAIN_AXES"
        tag(root, plan, "root", name)
        source.set_path(root, path)
        scale = source.unit_scale(context.scene)
        with quietly():
            root.drift_plan_settings.wall_height = WALL_HEIGHT / scale
            root.drift_plan_settings.sill_height = SILL_HEIGHT / scale
        home.objects.link(root)
    update(root, data, context.scene, always=True)
    root[MTIME] = stamp
    root[MISSING] = False
    return root


def reload(found, scene, always=False):
    """Bring plans (their roots) up to date with their files. Returns ``(updated, missing,
    errors)``, as ``curves.reload`` does."""
    updated, missing, errors = [], [], []
    for root in found:
        path = source.path_of(root)
        stamp = source.mtime(path)
        try:
            data = convert.read_link(path)
        except FileNotFoundError:
            # The link was stopped in Drift: what is here stays as it is.
            root[MISSING] = True
            root[MTIME] = stamp
            missing.append(root)
            continue
        except (OSError, convert.ProfileError) as e:
            source.failed(path, [root], stamp, e)
            errors.append("{}: {}".format(os.path.basename(path), e))
            continue
        update(root, data, scene, always)
        root[MTIME] = stamp
        root[MISSING] = False
        updated.append(root)
    return updated, missing, errors


def changed():
    """The roots of the plans whose files have changed since they were loaded (but for any
    with a part open for editing, which wait)."""
    out = source.changed(roots())
    if out:
        busy = {o.get(PLAN) for o in bpy.data.objects if PLAN in o and source.edited(o)}
        out = [r for r in out if r[PLAN] not in busy]
    return out


class Update:
    """One plan being brought up to date."""

    def __init__(self, root, data, scene, always):
        self.root, self.data, self.scene, self.always = root, data, scene, always
        self.plan = root[PLAN]
        self.scale = source.unit_scale(scene)
        self.objects = of_plan(bpy.data.objects, self.plan)
        self.collections = of_plan(bpy.data.collections, self.plan)
        self.layers = {}
        self.seen = set()

    def run(self):
        home = self.home()
        for layer in self.data["layers"]:
            self.layer(home, layer)
        for c in self.data["curves"]:
            self.lines(c)
        symbols = self.symbols(home)
        names = {
            "{}/{}".format(b["id"], s["id"]): symbol_name(b, s)
            for b in self.data["blocks"]
            for s in b["sets"]
        }
        for c in self.data["copies"]:
            self.copy(c, symbols, names)
        self.walls()
        self.hide_the_rest()

    def home(self):
        found = self.collections.get("home")
        if found:
            return found[0]
        # (Deleted in Blender: made again.)
        home = bpy.data.collections.new(self.root.name)
        tag(home, self.plan, "home", self.root.name)
        self.scene.collection.children.link(home)
        return home

    def layer(self, home, layer):
        part = "layer {}".format(layer["id"])
        found = self.collections.get(part)
        if found:
            collection = found[0]
            rename(collection, layer["name"])
        else:
            collection = bpy.data.collections.new(layer["name"])
            tag(collection, self.plan, part, layer["name"])
            home.children.link(collection)
        # Only when Drift's changes: it can be hidden here on its own.
        if collection.get(VISIBLE) != layer["visible"]:
            if VISIBLE in collection or not layer["visible"]:
                collection.hide_viewport = not layer["visible"]
                collection.hide_render = not layer["visible"]
            collection[VISIBLE] = layer["visible"]
        self.layers[layer["id"]] = collection

    def found(self, part):
        """The objects there are for a part, back in sight if they were hidden."""
        found = self.objects.get(part, [])
        for obj in found:
            self.back(obj)
        return found

    def back(self, obj):
        self.seen.add(obj)
        if obj.get(MISSING):
            obj.hide_viewport = obj.hide_render = False
            obj[MISSING] = False

    def add(self, part, name, data):
        obj = bpy.data.objects.new(name, data)
        tag(obj, self.plan, part, name)
        obj[MISSING] = False
        obj.parent = self.root
        self.seen.add(obj)
        return obj

    def place(self, obj, layer):
        """Put an object in its layer's collection, when it is new or Drift has moved it to
        another layer."""
        if obj.get(LAYER) == layer or layer not in self.layers:
            return
        old = self.layers.get(obj.get(LAYER))
        if old is not None and obj.name in old.objects:
            old.objects.unlink(obj)
        new = self.layers[layer]
        if obj.name not in new.objects:
            new.objects.link(obj)
        obj[LAYER] = layer

    def draw(self, obj, loops):
        """Give a mesh these loops as edges, flat on XY, if it doesn't have them."""
        shape = source.digest(loops, self.scale)
        if self.always or obj.get(SHAPE) != shape:
            points, edges = solids.outlines(loops)
            obj.data.clear_geometry()
            obj.data.from_pydata([(x / self.scale, y / self.scale, 0.0) for x, y in points], edges, [])
            obj.data.update()
            obj[SHAPE] = shape

    def lines(self, record):
        part = "lines {}".format(record["layer"])
        layer = self.layers.get(record["layer"])
        name = "{} lines".format(layer.get(NAME) if layer else "Drift")
        found = self.found(part)
        if not found:
            found = [self.add(part, name, bpy.data.meshes.new(name))]
        for obj in found:
            rename(obj, name)
            self.draw(obj, record["loops"])
            self.place(obj, record["layer"])

    def symbols(self, home):
        """A collection for each way a block is drawn, by ``block/set``."""
        if not self.data["blocks"]:
            return {}
        found = self.collections.get("blocks")
        if found:
            library = found[0]
        else:
            name = "{} blocks".format(self.root.get(NAME))
            library = bpy.data.collections.new(name)
            tag(library, self.plan, "blocks", name)
            home.children.link(library)
            leave_out(library)
        out = {}
        for block in self.data["blocks"]:
            for s in block["sets"]:
                key = "{}/{}".format(block["id"], s["id"])
                name = symbol_name(block, s)
                part = "symbol {}".format(key)
                found = self.collections.get(part)
                if found:
                    collection = found[0]
                    rename(collection, name)
                else:
                    collection = bpy.data.collections.new(name)
                    tag(collection, self.plan, part, name)
                    library.children.link(collection)
                base = s.get("base")
                collection[BASE] = "{}/{}".format(block["id"], base) if base else ""
                out[key] = collection
                # The curves in it, unless they were deleted here for a model in their place.
                name = "{} symbol".format(name)
                drawn = self.objects.get("drawn {}".format(key), [])
                if not drawn and not found:
                    data = bpy.data.meshes.new(name)
                    drawn = [bpy.data.objects.new(name, data)]
                    tag(drawn[0], self.plan, "drawn {}".format(key), name)
                    collection.objects.link(drawn[0])
                for obj in drawn:
                    rename(obj, name)
                    self.draw(obj, s["loops"])
        self.collections = of_plan(bpy.data.collections, self.plan)
        return out

    def copy(self, record, symbols, names):
        part = "copy {}".format(record["id"])
        key = "{}/{}".format(record["block"], record["set"])
        name = names.get(key, "Drift block")
        place = [record[k] for k in ("at", "angle", "scale", "mirror")] + [self.scale]
        place = json.dumps(place)
        found = self.found(part)
        if not found:
            obj = self.add(part, name, None)
            obj.empty_display_size = 0.1 / self.scale
            obj.instance_type = "COLLECTION"
            found = [obj]
        for obj in found:
            rename(obj, name)
            # Only when Drift has moved it, and never up or down: that is Blender's.
            if self.always or obj.get(PLACE) != place:
                obj.location.x = record["at"][0] / self.scale
                obj.location.y = record["at"][1] / self.scale
                obj.rotation_euler.z = math.radians(record["angle"])
                k = record["scale"]
                obj.scale = (-k if record["mirror"] else k, k, k)
                obj[PLACE] = place
            obj[SYMBOL] = key
            symbol = symbols.get(key)
            if symbol is not None:
                show_model(obj, symbol, self.collections)
            self.place(obj, record["layer"])

    def walls(self):
        objects = self.objects.get("walls", [])
        records = self.data["walls"]
        # Joining and parting walls makes other runs of them: each object goes on with the
        # run that has most of its walls.
        pairs = []
        for i, obj in enumerate(objects):
            mine = set(own_walls(obj))
            for k, record in enumerate(records):
                shared = len(mine & set(record["walls"]))
                if shared:
                    pairs.append((mine != set(record["walls"]), -shared, i, k))
        run_of, taken = {}, {}
        for _, _, i, k in sorted(pairs):
            mine = own_walls(objects[i])
            # (Duplicated in Blender, two have the same walls: both follow.)
            if i not in run_of and taken.get(k, mine) == mine:
                run_of[i] = k
                taken[k] = mine
        for i, k in run_of.items():
            self.raise_walls(objects[i], records[k])
        for k, record in enumerate(records):
            if k not in taken:
                mesh = bpy.data.meshes.new("Walls")
                self.raise_walls(self.add("walls", "Walls", mesh), record)

    def raise_walls(self, obj, record):
        self.back(obj)
        obj[WALLS] = json.dumps(record["walls"])
        text = json.dumps(record)
        if self.always or obj.get(RECORD) != text or obj.get(SCALE) != self.scale:
            obj[RECORD] = text
            obj[SCALE] = self.scale
            keep_openings(obj, record)
            raise_solid(obj, self.root)
        self.place(obj, record["layer"])

    def hide_the_rest(self):
        """What isn't in the drawing any more."""
        for part, objs in self.objects.items():
            if part == "root" or part.startswith("drawn "):
                continue
            for obj in objs:
                if obj not in self.seen and not obj.get(MISSING):
                    obj.hide_viewport = obj.hide_render = True
                    obj[MISSING] = True


def update(root, data, scene, always=False):
    Update(root, data, scene, always).run()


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
    """The collection a copy's symbol is in."""
    part = "symbol {}".format(obj.get(SYMBOL))
    plan = obj.get(PLAN)
    return next(
        (c for c in bpy.data.collections if c.get(PLAN) == plan and c.get(PART) == part), None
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


def show_model(obj, symbol, collections):
    shown = model_of(symbol, collections) or symbol
    if obj.instance_collection != shown:
        obj.instance_collection = shown


def models_changed(symbol):
    """A symbol was given a model, or lost it: show that on every copy."""
    plan = symbol.get(PLAN)
    if not plan:
        return
    collections = of_plan(bpy.data.collections, plan)
    for obj in bpy.data.objects:
        if obj.get(PLAN) == plan and is_copy(obj):
            own = collections.get("symbol {}".format(obj.get(SYMBOL)))
            if own:
                show_model(obj, own[0], collections)


def own_walls(obj):
    try:
        return list(json.loads(obj.get(WALLS, "[]")))
    except (TypeError, ValueError):
        return []


def keep_openings(obj, record):
    """The walls' list of windows, each keeping the sill it was given."""
    rows = obj.drift_walls_settings.windows
    sills = {w.name: (w.own_sill, w.sill) for w in rows}
    rows.clear()
    with quietly():
        add_windows(rows, record, sills)


def add_windows(rows, record, sills):
    for o in record["openings"]:
        if o["kind"] != "window":
            continue
        row = rows.add()
        row.name = o["id"]
        row.mark = o.get("mark") or o["id"]
        if o["id"] in sills:
            row.own_sill, row.sill = sills[o["id"]]


def raise_solid(obj, root):
    """Make a walls object's solid afresh from its record, at the height it is to have. Its
    materials stay."""
    try:
        record = json.loads(obj.get(RECORD, ""))
    except (TypeError, ValueError):
        return
    scale = obj.get(SCALE, 1.0) or 1.0
    own = obj.drift_walls_settings
    height = (own.height if own.own_height else root.drift_plan_settings.wall_height) * scale
    sills = {w.name: w.sill for w in own.windows if w.own_sill}

    def levels(opening):
        sill = sills.get(opening["id"], root.drift_plan_settings.sill_height)
        return solids.levels(opening, height, sill * scale)

    def tessellate(loops):
        return tessellate_polygon([[(x, y, 0.0) for x, y in loop] for loop in loops])

    vertices, faces = solids.raise_walls(record, height, levels, tessellate)
    mesh = obj.data
    mesh.clear_geometry()
    mesh.from_pydata([tuple(v / scale for v in p) for p in vertices], [], faces)
    mesh.update()


def raise_all(root):
    """The plan's walls again, after a change to its heights."""
    if _quiet:
        return
    for obj in bpy.data.objects:
        if is_walls(obj) and obj.get(PLAN) == root.get(PLAN) and not source.edited(obj):
            raise_solid(obj, root)


def gone(root):
    """What is hidden because it isn't in the drawing any more."""
    return [
        o
        for o in bpy.data.objects
        if o.get(PLAN) == root[PLAN] and o != root and o.get(MISSING)
    ]


def clear_gone(root):
    """Delete what :func:`gone` finds. Returns how many."""
    found = gone(root)
    for obj in found:
        data = obj.data
        bpy.data.objects.remove(obj)
        if data is not None and data.users == 0:
            bpy.data.meshes.remove(data)
    return len(found)
