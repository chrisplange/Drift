# Trim

**What you'll make:** the trim of an interior elevation: casing round a door opening, a
baseboard either side of it, a chair rail and a crown. Then you'll change a profile and see the
trim follow.

Time: about 10 minutes. Start a new drawing.

![Casing, baseboard, chair rail and crown on an elevation](../images/trim.png)

## How sweeps work

A **sweep** runs a trim's section along a path and draws it as it looks from the front: a line
for each edge of the section you would see, a miter at each corner, and a line across each end.

It is one object. Its lines aren't edited one by one: change its **path** or its **profile**, and
Drift draws it again.

- The **path** can be drawn for the trim, with nothing else there: a floor line, a rail's height,
  a ceiling. It's kept as construction lines, so it can be dragged, dimensioned and related. Or
  the path can be lines that are already in the drawing, such as an opening's edge.
- The **profile** is a block: the trim's section. Across the block is the trim's face; up is how
  far it stands off the wall; the block's base point goes on the path.

## 1. A baseboard

1. Press **Shift+W** for the **Sweep** tool (in the **Build** menu, in the **Wall** tool's
   flyout on the rail, or type `SWEEP` in the command palette).
2. In the top bar's list, pick **Baseboard**. It's one of four profiles to start with, listed
   until the drawing has used them, in inches or millimetres by the drawing's units. For a plain
   board, pick **Square stock** and set its **Width** and **Thickness** beside the list.
3. Click where the baseboard starts, on the floor line.
4. Click where it ends, or type its length and press **Enter**. The trim is shown at its full
   height before you click.
5. Press **Enter** (or **Esc**) to finish.

A trim drawn from left to right stands on its path. Press **Space** to put it on the other side.

## 2. A casing

1. Pick **Casing** in the top bar.
2. Click the foot of the opening's left side, its top left corner, its top right corner, and the
   foot of its right side.
3. Press **Enter**.

Each click after the first is one undo step; **Backspace** takes the last one back. Clicking the
start again closes the trim, for a window or a panel.

If the opening is already drawn, follow it instead: press **Shift+W** until the bar shows **Pick
path**, click the opening's edge, then click the side the casing goes on. The trim follows the
lines connected to the one you click, and moves when they do. Press **Shift+W** again
(**Straight**) to go back to drawing.

**Reveal** in the top bar sets the trim back from its path: `5` leaves 5 mm of jamb showing.

## 3. A chair rail and a crown

Draw the **Chair rail** along its height, and the **Crown** from left to right along the ceiling.
Each starting profile picks its own side: a crown drawn left to right hangs below its path, the
others stand on it.

A path can turn as often as you like. Up a stair, the rail is mitered where the slope changes.

## Arcs

- **A** while drawing makes the next segment an arc: click its end, then a point it curves
  through. **L** goes back to straight. **Shift+W** switches between them too.
- Or drag at the next corner instead of clicking, to bend the segment.

Where an arc runs smoothly out of a straight run (a jamb into a round arch) there is no miter.
Where they meet at an angle the miter is curved, as it is in wood.

Trim that is too wide for a bend can't be made: Drift says so, and that segment isn't added.

## Change it

With **Select** (**S**), click a line of the trim. That picks the run you clicked; **Shift**+click
adds another, and a double-click, or a selection box, picks the whole trim.

Picked trim has handles on it:

- **A corner** goes where you drag it.
- **An end** makes a level or plumb run longer or shorter.
- **The middle of a run** moves the run sideways; the runs beside it follow. Dragging the picked run
  by any of its lines does the same.
- **The middle of an arc** bends it more or less between its ends. An arch that runs smoothly out of
  its jambs is raised instead, and stays smooth.

The edge you take hold of is the one that lands on what you snap to. Trim that
follows lines already in the drawing moves those lines. Along something that can't move by itself,
such as a wall's face or a line on a locked layer, dragging a run sets the **Reveal** instead.

To move the whole trim,
double-click it and drag a line. **Delete** takes out only the picked run: the rest stays trim.

To bring a run, or an end, flush with something else, use **Align** (**Shift+A**): click the edge
that stays, then the trim's line, or the line across its end.

The **Inspector** shows the sweep:

- **Profile** and **Type**: another section, or another size of a parametric block. Square stock has
  its **Width** and **Thickness** here. Other trim in the same stock keeps its size.
- **Edit profile**: opens the section to change it. Press **Esc** when it's done, and every sweep of
  it follows.
- **Reveal**: a value, or an expression of variables.
- **Miters**, **Cap at its start** and **Cap at its end**.
- **Other side** and **Flip profile**.
- **Detach**: plain lines that no longer follow anything.

Where a line of the trim lies on a path drawn for it, a click picks the run, and a click there
again picks the path itself, to dimension it or relate it: the trim follows.

If a change leaves the path too tight for the trim, the trim stays as it was and Drift says why.
It's drawn again once it fits.

## Your own profiles

In the list of profiles, choose **Draw your own…**. Drift opens a rectangle to begin from: the wall
is along its bottom, and the path goes at its left, where the cross is. Change it with any tool, and
press **Esc** when it's done. The view goes back to where it was.

If the section is already drawn, select it, press **Shift+W**, and choose **From picked shape**.

You can also tick **Blender profile** on any block, in the **Inspector** with a copy picked. It's then
in the Sweep tool's list. Only solid lines count: use construction lines for guides. A
smooth curve shows no line, unless it turns out of sight.

A block ticked as a profile is also written to a file beside the drawing when you save, for
[Blender](13-profiles-in-blender.md) to run along a path in 3D.
