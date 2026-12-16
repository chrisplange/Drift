# Your first sketch

**What you'll make:** an 80 × 50 mm plate with a 20 mm hole in the middle, and a 50 mm line
above it. Along the way you'll use snapping, typed sizes, Alt for free placement and the
X / Y axis locks.

![The finished sketch: a line, a rectangle and a circle, with their dimensions](../images/first-sketch.png)

Time: about 10 minutes.

## Before you start

Start a new sketch (Ctrl+N, or **New sketch** on the start panel). Check that
**Auto relations** is on: its switch in the status bar at the bottom (a corner with a square
mark) is highlighted. It is by default; Shift+Alt+R turns it off and on.

The sketch is in millimetres unless you chose **Imperial** on the start panel. The status
bar's units menu (it shows **mm**) switches units at any time without moving anything; see
[Units](../reference/units.md).

## Draw a line, locked to the X axis

1. Press L (or click **Line** in the tool palette).
2. Click on the canvas to place the start point, somewhere above and left of the origin.
3. Move the pointer to the right. A preview follows it, and a label beside the pointer shows
   the length (**L**) and angle (**A**).
4. Press X. The line locks to the X axis: it stays level wherever the pointer goes, and the
   hint in the status bar says so. (Y locks it upright. Press the same key again to unlock.)
5. Type `50`. The digits go straight into the **Length** field beside the pointer; you don't
   need to click anything first.

   ![Drawing a line locked to the X axis with 50 typed as its length](../images/first-line.png)

6. Press Enter. The line is placed, exactly 50 mm long, in the direction of the pointer.
7. The Line tool carries on from the end you just placed, so you can draw a chain. Press Esc
   to stop the chain. (Enter or a right-click also finishes it.)

The line gets a dimension (the **50** above it) and a horizontal relation (the small **—**
symbol). Typed sizes become dimensions, and the axis lock adds the matching horizontal or
vertical relation. That's what **Auto relations** does. With it off, the same steps draw a
plain line with nothing attached.

> **Typing values.** Typing starts as soon as you press a digit, `.`, `-`, `(` or `=`. Tab
> moves to the next field (for a line: **Angle**), Backspace deletes, Enter applies and Esc
> stops typing. Units work anywhere: `2in`, `25mm`, `1'-6"`, `30deg`. A bare number is in
> the sketch's display unit.

## Draw a rectangle with typed sizes

1. Press R for the Rectangle tool.
2. Click where the first corner goes. Click near (−40, −25): the pointer's coordinates are
   in the status bar's bottom left. Don't worry about being exact.
3. Move the pointer up and to the right. The direction you point is the direction the
   rectangle grows.
4. Type `80`, press Tab, and type `50`. The preview shows the rectangle at that size.

   ![The Rectangle tool with 80 and 50 typed for the width and height](../images/first-rectangle.png)

5. Press Enter.

Typing works for the first point too: before the first click, type the X coordinate, Tab,
the Y coordinate, and Enter.

The rectangle comes with horizontal and vertical relations on its sides, and dimensions for
the width and height you typed. It's still blue: nothing says where it is yet. You'll pin
it down in the next tutorial.

## Draw a circle on the origin

1. Press C for the Circle tool.
2. Move the pointer to the origin, where the red and green axes cross. A ring appears when
   the pointer snaps to it. Click.
3. Move outwards, type `20` (the diameter) and press Enter.
4. Press Esc to go back to the **Select** tool.

Pressing C again, while the Circle tool is active, switches to the Ellipse tool, and again
to Partial ellipse. A works the same way for arcs (3-point, tangent, centre), F for fillet
and chamfer, and U for the three kinds of slot.

## Snapping and inference

As you draw, the pointer snaps to what's near it, and a marker shows what it found:

- **End points, centres, midpoints and quadrants** of curves.
- **A point along a curve** (nearest-on-curve).
- **The origin.**
- **The grid**, if **Snap to grid** is on (Shift+G, or the status bar). Along a curve the
  pointer then goes in grid steps, to where the curve crosses the grid.

Snapping onto an existing point with the **Line** or an arc tool connects to it: the two
curves share that point. Snapping onto a curve or a midpoint keeps the new point there with
an **On curve** or **Midpoint** relation (when **Auto relations** is on). A closed shape
(rectangle, polygon, circle, ellipse, slot) or a pen path is different: snapping places it
exactly there, but its points stay its own, so moving it later leaves the other shape alone.
To join shapes, add a **Coincident** relation, or trim them into each other.

**Smart guides** help you line things up. Rest the pointer on an existing point for a moment
and a small **+** marks it. Then move away: a dashed guide appears when the pointer is level
with it or straight above or below it. A point you click on while drawing is marked at once,
and the start of the chain you're drawing always counts. Up to five points are marked; rest on
a **+** again to drop it. They all go when you finish, cancel or change tools. These guides add
no relation. Where a guide, or the line you're drawing level or plumb,
meets a curve, another guide or an angle step, the point goes exactly there.

