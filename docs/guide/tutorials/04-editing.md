# Editing

**What you'll do:** work on the example plate and a rectangle of your own: pick things in
different ways, move and turn them with typed values, scale with handles, and reshape
corners and outlines with the modify tools.

Time: about 20 minutes. Each section stands alone.

Open the example (**File → Open example**) to follow along. It's an unsaved copy, so you
can't harm it.

## Select

With the **Select** tool (S, or Esc from any tool):

| To | Do this |
|---|---|
| Pick one thing | Click it. |
| Add to the selection | Shift+click. |
| Toggle in or out | Ctrl+click. |
| Pick everything inside a box | Drag from left to right (a window selection). |
| Pick everything the box touches | Drag from right to left (a crossing selection). |
| Pick a line's midpoint | Click near the middle of the line. |
| Pick everything (that the selection filter lets through) | Ctrl+A. |
| Clear the selection | Esc, or click empty canvas. |

Clicking inside a fill or hatch picks it; inside a filled shape it picks the shape with its
fill, and a double-click (or **Edit fill** on the right-click menu) picks the fill alone.
Clicking inside an empty outline picks nothing, so
a box selection can start there. (To pick a closed area and measure it instead, turn off
**File → Drawing settings… → Closed areas and fills → Pick an area only where it is
filled or hatched**; it is saved with the drawing.
A picked area shows its area, perimeter and centroid in the **Inspector**.)

### Selection filter

The **Selection filter** sits at the right end of the top bar, whatever the tool, after a funnel:
what the Select tool picks, **All** by default. Click it for the kinds of thing, each with its glyph and name, and
turn any off, in any mix, as with the selection filters in AutoCAD, Rhino or Vectorworks:

| Kind | Picks |
|---|---|
| **Points** | End points, centres and standalone points. A centre is picked only while it shows: when its arc or circle is picked, or hovered (it stays shown while the pointer moves in from the curve towards it). With **Edges** off, a box takes every point inside it. |
| **Edges** | Lines, arcs, circles, ellipses and curves (and the relation symbols on them). |
| **Fills** | Solid fills and hatches. With **Edges** off, a click inside a shape picks its fill without its outline. |
| **Areas** | Empty closed areas (to measure or fill them), when **Pick an area only where it is filled or hatched** is off in **File → Drawing settings…**. |
| **Blocks & groups** | Copies of blocks, and groups with **Edges** off. A group is always picked whole; double-click it to pick its lines one by one. |
| **Text** | Sketch text. |
| **Annotations** | Dimensions, notes, centre marks, and section and elevation marks. |

- **Alt-click** or **double-click** a kind to pick only that kind.
- **Pick everything** turns every kind back on.
- While the filter is narrowed, the bar's control names it in the accent color ("Edges", or
  "3 kinds"), the status bar says so, and the
  **Select** tool in the tool palette has a small funnel; hover over it to see what is picked.
