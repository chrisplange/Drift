# Doors and windows

**What you'll make:** doors and windows in the walls of a small room: one placed by
pointing, one at a typed distance from a corner, a pair of windows. Then you'll slide one
along its wall, flip its swing, resize it, and see what happens to openings when their wall
changes.

Time: about 10 minutes. Start from the room in [Walls](14-walls.md), or draw four walls.

## How openings work

An **opening** (a door, a window, or a cased opening with no leaf) belongs to a wall. It
cuts the wall: the faces stop at its two **jambs**, and the wall's fill goes round it.
Its **symbol** (a door's leaf and swing, a window's frame, glass and sill) is drawn at the
wall's thickness, so a door in a 6″ wall and one in a 4½″ wall each fit their wall.

An opening has two widths:

- the **opening**: the cut in the wall (for a door, its rough opening);
- the **leaf**: what the symbol draws (for a window, its nominal size).

A door is named by its leaf (`3′0″ × 6′8″`) and cuts its rough opening (2″ wider and 2½″
taller). The types come from the drawing's **size set**: **US (imperial)** for drawings in
feet and inches, **Generic metric** for metric ones (leaves of 700 to 1000 mm, windows on a
300 mm module). You can pick another set for a drawing, and type any width: a size that isn't
in the list is never a problem.

The opening moves with its wall. Drag the wall's corners, move the wall or change its
thickness and the cut and the symbol follow.

## 1. Place a door

1. Press **Shift+O** for the **Opening** tool (in the tool palette under **Build**, in
   the **Build** menu, or type `DOOR` in the command palette).
2. In the top bar, pick **Door – Single Swing** and a type, for example `3′0″ × 6′8″`.
3. Hover a wall. The cut and the door show where it would go, centred on the pointer and kept
   clear of the corners. The readout shows its distance from the nearer corner.
4. Press **Space** to step through the four ways it can open: hinge right or left, swinging
   into the room or out of it. The top bar shows which.
5. Click to place it.

The tool stays in hand for the next one. Each opening is one undo step.

## 2. Place one at a distance from a corner

1. Hover the wall near the corner you want to measure from.
2. Type the distance (for example `1'6"`): it is from the nearer corner's face to the
   opening's near jamb.
3. Press **Tab** to type its width too, if it isn't the type's, then **Enter**.

## 3. Windows

1. In the top bar, pick a window family, for example **Window – Double Hung**, and a type
   (`3050` is 3′0″ wide by 5′0″ tall).
2. Hover the outside wall. For a window, **Space** chooses which face is the room side (where
   the stool line is); the sill goes outside.
3. Click to place it, and again for a second one.

## 4. Change an opening

Click a door's leaf, swing or jamb to pick it. On the canvas you see its
[temporary dimensions](05-temporary-dimensions.md): its **width**, and its distance each way
along the wall. Click a value to type a new one. There are two **flip arrows** too:

- the arrow across the wall flips the side it opens to;
- the arrow along the wall moves its hinge to the other jamb.

**Drag** the picked opening to slide it along its wall. It stays clear of the corners and
of other openings, and snaps to the middle of the segment.

The **Inspector** shows the same and more:

- **Offset** and **Width**: type a length or a variable's name (a width from a variable
  follows it). The width grows about the opening's middle; the leaf keeps its frame.
- **Height** and **Leaf** (read only): the type's height, and the leaf width when it differs
  from the opening.
- **Sill**: how far over the floor the opening starts, a length or an expression of variables. Left
  empty, a door or a plain opening stands on the floor, and a window's sill isn't known. With
  the sill and the height known, **Head** says how high the top is. Pick several openings to give
  them one sill.
