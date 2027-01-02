# Tools

Every tool in the tool palette, with its key. Pressing a tool's key again cycles through
related tools where the table says so. The active tool's options appear in the top bar, and
its next step is always in the status bar's hint.

The palette goes **Draw**, **Build**, **Modify**, **Annotate**, like the menus. Related tools
share a place, marked by a small triangle at the icon's corner; right-click it, or hold the
button down, for the others. The place shows the one used last.

| Place | Also in it |
|---|---|
| **Rectangle** | Polygon, Slot |
| **Circle** | Ellipse, Partial ellipse |
| **3-point arc** | Tangent arc, Center arc |
| **Wall** | Walls from curves, Walls from lines, Sweep |
| **Trim** | Extend, Split |
| **Fillet** | Chamfer |
| **Linear array** | Circular array |
| **Dimension** | Level or spot |
| **Section mark** | Elevation mark, Grid line, Center mark |

Esc cancels the step in progress; pressed again, it returns to **Select**. While a block or
group is open for editing, the tools work only on what's inside it; Esc or **Finish editing**
leaves it.

## Select

| Tool | Key | What it does |
|---|---|---|
| **Select** | S | Pick, drag and box-select. Its top bar shows the **Selection filter** control (one button that opens a list of **Points**, **Edges**, **Fills**, **Areas**, **Blocks**, **Text** and **Annotations**, which combine; Alt-click or double-click one for that kind alone; **Pick everything**. **Blocks** is short for blocks and groups; Shift+Q for the same kinds in a pie, and flick to one), with the **Curve \| Chain** switch left of it (whether a click takes one curve or all it is joined to; Shift+Alt+C) and, with something picked, the selection's layer, stroke, fill, **Construction**, **Actions** and **Delete**. G moves the selection, R rotates it. See [Editing](../tutorials/04-editing.md). |

## Draw

The line, curve and shape tools' top bars start with **Geometry** / **Construction**
(Alt+C). Each tool takes typed values: the first point as X, Tab, Y; then the sizes listed below. Typed sizes
become dimensions when **Auto relations** is on.

