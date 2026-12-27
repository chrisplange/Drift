# Drawing views from 3D models: prototype note

*For [drift-releases#35](https://github.com/chrisplange/drift-releases/issues/35). A prototype on
its own branch. Off until ticked in Preferences → Experimental (**Draw views from 3D models**); while it
is off, the file pickers, the search and Preferences are as they were without it.*

**What it does.** File → Import takes an OBJ or STL file, asks which views to draw, and brings them
in as ordinary Drift curves, laid out in first or third angle, with a view of each on a new sheet.
Sheets, dimensions, notes and every export then work on them as on anything drawn by hand.
Drift keeps nothing of the model.

## How

`crates/drift-io/src/model/`, with no new dependencies:

1. **Mesh** (`mesh.rs`): read, join vertices at the same place, cut many-sided faces into triangles.
2. **Edges** (`project.rs`): faces meeting at over 31°, open borders, and silhouettes. Everything
   else is how the mesh was cut, and isn't drawn.
3. **Circles** (`arcs.rs`): runs of short edges on one circle in space are recognised there, before
   projection, so a hole is a true circle from above, a true ellipse in isometric, and a line
   edge-on.
4. **Hidden lines** (`project.rs`): each edge is cut exactly against each triangle in front of it
   (no pixel grid), nearest first, stopping once it is all hidden.
5. **Sections**: the mesh is cut by the plane; the outline is chained into loops, which hide what is
   behind them and carry the hatch.
6. **Linework** (`lines.rs`): pieces on one line or ellipse are joined, and what coincides is drawn
   once: cut over visible over hidden.

Try it without a window:
`cargo run --release -p drift-io --example model_views -- part.stl out.svg`

The dialog's preview is the sheet itself: the views are placed in a scratch drawing by the code that
places them in the real one, and drawn by the sheet renderer. A test holds the two pages to be the
same, item by item. (Over 5,000 curves it shows only the lines.)

## Choosing the front

Beside the sheet is the model itself, shaded, in 3D. Drag it to turn it about (or the arrow keys;
pinch, or Ctrl and the wheel, to go nearer). Turning it is only for looking: the views don't change.

Point at a face, there or in any view on the sheet: it lights up, a line under the two says what a click
does ("Click to make the right side the front"), and a click makes it the front. Beside that line
are quarter turns either way, for a front that isn't upright, and **Undo** (also Ctrl+Z, and Ctrl+Shift+Z to redo) and
**Reset**. **Make front: Top, Right, Left, Bottom, Back** does the same by keyboard, and for sides
no view shows. The choice of Z or Y as up is gone: the file's type still sets how a model starts
(OBJ Y up, STL Z up), and one press puts a wrong guess right.

- **The way up.** What is up stays up. The top or bottom, made the front, comes round as its own view
  shows it.
- **Quarter turns are exact** (`turn.rs`): coordinates change places and signs, and nothing is
  rounded, so the linework is the same all 24 ways round. A test holds that.
- **Slanted faces work.** The face comes square to the front, then the model is rolled so the flat
  faces beside it are level, if hardly any are. So a part filed askew comes square in one click. A part
  that stands square already keeps its up instead: some small thing askew on it mustn't tip it over.
- **Round faces** (`faces.rs`) have no one direction. Clicked in a flat view they stand for that view's
  side; in the isometric view, for the side each part of them is nearest. They light up whole,
  not facet by facet.
- **What lights up is what is seen**: each view is looked at pixel by pixel for the nearest face. A
  face pointed at on the sheet lights up on the model too.
- **The model swings round** to a new front, over 0.4 s, the clicked face lit until it is nearly there,
  while the new sheet fades in. The sheet is the new one from the first frame, so nothing waits for
  it. Preferences → Interface → Animate solves turns the swing off, as does reduced motion in the browser.
- **The word "Front"** lies on the ground before the front, and goes round with it.
- **The 3D picture** (`solid.rs`, `model_3d.rs`) is made on the CPU by the same means as finding what is
  pointed at, with its edges drawn over it as lines. No new dependency, the same on the web, and no
  depth buffer to ask of the graphics card. 12 ms a frame for the bracket at 640 × 640, 44 ms for 500,000
  triangles.
- **Sections can't be clicked**: what they show is mostly the inside.

## Placing a section's cut

*Owner: "Section cut positioning needs to be graphical and interactive on the model / sheet view
itself."* A cut is one number (how far through the model, 0 to 1, in `Options::cuts`); `cut.rs`
turns it into the three things the dialog shows, and back.

- **On the model** it is a pane through the solid, a little larger than the model's box. The 3D
  picture's own depth is used (`Shot::veiled`): the pane is tinted where it is in front of the
  solid, gone where it is behind, with the line it cuts traced where it goes in. The current
  section has the tint; the others only their rim and cut line.
- **The handle** is a knob at one corner of the pane (each section a corner of its own, on the
  side the model is first looked at from), with an arrowhead each way it moves. Only the handle
  is dragged: the pane itself covers most of the model, where a drag turns it and a click picks
  a face, and those had to stay. A drag follows the pointer along the way the cut moves on the
  screen. Seen flat on (under 16 points of travel) the handle goes hollow and says to turn the
  model.
- **On the sheet** it is a cutting-plane line, long dashes and short, with arrows the way the
  section looks, across every plain view that sees the plane edge-on (the height of the section
  from above shows on the front and side views). The whole line is dragged, within 6 points. A
  cut no plain view shows is drawn across the other sections instead. The line is an overlay of
  the dialog, not part of the sheet: the sheet that is made still has no section marks.
- **Which one**: each cut has its own line and handle, so the one pointed at is the one had.
  Where two lines cross, the current one. Current is the last pointed at, dragged, ticked, or
  whose number got the keyboard; it is drawn strongest in both pictures.
- **Live**: the views are drawn again at each move, so the section follows the drag. Over 60,000
  triangles (`LIVE_TRIANGLES`) only the line, pane and length follow, and the views are drawn
  when it is let go of.
- **Round lengths**: a drag stops at steps of 1, 2 or 5 of a power of ten of the drawing's unit
  (halvings and doublings of an inch for fractions), no finer than a point on the screen. The
  ends of the model are always reached.
- **Feedback**: resize cursors along the way it moves, over it and while held; the length at the
  pointer ("26 mm above the bottom"); the line under the pictures ("Drag to move the section from
  above", then "Section from above: 26 mm above the bottom"); the number beside the tick follows.
- **Exact, keyboard, screen reader**: the number beside each ticked section, typed in any unit or
  as an expression; ↑ and ↓ in it step by a round amount. It is the same value, so it and the
  pictures never disagree.
- **Undo** takes back a moved cut as it does a turn: one step for a whole drag or a typed number.

Turned down:

- **Dragging the pane itself.** It is the larger target, but it lies over the model.
- **A modifier to drag the cut** (Alt-drag anywhere). Not discoverable, and no use on a touchscreen.
- **Cutting the 3D picture open** at the pane. It would show the section best, but hides the faces
  one clicks to choose the front.

## The panel

*Owner: "The panel is visually cluttered and needs an apple-HIG review."* What was one column of
nine rows is four groups under Drift's section headers, each under the picture it is about:
**Model** (size, file's unit, make front) and **Sheet** (new sheet, third or first angle as a
segmented control) under the model; **Views** (with hidden lines) and **Sections** (tick, number,
what it is from, in columns) under the sheet. Under 620 points wide they are one column. What needs
looking at first (an unlikely size and what would put it right, gaps in a cut, a layer that is off)
is one line above the groups, and isn't there otherwise. The pictures have the room that saves: up
to 420 points high.

Turned down:

- **The sheet alone, clicked.** Built first. It works, but only the isometric view shows what shape
  the thing is, small, and only from one side. The owner asked for a true 3D view.
- **Clicking a whole view to make it the front.** Simpler, but no use for slanted faces, and in the
  isometric view it would mean nothing.
- **Arrows that spin the model.** Whether → turns the model or the looker is a coin toss. The sides'
  names are those under the views.

Limits: a flat face whose neighbors on two sides are near its size and meet it at under 31° is taken
for a facet of a round one, as it is in the linework. A bit of line under 3/100,000 of the model's
size (5 µm on the bracket; it was 1/100,000) is taken for the file's rounding, which shows more in
a part filed askew.

## What was checked

- Hidden lines against brute-force rays, on 40 random heaps of boxes from four sides.
- A bracket made by another program (Manifold), at 64 and at 1,024 steps to a circle: the same
  number of curves in every view (45 in isometric, for 3,000 and for 47,160 triangles).
- 46 more solids (nuts, cones, shells, a spring, crossing and slanted holes, 28 random ones) against a
  separate ray-casting checker in Python: no lines missing or false in 45; in the last, one hidden
  outline the checker didn't expect and a millimeter it wanted in a section.
- Time for one view, release build, 4-core cloud machine: under 10 ms at 3,000 triangles,
  0.05 to 0.12 s at 47,160. Layers cost little: 300 finned plates (1.8 million triangles) take 1 to 5 s a
  view.
- Finding the faces and where each is seen, as the pointer first goes over the preview (the second
  half of it again after each change): 8 ms for
  the bracket, 1.3 s for 500,000 triangles in ten views (which take 5 s to draw).

## What it doesn't do

- **STEP, glTF.** STEP needs a solid-modelling kernel. glTF is a reader away.
- **Follow the model.** A changed file is imported again, and dimensions on the old views don't
  move over. This is the biggest open question: see below.
- **Free-form outlines as smooth curves.** The outline of a sphere or a sculpted surface comes in as
  short lines. Only circles are recognised.
- **True widths of round shapes seen from the side.** A cylinder's outline is where the mesh's
  corners are, so it can be narrower than the real one by up to r·(1 − cos(π/n)): 0.06 mm for
  r = 50 at 64 steps. The circle seen end-on is right.
- **Lines where parts pass through each other** without being joined in the modeller.
- **Section marks, center lines and center marks**, or sections that jog.
- **Keep the drawing true.** The curves are free: a driving dimension put on one would change it.
  Dimensions on the sheet only measure.
- **Work in the background.** Views are drawn on the UI thread, so a mesh of several hundred
  thousand triangles will hold the window up at each change in the dialog.

## Proposed next: a live link from Blender

*Asked for by the owner; not agreed or started.* Save in Blender, and the views in Drift follow. Two
slices, in this order:

1. **Update the views in place**, from any changed OBJ or STL file. This is the hard part, and a link is
   little use without it: each save would make new views and lose the dimensions on the old ones.
   The drawing has to remember the file, the unit, the front and which curves came from it (a file
   format change), match new curves to old by position, and say which dimensions it couldn't keep.
2. **The link itself**, as the Drift Profiles add-on works now the other way: files, not a socket. On
   save the add-on writes the chosen objects, with their modifiers applied, beside the .blend; Drift
   sees the file change and offers **Update views**, or does it by itself if asked to. The
   add-on's file can say the unit and which way is up, so neither is guessed.

Not to begin with: views that follow while a mesh is being edited. Views are drawn on the UI thread
(see above), and half-done edits would break dimensions that the finished one keeps.

## Questions for the owner

1. **Updating.** To keep dimensions when the model changes, each curve needs an identity that lasts
   from one import to the next. A mesh has none, so it would be matching by position (works for
   small changes, and has to say what it lost). Is import-again enough for a first release?
2. **Lock the layers?** That would keep the views true to the model, at the cost of not being able to
   tidy a line without unlocking.
3. **Is 31° the right crease?** It could be a setting in the dialog, for low-poly models.
4. **Plasticity.** Not checked yet: what it exports now, which way up and in what unit, and whether
   it has added drawings of its own. The issue asks for this before starting for real.
