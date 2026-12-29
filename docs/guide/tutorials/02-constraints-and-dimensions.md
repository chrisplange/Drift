# Constraints and dimensions

**What you'll make:** a 100 × 60 mm rectangle that is fully defined: it can't move or stretch
unless you change a dimension. You'll then ask for one dimension too many and see how Drift
handles it.

![The finished rectangle, fully defined: white, with two dimensions and a fixed corner](../images/dims-fully-defined.png)

Time: about 15 minutes.

## The idea

A sketch in Drift is held in shape by two kinds of constraint:

- **Relations** say how geometry relates: horizontal, vertical, parallel, perpendicular,
  tangent, equal, coincident, concentric, collinear, coradial, midpoint, on curve,
  symmetric, fix, and corner (kept by a fillet or chamfer, see
  [Editing](04-editing.md#fillet-and-chamfer)).
- **Dimensions** give sizes: lengths, distances, radii, diameters and angles.

Each point or curve can move in a number of ways, its **degrees of freedom** (DOF). Each
constraint takes some away. When none are left, the sketch is **fully defined**. Drift
solves the constraints continuously: drag something and everything connected follows,
keeping every constraint true. Arcs you aren't dragging by an end keep their size where
they can, so dragging a fillet's centre carries its lines and any concentric round along. A
drag that would turn an arc inside out, crush it to a point or close it into a full circle,
or put a tangent curve on the other side of its line, stops at the last shape that works
instead; an arc never grows to follow. Moving curves whose points are held on another curve
carries that curve along when nothing holds it and the move can't be made otherwise.

You don't have to fully define a sketch. Under-defined geometry is fine for exploring; it
just means some things can still move.

## 1. Draw a rectangle and read its status

1. Start a new sketch (Ctrl+N).
2. Press R and click two opposite corners.
3. Press Esc.

![A rectangle drawn with the Rectangle tool: blue, with 4 DOF free](../images/dims-under-defined.png)

The rectangle is blue (under-defined), and the status bar says **4 DOF free**: it can move
left-right and up-down, and stretch in width and height. The small symbols on its sides are
its relations: **—** for horizontal and **|** for vertical. The Rectangle tool adds those
for you.

Try dragging a corner with the **Select** tool. The rectangle stretches but stays
rectangular. Ctrl+Z puts it back.

**View → Free directions** draws small arrows showing which way each point can still move.

## 2. Add dimensions with the Dimension tool

1. Press D for the **Dimension** tool.
2. Click the bottom side, a little away from its middle. (Clicking right at the middle of a
   line picks its midpoint instead; that's useful later.)
3. Move the pointer below the rectangle and click to place the label.
4. A value field opens on the canvas with the current length selected. Type `100` and press
   Enter. The rectangle stretches to 100 mm.

   ![The Dimension tool: the value field open with 100 typed](../images/dims-smart-dimension.png)

5. Click the left side, click to the left of it to place the label, type `60` and press
   Enter.
6. Press Esc.

The status bar now says **2 DOF free**: the size is set, but the rectangle can still slide
around.

The Dimension tool works out the kind of dimension from what you click:

| Click | You get |
|---|---|
| A line | Its length. |
| A circle | Its diameter. |
| An arc | Its radius. |
| Two points | The distance between them: aligned, horizontal or vertical, depending on where you place the label. |
| Two lines | The angle between them, or the distance between them if they run alongside each other (within 1° of parallel). |
| A point and a line | The distance from the point to the line. |

A point can also be a line's midpoint: click near the middle of the line.

For an angle with no lines to click, or one past 180°, see
[An angle by three points](#an-angle-by-three-points).

After you click the geometry, you can click other geometry to change the dimension before
you place it.

## 3. Fix a corner

1. Press Esc to go back to the **Select** tool.
2. Click the lower-left corner point.
3. In the **Inspector**, under **Add relation**, click **Fix**.

   You can also right-click the point and choose **Add relation → Fix**, or use the
   relations pie (below).

The rectangle turns white and the status bar says **Fully defined**. A ground symbol marks
the fixed point.

Fix works on any picked geometry (a line, an arc, a circle, several things) and pins it where
it is, adding only what still lets it move: one end of a line fully, then whatever is left of
the other, perhaps just its x or y, or nothing if the line's length and direction already
place it. Fix never over-defines a sketch. If nothing is left to pin, it says the geometry is
already fully defined; if pinning it would contradict a relation or dimension (the sketch isn't
solved as it stands), it names that relation. Once the geometry is pinned, **Fix** shows as on
in the relations pie, and choosing it there again takes the pins off.

## Adding relations

There are three ways to add a relation to what you've picked. Each offers only the
relations that fit the selection (for two lines: parallel, perpendicular, equal, collinear
and so on).

- **The Inspector's Add relation buttons.**
- **The right-click menu's Add relation submenu.**
- **The relations pie.** Hold Q, flick the pointer towards a relation and let go. Or tap Q
  and click one. Each relation always sits in the same place (horizontal to the right,
  vertical up, parallel, tangent and smooth upper right, and so on), so you learn the flicks.
  While the pie is open you can also press a relation's letter, shown on it: Q then H for
  horizontal, V vertical, L parallel, P perpendicular, E equal, F fix, M midpoint,
  C concentric, R coradial, T tangent, S symmetric, I coincident, N collinear, O on curve, G smooth.

![The relations pie for two picked lines, with Parallel highlighted](../images/relations-pie.png)

In the pie, a relation that's already on the selection is lit, and choosing it takes it off.
Ones that don't fit are dimmed. One that would over-define the sketch says so before you
choose it.

To pick two things, click the first and Shift+click the second.

The one you pick last is the **active** one, drawn with a heavier highlight. A relation keeps
it exactly where it is and brings the others to it: pick the line to turn, then the line it
should be perpendicular to; pick the points to move, then the point they should meet at. If
the others can't get there on their own (they're fixed, say), the relation is solved as if
nothing were active, and everything it relates can move. Shift+click something already
picked to make it the active one instead. A box pick has no active element, and neither do
relations made by scripts or the AI tools; then everything the relation names moves a
little. (Walls keep moving together for now.)

Tangent works between a line, circle or arc and a circle or arc anywhere, and between a
line or arc and a partial ellipse or pen curve where the two meet at an end: it keeps one
carrying on along the other there.

## Keep or Once

The relation buttons on the quick bar and in the Inspector have a switch before them:

- **Keep** adds the relation, and it holds from then on. Drift starts with this.
- **Once** moves what you picked into place and stores no relation. It stays on until you switch
  back.

Alt+click on a relation does the other one for that click. **Fix** is always kept.

**Keep** puts the relation on every line you picked. If you picked a whole rectangle and a line,
**Parallel** makes all four sides parallel to it, and the rectangle goes flat. Pick only the side you
mean, or use **Once** to turn the whole shape by it.

The right-click menu and the relations pie follow the switch too. With **Once** on, the menu says
**Relate once**, and the pie takes no relation off, except Fix. In the pie, Alt does nothing.

With **Once** on, the one you pick last stays where it is, drawn with a heavier highlight. One undo
takes the rest back:

- A whole chain, picked by Tab and a click, moves as one shape and keeps its size. It goes by the
  edge you clicked. A closed group or a wall does the same.
- One curve, or one side of a shape, moves alone, and what it joins stretches. If the side turns and
  relations hold the shape square, or as a slot, the shape turns with it and keeps its size.
  Where another side is held level or fixed, the shape can't turn: it bends instead.
- **Horizontal** and **Vertical** turn every line you picked, the last one too. Each keeps its
  length, and joined lines stay joined: a run that carries on becomes one straight run.
- **Coincident** puts points in the same place, but doesn't join them.
- **Equal** and **Coradial** change the size. In a shape, only the side you clicked changes.
- **Symmetric**: the line stays, and so does the point you picked last. The other point goes to
  its mirror image.
- Walls take only Horizontal, Vertical, Parallel, Perpendicular and Collinear. To put things flush
  with a wall's face, use [Align](04-editing.md#line-things-up-with-align).

After a box pick nothing was picked last: Shift+click the one that should stay, on the edge to go
by. If you hit the wrong edge, Shift+click another.

If a relation, a Fix or a dimension holds something where it is, nothing moves and the status bar
says why.

## Automatic relations

With **Auto relations** on (its switch in the status bar, or Shift+Alt+R), Drift adds relations as you draw: horizontal and
vertical for straight lines, coincident where you snap to a point, on curve where you snap
to a curve, midpoint where you snap to a midpoint, tangent for tangent arcs, and so on. The
modify tools (trim, fillet, offset, mirror…) add theirs too.

Turn it off to draw plain geometry with nothing attached. Relations and dimensions you add
yourself are never affected.

## Auto merge

**Auto merge** (its switch in the status bar, or Shift+Alt+M) decides whether points join.
With it off, the default, a point you drag onto another point is only placed there: the two
stay separate points, and nothing ties them together. A line or arc drawn from or to another
shape's point gets a point of its own there too. A line still closes its own loop when you
click back on its first point.

With it on, a point dropped on a point becomes one shared point with it, and lines and arcs
drawn on a point share it, so the shapes move together. The snap marker fills in and says
**Join** before you let go.

Hold **Ctrl** as you drop or click to do the opposite of the switch for that one time.

Points on different layers never join. A line drawn onto another layer's point, or a point
dropped on one, snaps there but stays its own point; with automatic relations on, a
Coincident relation holds the two together.

### Weld points

To join points that are already apart, pick them and weld them:

- **1** (Weld to active point): pick the points, the one to keep last. The others move onto
  it and become that one point.
- **Shift+1** (Weld at centre): the picked points meet halfway, at the middle of where they
  are, and become one point.

Either is one undo step. The two ends of one line or arc can't be welded, since the line
would shrink to nothing. Points on different layers aren't made one: they move together and
a Coincident relation holds them there.

## Edit a dimension

- **Change its value:** double-click the label and type. Any expression works: `60 + 15`,
  `2in`, or a variable name (see [Parameters](03-parameters.md)).
- **Move its label:** drag it.
- **Pick it:** click the label. The **Inspector** shows its text and display
  settings (see [Annotation](09-annotation.md)). Delete removes it.
- **Sizes in the Inspector:** a picked line's **Length**, or a circle's **Radius** and
  **Diameter**, can be typed into. If a dimension drives that size, the dimension changes.
  If not, one is added (with **Auto relations** off, the size just changes).

Alt+D hides or shows all dimensions and notes; Alt+R does the same for relation symbols.
While they're off, a chip in the status bar says so: click it to show them again.

## 4. Ask for one dimension too many

The rectangle's top side must be 100 mm, because the bottom is 100 mm and the sides are
vertical. Dimension it anyway:

1. Press D and click the top side, then place the label above.

Drift doesn't add a dimension that would over-define the sketch. Instead it asks:

![The prompt: This dimension over-defines the sketch](../images/dims-driven-prompt.png)

2. Click **Add as reference**.

A **driven** (reference) dimension shows a measurement but doesn't constrain anything. It's
grey with its value in parentheses, like `(100)`, and it updates as the geometry changes.
(The parentheses are a setting of the drawing: **File → Drawing settings… → Drafting → Values →
In brackets**. They start off in the Architectural style, as on architects' drawings.)

The prompt's other choice, **Swap**, makes the new dimension the one that drives and turns
the dimension in its way (here the bottom's 100) into a reference, in one undo step: type
the new value and the reference follows it. When several dimensions are in the way, the
prompt lists them to pick from; the picked one is highlighted on the canvas.

To switch a dimension between driving and driven, pick it and use the **Driven (reference)**
checkbox in the **Inspector**, or the **Ref** toggle in the **Relations** list. A reference
made driving where it would over-define the sketch gets the same prompt, with **Swap**.

## When a sketch is over-defined

Drift refuses a relation or dimension that conflicts with others, that adds nothing new,
or that would collapse geometry (a line both horizontal and vertical), and says why in a
message at the bottom of the canvas.

If a sketch does end up conflicting (for example after an import or an edit elsewhere),
the curves involved turn red and the status bar says **N conflicting**. To fix it:

- **Remove a relation:** click its symbol on the canvas to pick it, and press Delete. Or
  pick the geometry and use the **×** beside the relation in the **Inspector**'s list.
- **Make a dimension driven** with the **Driven (reference)** checkbox.
- **Clear everything on the selection:** pick the geometry and use **Clear relations** or
  **Clear dimensions** (in the **Inspector**, the right-click menu or the command palette).
  That removes every relation or dimension on those curves and their points, including
  ones that tie them to geometry you didn't pick. Shared corners stay joined. It's one undo
  step.

## Chains, baselines and overall dimensions

For a row of dimensions, set the Dimension tool's mode in the top bar:

- **Single** (default): one dimension at a time. After a horizontal or vertical dimension,
  Shift+click more points to continue the row.
- **Chain**: after the first dimension, each point or line you click adds the next
  dimension along the row. A line counts from its nearer end; parallel lines (such as wall
  faces) can be clicked anywhere along them, and the chain runs from line to line.
- **Baseline**: each dimension is measured from the same base, each a step further out.
- **Along wall**: a whole row in one go. Click a wall, then click beside it; Shift+click more
  walls first for rows along them all: see
  [Dimension a wall with openings](15-openings.md#dimension-a-wall-with-openings).
- **Overall** (with **Chain** or **Along wall**): an overall dimension is added outside the
  row, as a reference.

An empty click, Enter or Esc ends the row. B switches between chain and baseline while you
go. Dimensions in a row that would over-define the sketch become driven automatically.

![A chain of three dimensions along four walls, with the overall (60) as a reference](../images/chain-dimensions.png)

## An angle by three points

Set the Dimension tool's mode to **Angle (3 points)** in the top bar.

1. Click the corner. A click on a line takes its nearer end (not near its middle).
2. Click a point on the first side, then one on the second.
3. Click inside the angle to place it, or outside for the rest of the turn.
4. Type a value from 0° to 360°, and press Enter.

The second side turns about the corner, with what is joined to it, and keeps its distance. If
it can't move, the first side turns. Drag either side and the other swings round with it.

To show the rest of the turn later, right-click the dimension and choose **Dimension the other
angle**. Nothing moves. (It is off while a formula sets the value.)

This angle can't use points of walls, offsets, arrays or block copies. Use **Single** there,
and click two lines.

## Keeping dimensions tidy

Drag a dimension's number to move it. Near another dimension that measures the same way
(both horizontal, say), it snaps level with that one's line, and a dashed guide shows
which. Hold Ctrl to place it freely.

To line up several at once, Shift+click them, then right-click and choose:

- **Align dimensions:** the parallel ones go on the first one's line.
- **Space dimensions evenly:** three or more stacked ones are spaced evenly between the
  outermost two.

Both are in the command palette too. Dimensions measuring another way are left as they
are.

## What you learned

- Relations and dimensions take away degrees of freedom. The status bar counts what's left,
  and colours show it: blue (free), white or black (fully defined), red (conflicting).
- D dimensions whatever you click; where you place the label decides the kind.
- Q opens the relations pie; the **Inspector** and right-click menu offer the same.
- An extra dimension becomes driven instead of over-defining the sketch.

## Next

[Parameters](03-parameters.md): drive dimensions from named variables, and switch between
options.