- **Opens**: the four ways round; **Flip hinge**, **Flip side**, **Centre** and **Delete**.
- **Size set**: which sizes this drawing uses (also on the tool's bar).

**Delete** removes the opening and the wall closes up behind it.

### Hold it with a dimension

A dimension from one of an opening's jambs holds the opening at that distance. Make one with
the lock beside a temporary dimension (step it to a jamb first), or with the **Dimension**
tool: click a jamb's corner, then

- the face of a wall that crosses or meets this one,
- the end of the wall or a corner of its face, or
- a jamb of another opening.

Type a value into it, with units or a variable as in any dimension, and the opening slides to
suit. It then keeps that distance: stretch the wall, move the wall it is measured from or
make that wall thicker, and the opening goes with it. Between two openings, the dimension
holds the one you picked first, and it follows the other; openings held one from the next
move together.

A dimension across an opening's two jambs holds its **width**. Typing into it resizes the cut
(from the jamb another dimension holds, else about the middle), and the Inspector's **Width**
shows the same value.

What to expect:

- One dimension holds where an opening is, and one its width. A second is added as a driven
  dimension (in parentheses), and the status bar says which dimension already holds it.
- An opening a dimension holds doesn't slide by a drag, the arrows, **Centre** or the
  Inspector's **Offset**: change the dimension, or pick it and tick **Driven (reference)**.
- A value the wall has no room for is refused, and nothing changes. If a later change leaves no
  room (the wall it is measured from moved too far), the opening stays where it is and the
  dimension becomes a driven one, with a notice.
- Dimensions only hold openings in straight walls, and only measure to walls and openings,
  never to sketch lines. From an opening's middle there is nothing to dimension.

![A door picked: the arrows to flip it, and its Offset, Width, Height, Leaf and Opens in the Inspector](../images/opening.png)

## Dimension a wall with openings

One row, corner to jamb to jamb to corner:

1. Press D and choose **Along wall** in the top bar. Tick **Overall** to add the whole length
   outside the row.
2. Click the wall.
3. Move to the side you want to measure and click where the row goes.

The row runs along the face on that side: inside a room it stops at the inner corners, outside
at the outer ones. A wall that meets that face splits the row too. It's one undo step, and the
row stays picked, so dragging one of its lines moves them all. On a sheet it works the same,
through the view you click in.

To dimension several walls together, in rows as on a plan's outside:

1. In **Along wall**, tick the rows you want: **Openings** (every jamb), **Wall faces** (the
   walls' corners and the walls that meet them, past the openings) and **Overall**.
2. Click the first wall, then Shift+click the others in line with it. Shift+click one again to
   leave it out. Shift+click only takes walls and lets them go; it never places the rows.
3. Click beside them, without Shift. The rows step outwards from where you click, the overall
   last.

If two or more walls are picked when you take the tool, they are taken already, and the status
bar says so: click beside them to place their rows, or click one wall to dimension it alone.

The rows run along the first wall. When they are horizontal or vertical, a wall that carries
on from them off their line counts too: one of another thickness, or one past a step. Some
walls are left out, and the status bar says how many and why: a wall across the first, a
curved one picked with the rest, a wall alongside the row (the far side of a room, which
wants rows of its own), and on a slant one whose face isn't in line with the first's. A row
that would only repeat the one before isn't made. All the rows are one undo step.

These dimensions only measure: they follow the wall and its openings, and don't move them. To
move an opening, pick it or the piece of wall beside it and type into its
[temporary dimensions](05-temporary-dimensions.md). Curved walls can't be dimensioned this way.

## When the wall changes

- **Moved, stretched or re-thickened:** the opening keeps its place along the wall, measured
  from the end of the segment it is nearer. One [held by a dimension](#hold-it-with-a-dimension)
  keeps the dimension's distance instead.
- **Split** (Inspector, **Split after**) or **joined**: each opening goes with the part of the
  wall it is in.
- **Deleted:** its openings go too, and a notice says so. Undo brings them all back.
- **Exploded:** the wall becomes plain lines, and so does each opening's symbol.
- **Copied:** the copy has the openings too.

To put marks on a sheet as notes you can move, use
[Tag all](10-sheets-and-output.md#tags).

If a change leaves an opening where it can't be cut (across a corner, or with another wall
teed into it), the wall is drawn whole there and a notice says which opening doesn't fit.
Slide it clear and it cuts again.

## Rooms

A room is an area with a name. Pick **Room** beside **Opening** on the tool rail (or in the
**Build** menu) and click inside walls: the area is measured to their faces, and doors and windows
don't open it. Type its name in the Inspector; new rooms are numbered on from the last.

Move a wall and the area follows. Take one away and a room with nothing closed round it keeps its
name, with a dash for its area. If two rooms end up in one space, the first made has the area.

For an open plan, tick **Drawn lines bound it** and draw a line where one room ends and the next
begins. Where there are no walls at all, lines bound a room without being asked.

The label on the canvas is to work by and doesn't print: click it to pick the room, double-click it
to type its name. On a sheet, **Tag all → Rooms** labels them, and **Table → Area schedule** lists
and totals them ([Sheets and output](10-sheets-and-output.md#tags)).

## Next

Annotate the plan: [Annotation](09-annotation.md), then put it on paper with
[Sheets and output](10-sheets-and-output.md). Or stand it up in 3D: [Plans in Blender](16-plans-in-blender.md).
