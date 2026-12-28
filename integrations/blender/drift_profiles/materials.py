# SPDX-License-Identifier: GPL-3.0-or-later
"""The materials and UVs of what a plan makes.

Walls have a slot each for their outside faces, inside faces, tops (and undersides) and reveals, in
that order, and simple doors and windows one for the frame and one for what is in it. The faces are
made anew at each change and given their slots again, so what is in a slot stays on the same
faces. Slots the user adds come after these and stay too.

A layer has one material, made with its color for what is new on it. A slot is only ever filled when
its object is new, or when it is empty at Reload All: whatever else is in one is the user's.

UVs are in metres of the real thing, whatever the scene's unit scale.
"""

import bpy

from . import source

#: A wall's slots, and what the panel calls them.
OUTSIDE, INSIDE, TOPS, REVEALS = range(4)
WALL_SLOTS = ("Outside", "Inside", "Tops", "Reveals")
#: Those of a simple door or window, by the part its faces are of.
FITTING_SLOTS = {"frame": 0, "leaf": 1, "pane": 1}

# On a mesh: how many of its slots are the plan's.
SLOTS = "drift_slots"
# On a material: the color Drift has for it, and how it looked when it was last given one.
COLOR = "drift_color"
LOOK = "drift_look"

UV_MAP = "UVMap"
#: What Blender gives a material, for a layer with no color but the theme's.
PLAIN = 0.8


def give(mesh, vertices, faces, uvs, slots=None):
    """Make a mesh these faces. ``uvs`` has a place for each corner of each, and ``slots`` a slot
    for each. The materials stay."""
    active = mesh.uv_layers.active
    name = active.name if active else UV_MAP
    mesh.clear_geometry()
    mesh.from_pydata(vertices, [], faces)
    layer = mesh.uv_layers.new(name=name)
    layer.data.foreach_set("uv", [x for face in uvs for uv in face for x in uv])
    if slots:
        mesh.polygons.foreach_set("material_index", slots)
    # (Walls drawn over each other can give the same face twice.)
    mesh.validate()
    mesh.update()


def ready(obj, count):
    """See that an object has the plan's ``count`` slots. One from before it had them had one
    material all over: that goes in each."""
    mesh = obj.data
    slots = [(s.material, s.link) for s in obj.material_slots]
    if SLOTS not in mesh and slots:
        slots = [slots[0]] * count + slots[1:]
    while len(mesh.materials) < max(count, len(slots)):
        mesh.materials.append(None)
    if SLOTS not in mesh:
        for slot, (material, link) in zip(obj.material_slots, slots):
            slot.link = link
            slot.material = material
    if mesh.get(SLOTS) != count:
        mesh[SLOTS] = count


def linear(value):
    """A part of an sRGB color (0 to 255) as Blender has colors."""
    c = value / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def new(name, color):
    material = bpy.data.materials.new(name)
    paint(material, color)
    return material


def paint(material, color):
    """Give a material Drift's color (sRGB, or None), in the 3D view and in renders."""
    rgb = [linear(c) for c in color] if color else [PLAIN] * 3
    material.diffuse_color = (*rgb, 1.0)
    for node in material.node_tree.nodes:
        if node.bl_idname == "ShaderNodeBsdfPrincipled":
            node.inputs["Base Color"].default_value = (*rgb, 1.0)
    material[COLOR] = list(color or [])
    material[LOOK] = look(material)


def look(material):
    """A short text for how a material looks, to tell whether it was changed here."""

    def values(x, base):
        """What it has beside what every ``base`` does."""
        usual = base.bl_rna.properties
        out = {}
        for p in x.bl_rna.properties:
            # (Reading ``use_nodes`` warns: every material has them.)
            if p.identifier in usual or p.identifier == "use_nodes" or p.is_readonly:
                continue
            if p.type not in ("POINTER", "COLLECTION"):
                v = getattr(x, p.identifier)
                out[p.identifier] = list(v) if getattr(p, "is_array", False) else v
        return {k: sorted(v) if isinstance(v, set) else v for k, v in out.items()}

    def value(socket):
        v = getattr(socket, "default_value", None)
        return list(v) if hasattr(v, "__len__") and not isinstance(v, str) else v

    tree = material.node_tree
    nodes = [
        (n.name, n.bl_idname, n.mute, values(n, bpy.types.Node), [str(value(i)) for i in n.inputs])
        for n in tree.nodes
    ]
    links = [
        (k.from_node.name, k.from_socket.identifier, k.to_node.name, k.to_socket.identifier)
        for k in tree.links
    ]
    return source.digest(values(material, bpy.types.ID), nodes, links)