| Tool | Key | Steps | Typed values |
|---|---|---|---|
| **Line** | L | Click point after point; Enter, Esc or right-click ends the chain. X / Y lock the segment to an axis (the coordinate base's, with one set). A switches to a tangent arc from the last point, L back to lines. | Length, Tab, angle. |
| **Pen** | P | Click for a corner point, press and drag for a smooth one (Alt while dragging breaks the handle). Click the first point to close; Enter or Esc ends an open path. Alt-click a point between two curves (one may be a line or an arc) to make it smooth or a corner. Top bar: **Curvature combs** (see [How smoothly curves meet](#how-smoothly-curves-meet)). | — |
| **Rectangle** | R | Two opposite corners. (With a selection and the **Select** tool, R rotates instead.) | Width, Tab, height. |
| **Polygon** | K | Centre, then a corner (or the middle of a side, circumscribed). X switches inscribed / circumscribed. Top bar: **Sides** (3 to 64) and **Inscribed** / **Circumscribed**. | Radius (centre to corner; centre to the middle of a side when circumscribed), Tab, sides. It becomes the construction circle's diameter dimension, or a centre-to-side distance. |
| **Circle** | C | Centre, then a point on the circle. | Diameter. |
| **Ellipse** | C, C | Centre, the end of one axis, then the other axis. | Half-lengths. |
| **Partial ellipse** | C, C, C | As the ellipse, then where it starts and ends (anticlockwise). | Half-lengths. |
| **3-point arc** | A | Start, end, then a point on the arc. | Chord length, Tab, angle; then radius. |
| **Tangent arc** | A, A | Starts from the end of a line, arc, partial ellipse or pen curve, tangent to it. Chains like a polyline; L switches to lines. | Radius, Tab, sweep. |
| **Center arc** | A, A, A | Centre, start (sets the radius), end. Move round the centre to choose the direction. | Radius, then sweep. |
| **Slot** | U | **Straight** (two end centres, then the width), **Centre** (the middle, then an end centre) or **Arc** (the arc's centre, the two end centres, then the width). U again cycles; also in the top bar. | Length, then width. |
| **Point** | V | Click to place a point. | X, Tab, Y. |
| **Text** | Shift+T | Click where the text starts (its baseline), or in an existing text, and type. Return starts a new line; Esc or a click away finishes. Top bar: **Height** (on paper; new text is that at the annotation scale). | — |
| **Fill / hatch** | H | Click inside a closed area to fill or hatch it with the style in the top bar. Alt+click a fill to pick up its style. The Rectangle, Polygon, Circle, Ellipse, Slot and Pen tools' bars have a **Fill** switch that fills closed shapes as they are drawn, in the same style. See [Fills and hatches](../tutorials/06-fills-and-hatches.md). | — |

## Build

Walls, trim, doors and windows, and blocks. **Join walls**, **Unjoin walls**
and **Explode walls** are in the **Build** menu; **Walls from curves** and
**Walls from lines** (walls found in an imported plan's pairs of face lines) are in the
**Wall** tool's flyout too.

| Tool | Key | What it does |
|---|---|---|
| **Wall** | W | Click the centreline corner by corner; back in the first corner closes a ring, Enter or Esc ends. Starting or ending anywhere in another wall joins it (in its corner: an L; along it: a T; along the run itself: a T into itself); other geometry is only snapped to. The preview shows the join before you click. W again (or A / L mid-run) switches to arcs (the end, then a point it curves through); drag at the next corner to bend the segment; Space steps the orientation (Left face → Right face → Centre); Backspace takes the last segment back. Top bar: **Thickness** (with presets), **Left face** / **Centre** / **Right face**, **Straight** / **Arc**, **Fill**. See [Walls](../tutorials/14-walls.md). Typed: Length, Tab, angle. |
| **Sweep** | Shift+W | Trim along a path, as it looks from the front, with its miters: a baseboard, a chair rail, a crown, a casing. Click point by point; nothing need be there first. Back on the start closes it; Enter or Esc ends. Shift+W again (or A / L mid-run) switches to arcs (the end, then a point it curves through), and between runs to **Pick path**: click a line or curve that is there, then the side the trim goes on. Drag at the next corner to bend the segment; Space puts the trim on the path's other side; Backspace takes the last segment back. Top bar: the **profile** (the drawing's, **Square stock** with its **Width** and **Thickness**, one to start with, **Draw your own…**, or **From picked shape**) and its type, **Reveal**, **Straight** / **Arc** / **Pick path**, **Left** / **Right**, **Flip**, **Miters**, **Caps**. See [Trim](../tutorials/17-trim.md). Typed: Length, Tab, angle. |
| **Opening** | Shift+O | Hover a wall: the door, window or cased opening shows cut into it, centred on the pointer and kept clear of the corners; click to place (the tool stays in hand). Space steps through the four ways it opens (hinge left or right, into the room or out). A picked opening slides along its wall when dragged, and flips by its two arrows. Top bar: the drawing's **size set** (US imperial or generic metric), the **family** and **type** (named by its leaf; the wall is cut to its rough opening), the **Opening** width (any width will do), and the way it opens. See [Doors and windows](../tutorials/15-openings.md). Typed: offset from the nearer corner, Tab, width. |
| **Place block** | I | Copies of the block picked in the **Blocks** panel follow the pointer; click to place. R turns the next copy 90°, X mirrors it. |

## Modify

| Tool | Key | What it does |
|---|---|---|
| **Move** | G | Moves what is picked (dimmed with nothing picked). From the palette it starts where the pointer last was on the canvas; X / Y lock an axis, type dX Tab dY, B picks the base point. Rest on a straight line and press X again to go along it, or Y again to go square to it. Dragging the selection with the mouse shows how far it has moved and takes a typed distance towards the pointer (or along a locked axis). |
| **Rotate** | R with a selection | Turns what is picked: type an angle, B picks the pivot, R again rotates by reference. |
| **Trim** | T | Click a piece to remove it, up to the curves that cut it; or drag across pieces to trim several. |
| **Extend** | E | Click near the end of a line or arc to lengthen it to the next curve. |
| **Split** | — | Click a curve where it should be cut in two (a circle or ellipse into halves). |
| **Fillet** | F | Click a corner where two lines or arcs meet (or an existing fillet), move to size it, click to apply; or type the radius. Moved past the most the sides have room for, the size holds at that most; applied there, the fillet takes the shorter side whole and runs on to the next side (two fillets on one side meet). A side taken whole goes, along with which way it ran (lines kept parallel or square to it stay so to each other); a leader pointing at it moves onto the arc. If anything else is measured or related to it or to its corner, or a centre line or other annotation refers to it, it stays as a construction line instead, so those dimensions, relations and annotations still hold (the status bar says which annotation kept it). Where the arc runs on into the next curve, or along a side kept as construction, it stays tangent to it; when that already sets the arc's size (a round end on a plate whose height is measured), its radius is made driven, so the arc follows the plate when a dimension changes instead of kinking. Re-sizing a fillet stops short of taking a side. Shift+click several corners, or pick a shape first, and one size rounds them all in one undo step. F again switches to **Chamfer**. |
| **Chamfer** | F, F | As the fillet, several corners too; type the distance, Tab for a second distance (one corner at a time). |
| **Offset** | O | Click a curve (its connected chain is taken too), then the side; or type the distance. The result is one offset with one distance that follows its source; drag a piece or type into its dimension to change it; Detach (Inspector) makes plain curves. |
| **Mirror** | M | Pick geometry or block copies first; then click the line to mirror it about, or click two points for a temporary axis: a click anywhere on a line uses the line, and a click off any line starts the axis (snaps apply, the second point may snap anywhere, a line's end or midpoint included, the result previews while you pick the second point, Esc cancels, and no line is left behind). About a line, the copies of curves are held symmetric; block copies are placed mirrored. |

With two or more closed shapes picked, **Modify → Combine** and the quick bar have **Add**, **Subtract**, **Intersect** and **Divide**: see [Combine shapes](../tutorials/04-editing.md#combine-shapes).

## Annotate

| Tool | Key | What it does |
|---|---|---|
| **Dimension** | D | Click geometry, then place the label; the kind follows what you clicked and where the label goes. Top bar: **Single** / **Chain** / **Baseline** / **Along wall** / **Angle (3 points)**, **Overall**, **Show dimensions**, **Show relations**. See [Constraints and dimensions](../tutorials/02-constraints-and-dimensions.md). On a sheet's tab it makes a reference dimension that belongs to the sheet and reads the model's true size through the view you click in: see [Notes and dimensions on the sheet](../tutorials/10-sheets-and-output.md#notes-and-dimensions-on-the-sheet). |
| **Note** | N | Click for a note, or click geometry first for a leader to it, and type on the canvas. Return adds a line; Esc or a click away finishes; Ctrl+B, Ctrl+I and Ctrl+U make the part selected bold, italic or underlined, or the whole note with nothing selected. Double-click a note to type in it again. On a sheet's tab it makes a note that belongs to the sheet, its leaders tied to the model through a view; its text is typed on the sheet the same way. |
| **Keynote** | — | On a sheet's rail: choose a keynote from the drawing's list, click what it is about, then where it goes. See [Keynotes](../tutorials/10-sheets-and-output.md#keynotes). |
| **Center mark** | — | Click a circle or arc for a centre mark; then another circle, arc or point for a centre line between them. Two lines give a centre line midway. |
| **Section mark** | — | Two clicks for the cutting line, with a lettered flag at each end. Shift+click between them adds a corner to jog the line through; Backspace takes it back. X / Y keep it to an axis. |
| **Elevation mark** | — | Click where it goes, then towards what it looks at. X / Y keep it to an axis; Alt allows any angle. |
| **Grid line** | — | Two clicks for a center line with its name in a bubble (A, B, … or 1, 2, …). X / Y keep it to an axis. |
| **Level or spot** | — | Click a point or a line, then where the text goes: its height above a datum. Space switches to its coordinates, or to a line's slope. |
| **View** | — | Drag a rectangle, or click two corners: a view of the model with that crop, at the last view's scale, to place on sheets. It's picked, with its grips, to name and reframe. See [Sheets and output](../tutorials/10-sheets-and-output.md#3-draw-a-view-on-the-canvas). |

## Tools started from panels

| Tool | Started from | What it does |
|---|---|---|
| **Calibrate underlay** | **Layers** panel, **Calibrate…** | Two points on the underlay, then the real distance between them. |
| **Move underlay** | **Layers** panel, **Move…** | A point on the underlay, then where it goes. |
| **Base point** | **Blocks** panel, **Make** or **Set base point** | Click the block's base point; Enter keeps the centre. |

## Commands without a tool

Some actions work on the selection instead of being tools: scale (the transform box's
handles), duplicate (Shift+D), group (Ctrl+G), make block, explode, linear
and circular arrays (the **Inspector**'s **Array** section, previewed on the canvas until
applied; they repeat picked block copies, texts and notes too), arrange (Ctrl+] and Ctrl+[), clear relations and dimensions, check
sketch (**Inspect → Check sketch…**), **Select overlapping curves**, **Simplify** (cleans up
faulty geometry, as below), **Join corners** (an area
fill's corners that touch but aren't one point), **Even curvature** (below), **Edit fill** (a shape's fill on its own),
**Detach offset** and **Detach sweep** (an offset or trim as plain curves that no longer follow), and **Join walls**,
**Unjoin walls** and **Explode walls**.

A DXF, DWG, PDF or SVG imported as geometry is simplified as it arrives, as an undo step of its
own after the import's (so **Undo** gives the file as drawn): each kind of fault is mended in
turn on the canvas, its originals fading out, and the panel described below opens. A file with
nothing wrong shows nothing. A file drawn in pieces that only a wider tolerance mends comes in
as drawn, and the panel opens to offer **Repair**. **Preferences → Editing → Simplify files as they are imported**
turns this off.

**Simplify** (command palette) cleans up the picked curves, or the whole drawing when nothing
is picked, in one undo step: a curve with no length or drawn twice goes; lines along each
other, lines that carry straight on end to end, and arcs of one circle become one; a run of
even segments round a circle becomes an arc or a circle; a run of segments along any other
smooth curve becomes a few Bézier curves through its corners; ends that miss each other by a
hair meet, an end that stops just short of a curve is put on it, and curves that meet a
degree or two off smoothly (an arc drawn a little off the lines it rounds) are made to meet
smoothly. A drawing that is the same
on both sides of a horizontal or vertical line is kept so: both halves get the same curves and
meet on that line. A panel at the top right of the canvas then says what each of these did, with a switch
for each and a **Tolerance** slider (how far apart is the same place): change one and the
drawing follows, still as one undo step. **Repair** is for a drawing or block made in another
program, whose curves come as hundreds of short lines with ends that miss: it sets a tolerance
wide enough to mend them (a thousandth of the drawing's size, at most 1 mm), removes points
nothing uses, and looks a little farther (three tolerances) for the few ends that still meet
nothing; **Reset** goes back. While Repair would do more than has been done, the panel
says how many curves it would leave. **Keep** closes the panel; **Use as drawn** undoes the
Simplify. A circle whose points were written to few decimals is only recognised with the
tolerance raised to cover the rounding. What it changed stays on the canvas as it was, dashed
in amber with a dot at each end, until the drawing changes again, so every difference can be
seen; **Show original** in the panel, or **Show original geometry** in the command palette,
hides it and brings it back. **Reduce to outline** (in the panel, or in the command palette;
OUTLINE) is for a thing drawn in more detail than a block wants, such as a light fitting with
every rib of its shade: it leaves the picked curves, or the whole drawing, as their silhouette
and the lines between their large parts. Closed areas smaller than a fiftieth of the whole, or
long and thin, become one with their neighbours, and loose strokes go unless they are long. Gaps
in what is left are closed (an end that meets nothing is joined to the nearest curve within a
twentieth of the drawing's size), so that the outline is an area to fill. It
removes drawn detail, as an undo step of its own; Simplify first, so that outlines are closed.
Its panel has a **Detail** slider, from only the largest parts (areas over a fifth of the whole)
to nearly everything (areas over a two-hundredth): let it go and the drawing follows, still as
one undo step. **Reset** is the usual, **Keep** closes the panel, **Use as drawn** undoes it. **AI Assist**, here
and in the Simplify panel, is for a result that isn't what you wanted: it hands the job to an AI
assistant connected to Drift (see [AI assistants](../ai/assistants.md)). Drift keeps what was
tried for the assistant and copies a few words to the clipboard; paste them into the
assistant's chat and say what you want different. Curves become one only on the same layer with the same look, line kind, group and
shape. A curve with a relation, dimension or note on it, a wall, an array, an offset, and
anything on a locked or hidden layer is left as it is. The status bar says what was done and
how far anything moved. A coarse polygon (fewer than 16 sides to a turn) stays a polygon, and
a spline or ellipse drawn in segments stays segments.

Every tool and command is in the **Draw**, **Build**, **Modify** and **Annotate** menus (on the
canvas it works on, the model or a sheet), with its key,
and in the command palette (Ctrl+K). With the **Select** tool and nothing in progress, Enter
or Space repeats the last one.

![The Modify menu: Move, Rotate, Scale, the arrays, offset and the curve edits](../images/menu-modify.png)

## How smoothly curves meet

With **View → Curvature combs** on, a picked pen curve or ellipse shows a comb: quills on the
outside of the bend, as long as the curve is tight there. Arcs and circles picked with one of
those show theirs too; on their own they don't. Where the curve starts to bend the other way
the comb crosses to its other side, and a small ring marks the place.

Where a curve with a comb meets one other curve, a tag says how smoothly they run on:

| Tag | What it means | The combs there |
|---|---|---|
| **G0** | They meet at a corner. | Point different ways |
| **G1** | They run on in one direction. A line into a tangent arc is G1. | Step from one height to another |
| **G2** | They have the same curvature too. | Meet at one height |
| **G3** | The curvature changes at the same rate as well. | Meet with no corner |

Pick just the point where they meet, and the **Inspector**'s **Joint** says the same, with the
radius on either side.

To make a corner G1, pick the point and add **Smooth** (or **Tangent**, where one of the curves
is a line or an arc), or Alt-click it with the Pen. The relation stays on the drawing.

To make it G2, pick the point, or the curves that meet, and choose **Even curvature** (on the
bar by the pick, in **Modify**, or in the command palette). It moves the handles beside the
point until the curvature matches, once: no relation is stored, so moving a handle later can
put it off again. The point itself stays, and so do lines, arcs, fixed or dimensioned
handles and the curve you picked last. Where the curves can't match, Drift says why and changes nothing.