**Rest on a line** a little longer and it lights up: a guide, its **Extension**, then runs on
past its ends, at whatever angle it has. Mark two lines and the guides show where they would
meet, even if they don't reach. While drawing beside a marked line, the new one snaps
**Parallel** to it, or **Perpendicular**: square to it, from anywhere. The extension adds no
relation; Parallel and Perpendicular do. Up to three lines are
marked; rest on one again to drop it. Where two drawn lines cross, the crossing is a snap of
its own, with nothing to mark. A ringed **X** and the label **Intersection** show that the
point is exactly where two lines or guides meet.

**Moving or placing lines up by itself**, with nothing to rest on first: the base point, edges
and middle of what you move line up with the shapes, groups, block copies and straight edges
near it, with a dashed guide from one to the other. Hold Alt to place freely. A move never adds
a relation.

**Pulling a line by its end** keeps the direction it had, so you can make it longer or shorter
without turning it: the label says **Extension**, or **Along line** when it gets shorter. Pull
clearly to the side and it lets go.
It stops where that direction meets a curve or comes in line with something.

The **Smart guides** button on the status bar turns all of these off, or only the ones from
points and lines, or only lining up with objects. Lines still snap level and plumb with their
own start.

Lines drawn nearly horizontal or vertical snap straight and get the relation. That holds when
a line ends on a snapped point too: close a loop on its start point with a level side and the
side gets its **Horizontal** as well as joining the point. The label by the pointer names both
(**Endpoint · Horizontal**). On a point of another shape the line gets the relation only if it
is exactly level already: automatic relations never move what you had drawn. If the relations
already there hold the side level (both its ends fixed on one level, say), the relation is left
out and the status bar says so.

With an axis locked (X or Y), the point goes on the axis, however near another point the pointer
is. Hovering a point off the axis marks it with its usual marker, dimmed, and rings the spot on
the axis in line with it where the click will land (the label says **In line with endpoint**).
The **Center arc** does the same for its end, which always lies on its circle: a point
off the circle is marked, and the ring shows where the arc will end, toward it (**Toward
endpoint**).

### Perpendicular and tangent

While you draw a line, two more snaps look back at where the segment starts:

- **Perpendicular** (marked ⊥): near the point on a line where a line from your start would
  meet it square, the pointer snaps there. On a circle or arc it snaps to the points along
  the radius through your start.
- **Tangent** (marked with a small circle on a line): near a point where a line from your
  start would just touch a circle or arc, the pointer snaps there.

Drawing on from the end of a line, an arc, a partial ellipse or a pen curve, a dashed guide
shows when the new segment is square to the line, or carries on along the curve's tangent. Move close to it and the point
goes exactly on it. (Square to a horizontal or vertical line is simply vertical or
horizontal.)

With **Auto relations** on, the line keeps what you snapped to: a **Perpendicular** or
**Tangent** relation, with its end kept on the curve. A line square onto a circle runs
through its centre. Edit the drawing and it stays square or tangent. With it off, the guides
still steer the line: the plain symbol and the guide's name show which one, and nothing is added.

Real points (end points, centres) win over these snaps, and they win over midpoints,
quadrants and points along a curve. Turn either off in the snap pie (below). The dashed guides
are smart guides, and go off with those.

### Turning snaps on and off

**Shift+S** opens the snap pie: every kind of snap in a ring around the pointer, the ones on
lit. **Points** covers end points, standalone points and the origin; **Grid** is the same
switch as **Snap to grid**. Hold Shift+S, move towards a kind and let go to turn it on or off.
Tap Shift+S and the ring stays open: click kinds, or press the letter shown on each (M for
**Midpoint**, G for **Grid**), then Shift+S, Esc or a right click to close it. The kinds you
turn off stay off, in every drawing and the next time you start Drift, until you turn them on
again.

**Object snaps**, in the canvas's right-click menu and the command palette, turns every kind
but the grid's off at once, and back on as they were.

**Angle snap**, in the status bar beside **Snap to grid**, makes lines turn in
steps: every 1°, 5°, 15° or 45° (it's also in **Edit → Preferences… → Drawing aids**).

### Place freely with Alt

Hold Alt while you click to place a point exactly where the pointer is, with no snapping.
Use it when a snap keeps pulling you onto geometry you don't want to touch.

## Finish

Press Shift+F to fit the drawing in the window. Save it with Ctrl+S; you'll use it in the
next tutorial.

## What you learned

- L, R and C pick the Line, Rectangle and Circle tools; pressing a key again cycles through
  related tools.
- Type sizes while drawing: Tab moves between fields, Enter applies.
- X and Y lock a line to an axis.
- Snapping connects new geometry to old; Alt turns it off for one click.
- With **Auto relations** on, typed sizes become dimensions and straight lines get
  horizontal and vertical relations.

## Next

[Constraints and dimensions](02-constraints-and-dimensions.md): make the rectangle fully
defined, and see what happens when you ask for too much.
