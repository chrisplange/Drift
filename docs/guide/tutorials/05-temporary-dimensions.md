# Temporary dimensions

**What you'll do:** draw three lines (walls in plan, say) and set the distance between two
of them by typing a value, the way Revit's temporary dimensions work. Then keep one of those
distances as a real dimension.

Time: about 5 minutes.

## How they work

Pick one line, circle or arc with the **Select** tool and dashed dimensions appear beside it:

- **A line:** its length, and the distance to the nearest parallel line alongside it on
  each side.
- **A circle:** its diameter.
- **An arc:** its radius.
- **A wall segment** (clicked on its face, its fill or its centreline): its length,
  the distance to the nearest other wall on each side (if there's no wall on a side, to the
  nearest line there), and the wall's thickness. Distances run face to face, the clear
  distance, and the length is the one inside its corners. A curved segment shows the radius
  of its centreline, and its thickness.
- **A wall with openings in it:** the piece of it you clicked, from corner to jamb or jamb to
  jamb, shows its length as well, on the face you clicked. The piece under the pointer shows
  its length before you click.
- **A door, window or opening:** its width, and the distance from its middle each way along
  the wall to the next opening, the face of the next wall or the end of its own.

Sizes a real dimension already shows are left out. Nothing is added to the sketch until you
ask.

## 1. Draw three lines

1. Press L, click a start point, move the pointer to the right, type `400` and press Enter.
   Press Esc to end the line.
2. Draw a second line the same way, about 100 above the first. Press Esc.
3. Draw a shorter line (type `200`) about 150 above that one. Press Esc twice to get back
   to **Select**, and Shift+F to fit them in the window.

The exact distances between the lines don't matter.

## 2. Pick the middle line

Click the middle line, away from its middle (clicking right at its middle picks the
midpoint instead).

![The middle line picked: its length (400) and the distances to the lines above (150) and below (100), each with a lock](../images/temp-dims.png)

## 3. Type a new distance

1. Click the value between the middle line and the bottom line.
2. Type `120` and press Enter.

The middle line moves so it's 120 from the bottom line. The bottom line stays where it is:
the picked geometry is what moves. The distance to the top line updates.

![After typing 120: the middle line has moved up](../images/temp-dims-moved.png)

It's one undo step, and nothing is left holding the line at 120. If the line's own
relations hold it in place, Drift says so and nothing moves.

Typing the line's length changes its length: its end moves and its start stays put. For a
circle or arc, it changes the size.

A wall's length moves the segment's free end (nothing joins or holds it), so its corners stay where they are; with both
ends joined, the end the wall was drawn towards moves. Typing the thickness sets the whole
wall's, and takes a variable's name, as in the Inspector.

A door's distances slide it along its wall, never past another opening. Its width grows about
its middle.

The length of a piece of wall slides the opening it stops at. Between two openings, it's the
one nearer where you clicked.

## 4. Keep it as a dimension

Click the lock beside a value. It becomes an ordinary dimension where it stands, and from
then on holds that distance. (If the sketch already holds that distance, it's added as a
driven dimension instead, shown in parentheses.) The lock on a wall's thickness makes it the
wall's thickness dimension, the one **Show thickness** draws.

Between a wall and a line that isn't one, it's kept as a driven dimension too: walls are held
only by [other walls](14-walls.md#walls-and-sketch-geometry). Typing the value before you
click the lock still moves the wall.

A door's width, and its distance from a jamb, are kept as dimensions that hold the door: type
a new value and it moves, or its cut is resized, and it keeps that distance when the wall is
stretched or the wall it is measured from moves. One dimension holds where a door is, so the
lock on its other distance adds a driven dimension, and says so. See
[Doors, windows and openings](15-openings.md#hold-it-with-a-dimension). From its middle
there's nothing to dimension to, so there's no lock: click the square there to go to a jamb.
The length of a piece of wall is kept as a driven dimension: it measures, and moves nothing.

## 5. Measure to something else

Each temporary dimension that measures to other geometry has a small square at its far end.
Drag the square onto a point, or onto another line beside the picked one, to measure to
that instead. The choice is kept as long as the same curve, wall segment or opening stays
picked.

At walls and openings, **click** a square, at either end, to step what it measures to:

- **a wall:** its near face, its centreline, its far face;
- **a wall's length:** inside its corners, its centreline, outside them;
- **an opening:** its near jamb, its middle, its far jamb.

**Edit → Preferences… → Editing** sets where they start: walls from their faces or their
centrelines, openings from their middle or their jambs.

## Turning them off

**Edit → Preferences… → Drawing aids → Show temporary dimensions on the picked geometry.**

Temporary dimensions don't yet appear for points, for two picked curves or walls, for a wall
of several segments picked by a box (no segment was clicked), or between a line and the
lines that cross it.

## What you learned

- Picking one line, circle, arc, wall or door shows its size and the gaps to its neighbours.
- Typing a value moves the picked geometry; the lock makes the value permanent.
- The square at the far end chooses what to measure to; at a wall or a door, a click steps
  through its faces or jambs.

## Next

[Fills and hatches](06-fills-and-hatches.md).
