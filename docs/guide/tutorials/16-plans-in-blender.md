# Plans in Blender

**What you'll make:** a plan drawn in Drift, standing up in Blender: walls with their doors and
windows cut, furniture in place, and linework by layer. When you change the plan in Drift, Blender
follows.

Time: about 10 minutes. You need Blender 4.2 or later, the desktop version of Drift, and the add-on
from [Profiles in Blender](13-profiles-in-blender.md#3-install-the-add-on). Start from any plan with
[walls](14-walls.md) and [openings](15-openings.md).

## 1. Link the drawing

1. Save the drawing.
2. Choose **File → Export → Link to Blender**. The item is ticked while the link is on.

Drift writes `Plan.drift-link.json` beside `Plan.drift`, and keeps it up to date as you draw. The
file is the link: choosing **Link to Blender** again deletes it, and so can you. Nothing about it is
kept in the drawing, so it is off for anyone you send the drawing to.

- **Save As** leaves the link with the old file, and says so. Link the new file to follow that one: in
  Blender, import it, or click the folder in the **Drift** tab to have the same plan follow it.
- If you close the drawing without saving, Blender goes back to the saved one.

## 2. Import it

In Blender, choose **File → Import → Drift (.drift-link.json, .drift-profiles.json)** and pick
`Plan.drift-link.json`. You get:

- **Plan**, an empty at the drawing's origin. Everything else moves with it.
- **A collection for each layer**, with the layer's lines as one object. Construction and center
  lines are left out. So are texts, dimensions, fills and underlays.
- **The block copies**, in place, on their layers.
- **The walls**, as solids. Walls that join are one object.

## 3. Set the heights

Drift's plans are flat, so these are Blender's. Select anything of the plan and look in the **Drift**
tab:

| Setting | For |
|---|---|
| **Wall Height** | Every wall. Starts at 2.4 m |
| **Window Sill** | Every window. Starts at 0.9 m |
| **Height**, with walls selected | That run of walls alone. Tick it first |
| **W01 Sill**, with walls selected | That window alone. Tick it first |

Doors and windows are as tall as they are in Drift (**Height** in an opening's Inspector). One with no
height there is 2.1 m for a door or an opening and 1.2 m for a window.

## 4. Put models in place of symbols

1. Model the piece in a collection of its own, with the block's base point at the world origin.
2. Select a copy of the block in the plan. In the **Drift** tab, set **Model** to that collection.

Every copy of the block shows the model, and copies you add in Drift later do too. Each type of a
parametric block has a model of its own, so a Queen's doesn't stand in for a King. A copy whose
values you changed shows its type's model.

## 5. Change the plan

Move a wall, slide a door or add a chair in Drift: Blender follows as you work.

- **Kept:** names, materials, modifiers, heights and sills you set, and anything you add.
- **Copies** you move up or down stay at that height. One you move sideways stays there until it moves
  in Drift.
- **What you duplicate in Blender is yours.** It stays where you put it and doesn't follow Drift. A
  duplicated block copy still shows its block, model and all. To add one that follows, add it in Drift.
- **What you delete in Blender stays deleted.** **Reload All** brings it back.
- **What you convert** (lines to a curve, say) is yours from then on. **Reload All** makes the lines
  again beside it.
- **Deleted in Drift:** hidden in Blender, so an undo in Drift brings it back as it was. **Delete … Gone
  from Drift** in the Drift tab clears these out.
- **Joining or parting walls** changes which walls are one object. Each object goes on with the run
  that has most of its walls.
- **Editing by hand** the shape of walls or lines lasts until that shape next changes in Drift. Use a
  modifier for what should last.
- **Ctrl+Z in Blender** may first take back what Drift last added. That stays undone until Drift next
  changes the drawing, or until **Reload All**.

A plan waits while any part of it is open in Edit Mode, and while something is being moved or a render
runs. **Reload All**, and importing the file again, put everything back to what Drift has: copies you
moved sideways, shapes you edited and parts you deleted.

## Good to know

- Auto-reload is set for each scene, and a plan goes by the scene it is in: its **Auto-reload** and its
  unit scale.
- If you delete the **Plan** empty, import the file again: it takes up the parts that are left.
- Curved walls are cut into straight pieces of 7.5° or less.
- Wall faces have no UVs. Materials with generated or object coordinates work.
- One material covers a wall object. A second one given to some faces is lost when the walls change.
- Drift writes the file at most ten times a second, and less often in a very big drawing.
- A drawing far from its origin (site coordinates) loses precision in Blender. Draw near the origin.

## Next

[Profiles in Blender](13-profiles-in-blender.md): mouldings to run along those walls.
