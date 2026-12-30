# Profiles in Blender

**What you'll make:** a crown moulding swept along a wall and a turned vase, both drawn in
Drift and modelled in Blender. When you edit a profile in Drift, the Blender model follows as
you work.

To bring a whole plan into Blender, walls and all, see [Plans in Blender](16-plans-in-blender.md).

Time: about 15 minutes. You need Blender 5.0 or later.

## How it works

You draw each profile in Drift as a [block](07-blocks.md) and mark it as a **Blender
profile**. Drift writes the marked blocks' curves to a small file beside the drawing, when you
save and as you work. For `Trim.drift`, the file is `Trim.drift-profiles.json`.

The **Drift** add-on reads that file in Blender. Each profile becomes a curve, with
its origin at the block's base point. You then use the curve in one of two ways:

- **Sweep:** as a bevel object, for mouldings, rails and trim.
- **Lathe:** with a Screw modifier, for turned shapes such as balusters, vases and newel
  posts.

The add-on sets either up in one click.

Reload replaces only the curve's shape. The object, its position, its modifiers, its
materials, and every sweep that uses it stay as they are.

## 1. Draw the profiles

1. Start a new sketch (Ctrl+N), in **mm**.
2. Draw the moulding's section as one closed outline: lines, arcs and curves joined end to
   end. A closed area inside it, such as a round groove, becomes a hole.
3. Select it, open the **Blocks** panel and click **Make**. Name it `Crown`, then click its
   bottom-back corner as the base point (the point that will run along the wall).
4. For the vase, draw half of its outline with the axis on the left. Start on the axis at the
   bottom, go out and round the bulge, and come back to the axis at the top. Leave it open:
   don't draw the axis itself. Make it a block named `Vase`, with its base point on the axis
   at the bottom.

Construction and centre lines are left out of the profile, so use them for guides and the
axis. Points, dimensions, text and fills are left out too.

### Base points

The block's base point is the profile's origin in Blender:

- A **sweep** runs the base point along the path.
- A **lathe** spins round the base point's vertical line, so put it on the axis.

To move a base point later, select a copy and click **Set base point** in the Inspector. The
copies stay where they are on the drawing. In Blender, the curve's origin moves to the new
point.

## 2. Mark them as Blender profiles

Select a copy of `Crown`, and tick **Blender profile** in the Inspector. Do the same for
`Vase`. You can also tick it in the Blocks panel: right-click the block. A marked block's
row reads **· Blender profile**.

Save the drawing as `Trim.drift`. The status line reads *Saved Trim.drift and 2 Blender
profiles*, and `Trim.drift-profiles.json` appears beside it.

Only marked blocks are written. If you unmark them all and save, Drift deletes the profiles
file.

**File → Export → Blender profiles…** writes the same file anywhere you like.

## 3. Install the add-on

Drift brings the add-on with it. Choose **File → Export → Open in Blender** on any saved drawing:
Blender starts, and asks whether to install Drift's add-on. Click **Install**. From then on Drift
keeps it up to date: a newer Drift puts its own add-on in place of the older one the next time you
choose **Open in Blender**, without asking again.

To install it by hand instead (in a Blender that Drift doesn't start, say):

1. Download `drift_profiles-<version>.zip` from the
   [release](https://github.com/chrisplange/drift-releases/releases) that matches your copy
   of Drift. It is attached to every release.
2. In Blender, open **Edit → Preferences → Get Extensions**. Open the menu at the top
   right, choose **Install from Disk…**, and pick the zip.

The add-on is listed as **Drift**. It adds **File → Import → Drift**, and a **Drift** tab to the
3D view's sidebar (press N). A drawing dropped on the 3D view is imported too.

- Drift only updates an add-on that is where Blender keeps what is installed from a file. One you
  put anywhere else is yours to update.
- An add-on newer than your Drift is left alone.

## 4. Import

1. Drop `Trim.drift` on the 3D view, or choose **File → Import → Drift (.drift)** and pick it.
   The drawing stands for the files Drift keeps beside it. (Picking `Trim.drift-profiles.json`
   itself does the same.)
2. A dialog lists the profiles. Untick any you don't want, and choose how each is laid:
   - **XY · sweep:** flat, for a bevel object. This is the default for closed profiles.
   - **XZ · lathe:** standing up, to spin round Z. The profile's x is the radius. This is
     the default for open profiles.
3. Click **OK**.

Each profile becomes a curve object named after its block, at the 3D cursor. Sizes follow
the scene's unit scale (**Scene → Units**), so 40 mm in Drift is 40 mm in Blender.

## 5. Sweep the moulding

1. Add a path: **Add → Curve → Path**, or draw the run of wall as a curve.
2. Select the path and `Crown` together. In the **Drift** tab, click **Sweep**.

The moulding runs along the path, with the profile's base point on it and its ends closed. To
flip or turn it, rotate the `Crown` object, or set the path's **Tilt**.

With only `Crown` selected, **Sweep** makes a straight path a meter long to start from. By hand,
the same thing is the path's **Geometry → Bevel → Object**, with **Fill Caps** on.

## 6. Lathe the vase

Select `Vase` and click **Lathe** in the **Drift** tab. It adds a **Screw** modifier round Z. Raise
its **Steps** for a smoother surface.

A profile you imported lying flat is stood up first.

## 7. Change a profile in Drift

In Drift, edit `Crown` (double-click a copy) and change it: drag a point, or change a dimension.
The moulding in Blender follows within a fraction of a second. The **Drift** tab's status line says
what was updated, and when.

- Blender follows Drift from the moment you import, for each scene. To stop for a while, open the menu at
  the right of the **Drift** tab's header (the small arrow) and tick **Pause Following**. The tab then says
  **Paused**, with **Follow Drift** to go on. While paused, **Reload All** in the same menu brings everything
  up to date once, and **Reload Selected** the selected profiles.
- Drift writes the profiles file as the drawing changes, undo included, at most ten times a second.
- The drawing must have been saved once, so the file has a place beside it. The drawing itself isn't
  saved for you. If you close it without saving, Blender goes back to the saved shape.
- Only profiles that changed are loaded, so the rest of a scene isn't worked out again.
- A curve open in Edit Mode waits until you leave it. So does everything while a render runs.
- **Reload All** and **Reload Selected** also undo changes made to a profile's curve in Blender.

## 8. Sizes of one profile

If the block is [parametric](07-blocks.md) and has types, such as 3″, 4″ and 5″ crowns, they all come
with it. Select the profile in Blender and pick one from the menu under **Profile** in the **Drift** tab. Each object
keeps its own type. A copy made with Alt+D gets a curve of its own when you give it another type.

A profile is matched by its block, not its name. If you rename a block in Drift, the
Blender object is renamed too, unless you renamed it yourself in Blender.

If you delete a block, or unmark it, the Blender object stays. The Drift tab lists it under
**Not in Drift's file any more**. Mark the block again and save to bring it back.

## Good to know

- Arcs, circles and ellipses become Bézier curves, accurate to within a few millionths of
  their size.
- The add-on never reads the `.drift` file itself, only the profiles file (and the link file) beside it.
  Picking or dropping the drawing only says which files those are.
- Move or copy the .blend and the drawing together and Blender finds the file again when you open
  the .blend. If you moved only the drawing, select a profile and click the folder beside the
  file's name in the **Drift** tab to **relink** it (pick the drawing where it is now), with everything
  else that follows that file.

## Next

[Walls](14-walls.md): walls with real faces, corners and fill, drawn along a centreline.