- A click or box that hits only kinds the filter leaves out says so ("Fills are filtered
  out · Selection filter: Edges only"). Click that message to pick everything again.

![Select picking edges only: a box takes just the curves inside it, and the Select tool shows the funnel](../images/pick-filters.png)

**Shift+Q** opens the Selection filter pie at once: the seven kinds and **All** in a ring
around the pointer, the kinds picked now lit. Hold Shift+Q, move towards one and let go to pick
only that kind (**Edges** is to the right, **All** at the top); flick to **All** to pick
everything again. Tap Shift+Q, or let go in the middle, and the ring stays open: click kinds,
or press the letter shown on each (E for **Edges**, A for **All**), to turn each one on or off,
then Shift+Q, Esc or a right click to close it. Clicks made with Shift+Q still held count
too, and letting go then just closes the ring.

![The Selection filter pie, held open with Text and Annotations turned off](../images/selection-filter-pie.png)

The filter applies to clicks, boxes, hover and Select all (Ctrl+A). It isn't saved with the
drawing. The command palette has each one too (Ctrl+K, "Selection filter: Fills only", "Pick
everything").

### Text and annotations in a selection

A box picks text, dimensions and annotations as well as geometry, as in AutoCAD:

- A window (dragged left to right) takes a dimension when all of it is inside the box: its
  number, its dimension line and its extension lines. A note, callout or mark is taken when
  its text, leaders and lines are all inside, and a text when its whole outline is.
- A crossing box (dragged right to left) takes anything it touches.

![A window round a room picks its sides, its dimension, the note and the text](../images/select-mixed.png)

Shift+click adds a dimension, note or text to what is picked; Shift+drag adds a whole box.
Ctrl+drag toggles what's in the box: picked things are let go, the rest are picked, and
nothing else changes. What is picked as a whole goes as a whole, even where it reaches outside
the box: a wall, an opening, a group, an offset, and a filled shape (its fill and every side;
Shift adds just the sides in the box and the fill).
With a mix picked, the **Inspector** sums it up ("4 lines · 1 dimension · 1 note · 1 text")
and shows where the annotations appear. What you do then acts on all of it:

- **Delete** removes all of it, as one undo step.
- **Move** (G, dragging, the arrow keys) and **Rotate** (R) take the text and annotations
  along. A note keeps its leader's tip on the geometry it points at; its text moves. Centre
  marks follow their geometry, and dimensions always do.
- **Mirror**, **Shift+D** and **Ctrl+C / Ctrl+V** copy them with the geometry. Mirrored text
  still reads forwards, and a mirrored section mark looks the other way. A copied section or
  elevation mark is a new mark, not linked to the original's view.
- **Array** copies texts and notes at every step with the geometry, moved or turned the
  same way (as plain copies, which don't follow the originals).

### Chains with Tab

Hover over a curve and press Tab. The whole chain it belongs to (curves on the same layer joined end
to end)
is highlighted, as in Revit. Click to pick the chain; Shift+click adds it, Ctrl+click takes
it away. Press Tab again to go back to the single curve.

To have every click take the whole chain, set the **Curve | Chain** switch to **Chain**. With
**Select** in hand it is on the top bar, just left of the **Selection filter** (in a narrow window with
something picked, it is one button). **Shift+Alt+C** switches it too, as do **Edit → Click picks whole
chain** and **Preferences → Editing → Click picks**. The chain lights up as you point at any curve of it, and a click, Shift+click, Ctrl+click or
right-click there takes all of it. A corner, or the middle of a line, is still picked on its own.
For the one curve, press Tab and click, or double-click it. Dragging a side then moves the whole
shape: to stretch the shape by a side, or to re-size a fillet by its arc, take that one curve
first, then drag it. A line's [temporary dimensions](05-temporary-dimensions.md) show when it is
picked on its own, so take the one curve for those too. Take it before you add a relation as well:
with the switch on **Keep**, a relation goes on every line of a chain you picked, so Parallel would
flatten a rectangle. **Once** turns the shape whole instead (see
[Keep or Once](02-constraints-and-dimensions.md#keep-or-once)). Walls, offsets, arrays and closed
groups pick as they always do.

With nothing under the pointer, Tab widens the current selection to whole chains.

## Move with G

The plate is fully defined, so its geometry can't move. Draw something free to move: press
R and click two corners beside the plate, then press Esc.

1. Drag a box round the new rectangle, from left to right, to pick its four sides.
2. Press G. The rectangle follows the pointer.
3. Press X to lock the move to the X axis (Y for the Y axis).
4. Type `10` and press Enter. The rectangle moves exactly 10 mm.

Without an axis lock, type the X offset, Tab, then the Y offset. Press B to choose a
different base point first: click a point (it snaps), then move. Click or Enter places; Esc
or a right-click cancels. Snapped and typed moves land exactly.

### Moving along a slanted line

X and Y can follow a line of the drawing (local coordinates) instead of the global ones. To move something 10 mm along a
slanted wall:

1. Press G, then rest the pointer on the wall until it lights up.
2. Press X. The move locks to the global X axis, and the hint offers **X again: along the line**.
3. Press X again to go along the wall (Y twice goes square to it). Small X and Y axes appear on
   what you are moving, at its base point, turned to match the wall. Distances are from where it
   started.
4. Type `10` and press Enter.

Press the same key once more to let go. A line you only pass over changes nothing: X, Y and
typed offsets stay global until you press the key again. A positive distance goes the way the
small axes point; a negative one goes back. Any straight line will do, in a block or an underlay
too, as long as it isn't part of what is moving. It works when dragging with the mouse as well.

To keep a faint outline where things started while you move, rotate or scale them, turn on
**Preferences → Editing → Show where a move, rotate or scale began**.

To follow another line instead, let go, rest on that one and press the key twice. A base point
picked on a line (B, then a click on it or on its end) counts as resting on it, whether it is
part of what is moving or not.

For several moves the same way, set a coordinate base. Pick a straight line, a wall or a block
copy, then right-click it and choose **Set as coordinate base** (also in the **Object** menu).
Shift+B does the same. If a click picked a whole chain, the side you clicked is the base. Or Shift+right-click the line, wall or block without picking it: what
you have picked stays picked, and the same on empty canvas clears the base. (**Preferences →
Input** turns the click off.)
Moves then follow it with nothing to rest on, until you click **Base at 36.87°** in the status
bar, or choose **Clear coordinate base**. Its axes stay on what you picked, with a ring and dot marking the exact point, and dim while X and
Y follow something else. A block copy gives its own turn, so a turned chair can slide along its
own side: pick it, **Set as coordinate base**, G, X. Without a lock, type the distance **Along**
the base, Tab, then the distance **Across** it. With a base set, X pressed again goes along a line
you rest on, for that one move. It isn't saved with the drawing, and the arrow
keys keep to global coordinates.

The Line, Wall, Section, Elevation and Grid tools follow the base too: after the first click, X
goes along it and Y square to it, a typed length goes exactly that way, and the same key again
lets go. With automatic relations on, a line is also held parallel or square to the line you
picked. Until you press X or Y, drawing is as ever, and a typed angle is always measured from the
global X axis.

A line's axes last for that move only, and nothing ties what moved to the line. With smart guides
off, only a coordinate base or a base point picked on a line changes X and Y.

The move starts from the point of the selection nearest the pointer: an end, a middle or, with
several things picked or a group, their **Centroid**. While you choose a base point with B, the
centroid is marked and snaps too, for R and S as well. It is the area's own centroid for one closed
outline, and otherwise the middle of the box around everything picked.

G moves a line picked by its midpoint too, from the midpoint.

### Moving a picked area or hatch

A picked hatch (or area) moves with its outline: press G, or drag inside it. Lines that
aren't part of it but share a corner with it, like a wall running on past a room, behave
according to **Auto relations**:

- **On:** the joins hold, so those lines stretch to follow.
- **Off:** the outline lets go of them. They stay where they are and the join is split.
  One Ctrl+Z puts it back, joined.

Picked lines moved on their own always stretch the lines joined to them.

Other ways to move:

- **Drag** picked geometry. Drop an end point on another point to join them. The status bar
  shows how far it has moved; type a distance and press Enter (or let go) to move it exactly
  that far towards the pointer (a negative distance goes the other way). X or Y while
  dragging locks the drag to that axis, as in a G move (press it again to unlock); once
  locked, a typed distance goes along the axis. Moved by a typed distance, an end point isn't
  joined to a point it is let go over.
- **Arrow keys** nudge the selection one grid step; Shift+arrow, ten.
- **Inspector fields:** type a new **Start**, **End**, **Center** or **Position**. The
  geometry moves as far as its relations let it.

## Duplicate, copy and paste

- Shift+D duplicates the selection in place and starts moving the copy, as in Blender.
- Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste. Paste lands under the pointer and goes
  straight into a move. Ctrl+Shift+V pastes in place. Copies keep their relations and
  dimensions, and the clipboard works between Drift windows.
- A dimension set by a formula (`w`, `W/2`) is pasted or duplicated as its value, no longer
  linked, as in SolidWorks: the copy is a dimension of its own. Mirror and the arrays keep
  the formula, so their copies follow the original.
- A wall's thickness, an opening's width or position and an offset's distance keep their
  formula when this drawing's variables give the same size, as in the drawing it came
  from. Otherwise (the variable is missing here, or has another value) the copy keeps the
  size it had and drops the link, and Drift says which formulas it dropped.
- Esc (or a right-click) during that move removes the copy again instead of leaving it
  stacked on the original; Redo brings it back. A click or Enter places it.

## Rotate with R

1. Pick the rectangle you moved.
2. Press R. The guide shows the pivot (the middle of the selection), where you started and
   the angle so far.
3. Move the pointer round. Multiples of 15° stick as you pass them.
4. Type `30` and press Enter for an exact turn, or click.

![The rotate guide, here on the plate's four bolt holes: the pivot, the reference and the angle readout](../images/rotate.png)

Press B to pick a different pivot; it snaps to points and the grid. Esc or a right-click
cancels. While turning, snapping onto a point gives the exact angle to it.

### Rotate by reference

To turn an edge onto a line, as AutoCAD's Rotate → Reference does:

1. Pick the geometry and press R.
2. Press B and click the pivot, for example the corner the edge starts from.
3. Press R again and click the reference: the edge's other end, or any point along it.
4. Move to the target line and click when the pointer snaps onto it. The edge turns to meet
   it.

A typed angle turns that far from the reference.

Quarter turns are exact. A turn by another angle removes horizontal and vertical relations
inside the selection, and Drift says so. Geometry held in place by its relations (like the
plate's holes) can't be turned. Without a selection, R is the Rectangle tool.

## Line things up with Align

**Align** (Shift+A, or in Mirror's flyout on the rail) puts edges flush with another edge, or
parallel to it, without adding a relation between them:

1. Click the edge that stays. It is tagged **Stays**.
2. Click each edge to line up with it. A ghost shows where it will land, and the label says what
   moves.

What you had picked stays lit, and so does the whole of what a click would move. The edge
that stays is lit in yellow, and the rest of its shape faintly.

A block copy, a group or a closed shape moves whole, and keeps to its side of the line. **Side**
in the tool's bar moves only the side you click, stretching the shape. **P** switches between
**Flush** and **Parallel**, **Space** flips to the other side of the line, and **Tab** steps
through edges lying on each other. Ctrl+Z takes the last one back and keeps the edge you're
lining up with. Esc lets go of it, and Esc again leaves the tool.

With things already picked, pick the line that stays last, switch the quick bar to **Once**, and
click **Collinear** to put the others flush with it, or **Parallel**. Pick whole shapes with Tab and
a click: a side clicked on its own moves alone, and stretches its shape. (See
[Keep or Once](02-constraints-and-dimensions.md#keep-or-once). Block copies take no relations:
use Align for those.)

## Space things evenly with Distribute

Pick three or more objects: curves, closed shapes, groups, block copies, texts or walls. Then
choose **Distribute** on the quick bar, in the right-click menu or in the **Object** menu:

| Choose | To |
|---|---|
| **Horizontal centers**, **Vertical centers** | Space the objects' centers evenly between the outermost two. |
| **Horizontal gaps**, **Vertical gaps** | Make the gaps between the objects equal, between the outermost two. A wall is measured to its faces. |
| **Set gap…** | Type the gap. The leftmost or topmost object stays, and the others follow it. A negative gap overlaps them. |

It is one undo step, and adds no relation. Curves that are joined, or that a relation or
dimension keeps from sliding apart in that direction, move as one object. One side of a closed
shape stands for the whole shape.

If one of the objects can't get to its place, nothing moves and Drift says why: a relation holds
it, its layer is locked, or it is a wall that would come off a wall it ends on. The same goes for
gaps that would make the objects pass each other, as when you pick a frame along with what is
inside it: pick just the contents, or space the centers.

## Scale with the transform handles

Pick two or more curves, one closed curve (a circle, an ellipse or a closed pen curve), or a picked area with
the **Select** tool. A box with handles appears round them. One open curve (a line or an
arc) has no box: drag its own grips instead.

![A picked rectangle with its transform box: corner and side handles](../images/transform-handles.png)

| Drag | To |
|---|---|
| A corner handle | Scale. |
| A side handle | Stretch in one direction. |
| Just outside a corner | Turn the selection about the box's middle. |

While dragging:

- Shift keeps the shape (scales evenly).
- Ctrl scales about the middle instead of the opposite corner.
- Alt scales the dimensions too.

Without Alt, dimensions and relations hold: a dimensioned width stays as it is while a free
height stretches. With Alt, every driving length entirely inside the selection takes its
new, scaled value; one that was an expression becomes a plain value. The width and height then
step through round sizes, finer as you zoom in; turn that off with **Edit → Preferences… →
Drawing aids → Round sizes when scaling with dimensions (Alt)**. Each scale is one undo step.

One picked circle:

- Its box sits a little further out, so its edge still resizes it: drag the edge to change
  the radius, or a handle to scale.
- Every handle scales it evenly, so it stays a circle. A side handle grows it both ways.
- If its radius or diameter is dimensioned, the box leaves it as it is, and the status bar
  says so. Hold Alt to scale the dimension with it, or type a new value in the dimension.
  The same goes for anything else whose size is held by its dimensions.

## Trim, extend and split

- **Trim** (T): click a piece of a curve to remove it, up to the curves that cross it. Pick
  curves first, then press T (or E for Extend): only those curves cut (or are reached); with
  nothing picked, every curve counts. Or
  drag across several pieces: the drag leaves a trail and trims everything it crosses.
  A whole circle or ellipse must be crossed in two places to trim a piece of it. Hovering
  one crossed only once rings the one crossing; use Delete to remove it all.
- **Extend** (E): click near the end of a line or arc to lengthen it to the next curve.
- **Split** (no key: right-click **Trim** in the tool palette, or use the top bar's
  **Trim** / **Extend** / **Split** switch): click a curve where it should be cut in two. A
  circle or ellipse becomes two halves.

These work on lines, arcs, circles, ellipses and pen curves. With **Auto relations** on,
the pieces stay related (a split line's parts stay collinear; trimmed ends stay on the
cutting curve).

## Combine shapes

With two or more closed shapes picked, the quick bar under them has four **Combine** buttons;
the same commands are in **Modify → Combine** and the command palette (UNION, SUBTRACT and
INTERSECT find them too):

- **Add** makes the shapes one.
- **Subtract** cuts the others out of the bottom one, the one drawn beneath. To cut the other
  way, send the shape to keep to the back first (**Object → Arrange → Send to back**). That
  works within a layer. When the shapes are on different layers, the one on the lower layer in
  the **Layers** panel is the bottom one: drag the layers there to reorder them, or put the
  shapes on one layer (**Layer** in the **Inspector**) and then send the one to keep to the back.
- **Intersect** keeps only what is in all of them.
- **Divide** parts them wherever their outlines cross; each part is a closed shape of its own.

A closed shape is a rectangle, a circle, an ellipse, a closed run of lines, arcs or pen curves,
or a closed area of the sketch. Pick an area by its fill or by all of its curves. A click inside
an area with no fill or hatch picks nothing, unless **Pick an area only where it is filled or
hatched** is turned off (**File → Drawing settings… → Closed areas and fills**). Areas that share a side, such as two rooms and the wall line between them, can be picked
together by their curves: every curve picked must be an edge of one of them from end to end. If
one runs on past the area, trim it first, or fill the areas and pick the fills. The result is
ordinary curves on the bottom shape's layer, with its look and its fill: arcs stay arcs, and
pen curves stay pen curves. Each command is one undo step.

A side the result keeps whole keeps its relations and dimensions. Those on curves that were cut
or removed go, and the status bar says how many. Those on a corner the result still has stay with
that corner; a dimension there that the others already imply is kept as a reference.

A result with a hole is a group, so a click picks the outline and the hole together, and the two
count as one shape when you combine them with something else. Ungroup it to work on them apart.

A room between walls, or the area inside an offset, can be combined when it is picked by its fill
or by a click inside it (see above). The result gets lines of its own, and the wall or the offset
stays as it was, even on a locked layer. The result never goes on a locked layer: if the walls of
the bottom shape are on one, it goes on the layer of that shape's fill, or, with no fill, on the
current layer. The lines of a wall or an offset can't be combined themselves, as they follow
something else, and nor can a block copy: explode the wall or the copy, or detach the offset,
first.

## Fillet and chamfer

1. Draw a rectangle (R and two clicks).
2. Press F for the **Fillet** tool.
3. Click a corner. Move the pointer inwards: the fillet passes under the pointer, sized in
   round steps (hold Alt for any size).

   ![Sizing a fillet on a rectangle's corner](../images/fillet.png)

4. Click to apply it. Or type a radius and press Enter.

A second click without moving reuses the last size. Esc or a right-click cancels.

Press F again for the **Chamfer** tool. Type its distance, and Tab for a second distance.

Several corners at once: Shift+click corners to add them (Shift+click again takes one out),
or pick a shape (or its sides, or its area) before pressing F: all its corners are in the
set. Click one of them and size it, or just type the size and press Enter: every corner gets
the same fillet or chamfer, in one undo step. If one of them hasn't room, nothing changes:
that corner is marked and the status bar says what size fits them all. Esc clears the set; a
right-click leaves it (for the canvas menu). A chamfer on several corners takes one distance.

A fillet or chamfer takes the look of the corner's lines: round a corner of construction
lines and the arc is construction too.

Dimensions and relations survive a fillet or chamfer. If anything is measured to the corner
(a width, say) or relates it, the sharp corner stays as a small construction point where the
two lines would meet, held there by a **Corner** relation. The dimension keeps measuring to
it, so the shape still follows its dimensions and variables. A midpoint or an equal length on
a side that was cut short still measures the side from corner to corner. A fully defined
sketch stays fully defined after a fillet, since (with **Auto relations** on) the fillet's
radius is dimensioned. A
chamfer adds two freedoms, its two cut lengths, until you dimension them.

A fillet as big as the shorter side takes that side whole and runs on to the next one (two
fillets on one side meet). The side goes, and a leader pointing at it moves onto the arc. If
something is measured to the side or its corner, or a centre line or other annotation refers
to it, the side stays as a construction line instead, and the status bar says so. The arc
stays tangent where it runs on into the next curve, so the outline never kinks there. When
that already sets the arc's size (fillets meeting round the end of a plate whose height is
measured), its radius becomes driven, shown in parentheses: change the height and the round
end follows it.

A fillet or chamfer that's already there can be resized: click it with the same tool, or
drag a fillet's arc with the **Select** tool. Its lines keep their directions. To put the
sharp corner back, right-click it and choose **Remove fillet** or **Remove chamfer**.

## Offset and mirror

- **Offset** (O): click a curve. Its whole connected chain is picked. Click the side to
  offset to, or type the distance and press Enter. Corners rejoin. Any kind of curve
  offsets: lines, arcs, circles, ellipses, pen curves and chains that mix them.
- An offset is **one object with one distance**. Its curves are made from the source and
  **follow it**: move a corner of the shape you offset, or change a variable that drives it,
  and the offset moves with it. The distance shows as one dimension, on the curve you
  clicked; double-click it and type a new value (or an expression of your variables) to
  move every piece at once, or drag any piece of the offset. The drag goes in round steps
  that suit the zoom and the drawing's units (1, 2 or 5 mm and so on, or fractions of an
  inch), as a fillet's does; hold Alt to place it freely. The Inspector shows the distance
  too, with **Show distance** when the dimension was deleted.
- Clicking a piece picks the whole offset. Its curves can't be trimmed, filleted, moved or
  related on their own (the offset would only make them again): edit the source instead,
  or **Detach** the offset (Inspector, or the palette) to turn it into plain curves that
  keep their look and no longer follow. Copying, duplicating, mirroring or arraying an
  offset together with its source gives an offset that follows the copy; an offset copied
  without its source gives plain curves.

  ![An offset picked: its pieces follow the rectangle, and the Inspector shows its Distance and Detach](../images/offset.png)

- **Mirror** (M): pick the geometry first with **Select**, press M, and click the line to
  mirror about. The copies are held symmetric to the originals. Picked block copies get a
  mirrored copy on the far side, in the same undo step. With no line to mirror about, click
  two points instead. A click anywhere on a line uses the line, so start the axis off any
  line (a loose point, a centre, empty space); the second point may snap anywhere:
  the mirror previews while you pick the second point, Esc cancels, and no axis is drawn.
  With no line to be symmetric about, copies made about two points take the relations and
  dimensions among the mirrored geometry; relations to anything outside the selection aren't
  copied. A fixed point stays fixed, at its image. About a level or plumb axis a fully
  defined shape stays fully defined. About a slanted axis its shape is kept (level and plumb
  sides become parallel and square to each other) but it may be free to turn.

A group copied whole, by Mirror, Copy and Paste, Shift+D or an array, gives a new group of
the copies, named after it ("Panel" → "Panel 2"). Part of a group copies as loose objects.

## Arrays

Pick geometry, then choose **Modify → Linear array…** or **Circular array…** (or click
**Linear array** in the tool palette, or open **Array** in the **Inspector**). Pick
**Linear** or **Circular** at the top of the section:

- **Linear:** a **Direction** (0° is to the right), and two of these:
  - **Spacing:** a **Count**, and one **Every** so far.
  - **Length:** a **Count**, spread evenly **Over** a length, from the first to the last.
  - **Fill:** as many as it takes to fill the length evenly, **At most** so far apart (studs
    at most 16″ apart, say).

  Tick **Clear gap between copies** for a spacing that is the gap left between them, not the
  distance from center to center.
- **Circular:** a **Count**, an **Angle** and a center (**Center X**, **Center Y**). 360°
  spreads the copies evenly round the circle.

Tick **Second direction** to repeat the whole row, for a grid. It has its own fields: how many
**Rows**, how far apart, and the **Angle** to the first direction (90° for a square grid,
anything else for a slanted one).

The count includes the original. The copies show on the canvas as a preview, and follow every
change to the fields as you type. Nothing is added to the drawing until you click **Apply** (or
press Enter), and then the whole array is one step to undo. **Cancel** or Esc leaves the drawing
as it was.

The fields take expressions and units (`W/3`, `3 m`, `45°`), the count too:
`ceil(Width / (16in)) + 1`. (Put a length you divide by in brackets.) A field that doesn't work
out turns red (point at it to see why), and the preview stays as it last was.

### Set it on the canvas

Click **Set on canvas**. The pointer carries the array's base point: from the base point to the
pointer is the spacing, and the copies follow as you move. Click to set it.

- Snaps work, so a copy can land exactly on something drawn. Near an eighth of a turn the row
  sticks to it; hold Alt for any direction.
- Type a value and press Enter for an exact spacing; the pointer gives the direction.
- **Tab** switches to the whole length: the last copy lands on the pointer.
- **B** picks another base point, such as a corner. The array keeps it.
- For a circular array, click its center.

### Tie it to a point

Drop a circular array's center on a point of the drawing, such as a circle's center, and it stays
on that point: move the point and the array follows. The last copy of a row does the same, so the
row always ends exactly there; press **Tab** first, or drag the square handle. A grid has one for
each direction.

- A row tied by its end is set by its length. Its count, or the most its spacing may be, is still
  yours.
- Hold Ctrl to place it on the point without tying it. With **Auto relations** off, nothing is
  tied.
- The **Inspector** says what is tied, with a button to untie it. Typing another length, direction
  or center unties it too.
- Points on an array's copies can't be tied to.

### Along a path

Pick geometry, choose **Modify → Path array…**, and click a line or a curve. The copies go along it
and the curves that share its end points, as far as there is one way to go; the preview shows them before you click. The original stays
where it is. It is matched to the nearest place on the path, and every copy lies to the path as it
does there, so posts drawn beside a road stay beside it.

- **Spacing** sets a count and how far apart, measured along the path. Copies that don't fit are
  left off, and come back if the path gets longer.
- **Evenly** spreads a count over the whole path; **Fill** takes as many as it needs to keep the
  spacing at or under what you say.
- **Turn with the path** is on to start with. Off, every copy stays the way the original is.
- **Other way** goes along the path in the other direction.
- **Pick path** chooses another path.

The copies follow when you move, reshape, split or round the path. Lines you join to it later aren't
part of it: use **Pick path** to take them in. If you delete part of it, the copies go on along the
part the original is at; if you delete all of it, they stay as ordinary geometry.

### Change it afterwards

The copies follow the original: edit it, round its corners, change its fill or its color, and
every copy changes. Pick any copy to pick the array. The **Inspector** shows its settings, and
each change is one step to undo. Picking the original shows them too.

**Linear**, **Circular** and **Path** at the top change the kind. Go back to a kind the array was
before and it is as you left it: its count, spacing and direction, its center, its expressions,
ties and dimensions. Drift remembers this until you close the drawing. A circular array that was
never a row starts as a level one.

A picked array has handles: a ring at the first copy's base point (drag it for the spacing), a
square at the last's (drag it for the length), or a cross at a circular array's center. A grid
has the same two for its second direction, at the first copy of the second and last rows. Dragging
one of the first direction's round turns the whole grid (but rows tied to a point stay on it).

Tick **Dimension the spacing** in the **Inspector** to show it on the drawing, beside the row.
Double-click the dimension to type another value or an expression, and drag it where you want it.
For a row set by its length it shows the length, and a grid has one for each direction.

A circular array has **Dimension the angle**, which shows the whole angle it covers. Round the full
circle it is **Dimension the angle between copies**: type 45° for eight copies. An angle that doesn't
come round evenly is refused.

To move, turn or scale the whole array, pick the original with the copies. Moving the original
alone moves a row with it, but a circular array keeps its center, and an end tied to a point stays there. Copies can't be edited or
related on their own: click **Detach** to make them all ordinary geometry.

### One copy by itself

Double-click a copy to open its array. A click then picks one copy (Shift adds another), and a
box picks the copies it touches or holds. Esc picks the whole array again.

- **Leave out**, or Delete, leaves the copy's place empty. It stays empty when the count or the
  spacing changes. With the array picked, a plus marks each empty place: click it to put the
  copy back, or click **Put back** in the **Inspector** for all of them.
- **Detach copy** makes the copy ordinary geometry, to edit by itself. The others go on
  following the original.

To edit a block that is arrayed, double-click a copy of it twice: into the array, then into the
block.

Arrays of walls, and of anything with texts or notes picked with it, are plain copies that don't
follow the original. So is an array of another array's copies. The status bar says so when you
make one.

![A linear array previewed: the copies drawn as a preview, the Inspector's Array section with Apply and Cancel](../images/array-preview.png)

## Groups

- Ctrl+G groups the selection; Ctrl+Shift+G ungroups. (Also in **Edit** and the top bar's
  **Actions** menu.)
- Clicking any member picks the whole group, and moves and turns take it together.
- Double-click a group to edit inside it: members pick one by one, and anything you draw
  joins the group, and tools (trim, box picks, Select all) see only what's in it; snapping
  still sees the whole drawing.
  A click outside does nothing; press Esc, or **Finish editing** in the **Inspector**, to
  leave.
- The **Inspector** shows a picked group's name (rename it there), member count,
  **Edit in place**, **Ungroup** and **Make block** (see
  [Groups and blocks](07-blocks.md#groups-and-blocks): a group is one thing; a block is a
  thing you reuse).

## Delete and undo

- Delete (or Backspace) deletes the selection. A fill goes with its boundary.
- Ctrl+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes. The **Edit** menu names what it will undo.

## What you learned

- Click, Shift, Ctrl and box selection; filters; Tab for chains.
- G moves and R rotates, with X / Y locks, typed values and B for the base point or pivot.
  R again rotates by reference.
- The transform box scales and stretches; Alt scales the dimensions with it.
- T, E, F, O and M trim, extend, fillet, offset and mirror; Split is in the Trim flyout and the
  **Modify** menu; arrays are on the tool palette, in the **Modify** menu and the
  **Inspector**, and preview until you apply them.

## Next

[Temporary dimensions](05-temporary-dimensions.md): set distances between lines the way
Revit does.
