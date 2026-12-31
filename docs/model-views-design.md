# Drawing views from 3D models: prototype note

*For [drift-releases#35](https://github.com/chrisplange/drift-releases/issues/35). A prototype on
its own branch. Off until ticked in Preferences → Experimental (**Draw views from 3D models**); while it
is off, the file pickers, the search and Preferences are as they were without it.*

**What it does.** File → Import takes an OBJ or STL file, asks which views to draw, and brings them
in as ordinary Drift curves, laid out in first or third angle, with a view of each on a new sheet.
Sheets, dimensions, notes and every export then work on them as on anything drawn by hand.
Drift doesn't keep the model, only where the views came from, so that a changed file can
[update them](#updating-the-views).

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
  solid, gone where it is behind, with the line it cuts traced where it goes in. Only the current
  section has the tint, the rim and a full handle; the others are a faint line where they cut and
  a small ring to point at, so three at once don't crowd the model.
- **The handle** is a knob at one corner of the pane (each section a corner of its own, on the
  side the model is first looked at from), 14 points across with an arrowhead each way it moves,
  had from 16 points off (26 for a finger). **The rim** of the current pane has hold of the cut
  too, within 5 points (12 for a finger), wherever it shows clear of the model: a far longer
  thing to grab. The pane's inside, and anything over the model, is left alone: there a drag
  turns the model and a click picks a face, and those had to stay. A drag follows the pointer
  along the way the cut moves on the screen. Seen flat on (under 16 points of travel) the handle
  goes hollow and says to turn the model.
- **On the sheet** it is a cutting-plane line, long dashes and short, with arrows the way the
  section looks, across every plain view that sees the plane edge-on (the height of the section
  from above shows on the front and side views). The whole line is dragged, within 6 points (14
  for a finger): each line is a thing of its own on top of the sheet, which itself is only
  clicked, so a finger dragged over the sheet anywhere else scrolls the dialog. A
  cut no plain view shows is drawn across the other sections instead. The line is an overlay of
  the dialog; where the sheet has the section's own mark (below) it is drawn only while held or
  pointed at, so the two don't read as one line doubled.
- **Which one**: each cut has its own line and handle, so the one pointed at is the one had.
  Where two lines cross, the current one. Current is the last pointed at, dragged, ticked, or
  whose number got the keyboard; it is drawn strongest in both pictures.
- **Live**: the views are drawn again at each move, so the section follows the drag, while that
  keeps up: if drawing the views and their page last took over 0.12 s (`LIVE_SECONDS`; under
  eight frames a second), only the line, pane and length follow, and the views are drawn when it
  is let go of. Decided from the time the last drawing really took, not from the model's size:
  hidden lines and the number of views count as much as triangles. Measured (release build,
  4-core cloud machine, five views with one section, `heavy_model_redraw_times`): 14 ms at 3,072
  triangles, 0.22 s at 40,960, 1.9 s at 245,760, 4.1 s at 491,520. So on that machine a model is
  followed live up to some 20,000 triangles. (The first guess, a fixed 60,000 triangles, would
  have dragged at three frames a second.) Not done: drawing only the section that moved, which
  would be some five times quicker.
- **Round lengths**: a drag stops at steps of 1, 2 or 5 of a power of ten of the drawing's unit
  (halvings and doublings of an inch for fractions), no finer than a point on the screen. The
  ends of the model are always reached.
- **Caught by the model** (`snap.rs`; owner: "Snapping a section cut to a vertex or face is a
  required ability"). Found once for a model: its flat faces, its corners, and the middles of its
  circles. A *corner* is where sharp edges meet other than two by two, where one turns by 31° or
  more (the same angle that makes an edge, and a circle's facets), or where an arc ends: the 96
  points round a turned shaft's rim are none of them corners. A *centre* is that of a circle half
  or more of which is there. For a cut, each is a level along its way: a face only if it is square
  to that. Several at one level are one, said as the surest (face, then centre, then corner).
  A drag within 4 points of a level is put on it, before the round step; Alt leaves it where it is
  dragged. The bracket from above has five: its foot, the counterbores' floors, the top of its
  base, the two corners where the rib meets the upright, and the middle of the bore.
- **Exactly.** A level is where the slicer itself has the feature: the vertex, placed as `views`
  places it, measured along the camera's `toward`. Through the 0 to 1 the options keep and back
  it is within a few parts in 10¹⁶ of the model's depth, and the slicer takes a billionth of the
  model's size for "on". A test holds that for four models, six turns (two askew), three units,
  and a model a kilometre from its file's origin. A *centre* is only as sure as the file: the two
  rims of one hole in a 32-bit STL come out a millionth of a millimetre apart, so centres within a
  millionth of the model's size are one level, at their mean.
- **A cut exactly on a face** takes the face for behind it, as the slicer always has a vertex on
  the cut: what stands on the face towards the looker is cut, and the rest of the face is seen; a
  face that looks away is the underside of what is cut. One thing was wrong there and is put
  right: the sides of such an underside, lying in the cut itself, were drawn through the hatch.
  (`project.rs`: an edge in the cut is hidden where it is clear inside the cut's outline.)
- **Aiming, on the model.** With the handle held, the pointer right at a corner that shows
  (within 9 points), a centre, or a flat face the cut can lie in, puts the cut there. Only once
  the pointer is 24 points off the line the handle moves along: on that line a drag is a drag.
- **What caught it shows**: a face is lit on the model; corners and centres get the canvas's own
  snap marks, on the model and in the views the line is across; and it is named after the length:
  "14 mm above the bottom, on a face", "at a corner", "through a center".
- **From the keyboard**: Page Up and Page Down in a section's number go to the next level that
  way (the number's tooltip says so). A number typed that is a level's, to a billionth of the
  depth, is put on it exactly.
- **Feedback**: resize cursors along the way it moves, over it and while held; the length at the
  pointer ("26 mm above the bottom"); the line under the pictures ("Drag to move the section from
  above", then "Section from above: 26 mm above the bottom"); the number beside the tick follows.
- **Exact, keyboard, screen reader**: the number beside each ticked section, typed in any unit or
  as an expression; ↑ and ↓ in it step by a round amount. It is the same value, so it and the
  pictures never disagree.
- **Undo** takes back a moved cut as it does a turn: one step for a whole drag or a typed number.

## Section marks on the sheet

Each section that is drawn gets one of Drift's section marks (`Annotation::Section`), in the same
undo step as the views (`add_section_marks` in `model_ui.rs`). No file-format change.

- **Linked** to the section's own view, as Make view links a mark: its flags read that view's
  number and its sheet's, and follow if either changes.
- **Where**: across one plain view that sees the cut edge-on. The top view for a section from the
  front or the right, the front view for one from above; failing that the next likeliest (bottom,
  right, left; front, bottom, back; right, left, back). No such view drawn, no mark.
- **At the cut**, by the same `Cut::line` the dialog's own line is, and looking the way the
  section looks: a section from the right, marked on the top view, has its flags pointing left.
- **Whole flags.** A flag is a fixed size on paper (`flag_reach` works it out from what
  `flags.rs` draws, for each of the three mark styles: the ring and wedge, and for the style that
  writes the sheet's number beside the flag, that too), so it can be larger than the room a view
  has round what it draws (16% of the model's longest side). The view that carries a mark is
  widened to hold it, on the sides the flags are: its lines stay where they were on the paper,
  since a view is placed by its middle. No further than its neighbours allow (their lines must
  not show in it), nor so far down that its title, which hangs under it, runs into the view
  below. The sheet's scale allows for the flags at its edges too.
- **Too small for that**: where the likeliest view hasn't the room, the next that sees the cut
  edge-on is tried; then the line is drawn shorter, the flags nearer each other, over the view's
  lines but whole; then the title is let go under. If no view can hold the mark whole even so,
  the section gets none, and the import's notes say which: a flag cut by its view's edge is
  worse than a mark to add by hand. Seen only with all ten views on one sheet in the style that
  writes the sheet number beside each flag. A test holds every drawn mark to be inside its
  view's crop, in the three styles, for a 30 mm part, the bracket and a 4.8 m one, with seven
  views and with ten, and each curve to be in one view only.
- **No sheet**: the marks are in the model all the same, linked, and read "–" until their views are
  put on a sheet (as any mark does whose view is on none).
- **Another scale**: in a drawing whose notes are set for another scale than the sheet's views
  come at, those views leave notes out (#426), and so the marks: they show on the canvas only. The
  preview, being the sheet, shows just what will be.

Not done: an off switch (none seemed needed), jogged lines, letters for names (the views keep
"Section, from the front"; the flags read the view's number).

Turned down:

- **Dragging the pane itself.** It is the larger target, but it lies over the model.
- **A modifier to drag the cut** (Alt-drag anywhere). Not discoverable, and no use on a touchscreen.
- **Cutting the 3D picture open** at the pane. It would show the section best, but hides the faces
  one clicks to choose the front.

## Objects and materials

*#942. Seen with a house of four objects: roof, walls and slab all hatched alike, and no way to draw
it without the roof.*

A model is a mesh and, for each triangle, the part it is of and its material (`Model` in
`parts.rs`). For an OBJ file the parts are its objects (`o`), or its groups (`g`) if it names no
objects; where it has both, the groups are pieces of the objects and are passed over. An STL file is
one part without a name. A STEP file's parts list is to fill the same types.

- **By name.** Names are all that lasts from one export to the next, so what is left out and what is
  hatched how are kept by name (`Options::left_out`, `Options::hatches`), and can be stored as they
  are. Two objects of one name are one. Names are cut to 200 letters, and past 5,000 of them the
  rest are one part together: a file can say anything.
- **Objects** are listed in the dialog where there are more than one. One that is unticked is taken
  out before anything is drawn: its lines, hatch and shading go, what it hid shows, its faces can't
  be clicked and don't catch a cut.
- **Nothing else moves.** The size, the middle, the scale and the cuts stay those of the whole model
  whatever is left out, so a roof ticked off leaves the walls where they were, on the sheet and in
  the 3D picture. The cost: with something huge left out (the ground round a house), the rest stays
  as small as it was. Export without it for that.
- **Each object is cut by itself.** Two that touch, or pass through each other, are two hatched
  pieces, each whole, with the line between them once. The cut's lines are broken where another
  object's corner is on them, or the floor under a wall would be one line, which isn't a side of the
  wall. Objects that are only pieces of one surface (some programs name each face of a solid a
  group) are found by the open border they share, and cut as one.
- **So is each solid of one object** (#884, `solids.rs`), as in an STL file, which names none. A solid
  is triangles that go on into each other all round, however they are wound: a mirrored part, or a
  face the wrong way, changes nothing. One wound the other way round and wholly inside another is a
  void in it. (A mirrored part buried whole in another can't be told from that, and is left blank.)
  A hatch leaves out whatever is wholly inside its outline, so what one solid fills of another's
  hole there, as a peg a hair too thick for it does, is a piece of its own (`holes.rs`): of the
  inmost solid round the hole, and only if no other fits it, as a pipe does its sleeve. The bore of
  what is itself inside the other solid stays blank: a pipe cast into a wall is empty, whether or not
  the wall has an opening for it. What two solids are cut as alike, as one that is in the file twice
  is, is hatched once, as the first of them.
  - Surfaces of one object that have gaps are cut together as one solid, as nothing says which
    belong to which: those that overlap are still blank where they do.
  - Where solids share an edge, which faces go on into which is told by the file's order (it has all
    of one solid before the next), but never back over the same face, nor against the way the faces
    are wound if the file winds them all alike. In a file with its triangles in no order, three or
    more solids at one edge may still come out as one, or as others.
  - What a solid fills between others wholly inside it that touch or cross, or of a hole there that
    one of its own holes touches or crosses, or that another solid partly fills from its side, isn't
    hatched.
- **Hatch by material**, under the sections: a pattern for each material of what is shown. A piece is
  of the material most of its outline is of, since a file gives materials to faces, not solids: a
  painted wall is hatched as brick. A material goes on from object to object, as the format has it,
  but not in a file from Blender, which writes nothing for an object without one. The usual hatch is ANSI31, as for all before.
- **Offered again**: the pattern last drawn with is kept on this computer by the material's name (300 of
  them), as the unit and the angle are. One the drawing hasn't (from an imported `.pat` file) isn't
  offered, but stays kept.

Not done: a layer for each object (they are all on the four Model layers), and a hatch's scale and
angle in the dialog (they are set on the hatch afterwards). An update leaves out what the import did;
a new import of the same file starts with everything.

## Updating the views

*#968, slice 1. Asked for by the owner as the first step of the Blender link.*

**File → Update 3D views…** draws the views again from the model's changed file and changes the
drawing to that in place, so what is on the views stays on them.

- **What the drawing keeps** (`drift_core::ModelSource`, the `models` table): the file's name and a sum
  of its bytes, its unit, the front, what in the file is at the views' middle, what was left out and
  how materials are hatched; for each view, where it is, where it is cut, and its curves as they were
  drawn. Never the file's folder: that is kept only while Drift runs.
- **The same frame.** An import puts the middle of the model's box at the middle of the views, so a part
  that grew on one side would shift every line. An update keeps the middle there was, and sections
  keep their place in millimeters. If the whole model moved in its file, or is as much larger every
  way, that would match nothing, so three ways of laying it over the old views are tried, and the one
  that leaves the most curves as they were is taken.
- **Which curve is which** (`matching.rs`), in steps, each with what the last left over: the same ends,
  or the same circle; on the same line or circle, with an end or nearly all of its length in common;
  between ends that are known by now; and another size about the same middle, or moved whole with
  others that moved alike.
- **What stops a wrong match.** Each line keeps which side of it the faces it is an edge of are on, so a
  hole's left edge is never taken for its right one; each circle keeps whether it is solid inside or
  outside, so a hole is never taken for a boss. Between two known ends, a line has to run much the
  same way as it did: ends where something hides the rest go with what hides it. Where the file
  names its objects, a line of one is never a line of another, unless neither name is in the other
  file (it was given another). Of two that could each be it, neither is taken: a dimension that is lost is said to be.
- **What can't be told.** In a mesh, a feature that moved to exactly where another like it was looks
  as if nothing happened there. Nor does a view tell a boss made larger from one taken off with
  another put about the same middle, but for one that would have to pass a circle still there. The
  dialog says so, and makes no promise that every dimension kept is the right one.
- **The model wins, and says so first.** A line changed by hand stays as it is where the model hasn't
  changed, and is what the model says where it has. A driving dimension between the model's own
  lines that it no longer meets only measures from then on; one off by no more than a file's rounding
  goes on driving, at what it measures (one by a formula can't). What is related to the model is solved
  round it, and moved along with it first, so a line held 30 off an edge is still on that side of it.
- **Tried first.** The dialog's lists come from doing the update on a copy of the drawing, as only the
  commit says what becomes of fills, guides and relations. If that is refused, it says why.
- `Editor::update_model_from` does it with nobody to ask: what following a file is to call.

Checked on edits with a known answer: the bracket moved whole by 2, 10 and 30 mm along each axis and
askew (every one of 256 curves as it was, square and slanted fronts, in millimeters and inches);
stretched past seven planes by 2 to 30 mm; a hole moved and bored larger; 40 heaps of boxes, some moved
or resized; 602 sets of two to four boxes, square and turned, checked edge by edge; 300 stacks of rods
and pipes. No line was taken for another, but for one that had come to lie exactly where the other
was. Lost, and so named: up to 12 of some 190 for a stretch, and 39 for the worst of them.

Not done: views drawn before this have no record and can't be updated, views can't be added in an
update, and the views aren't laid out again when they grow into each other (it says so). Section marks stay
where they are, which is right but when the whole model is another size. An update
isn't offered when an imported file changes, only for the one [from Blender](#at-the-drawings-marks).

## At the drawing's marks

*#968, slice 4. The model the Blender add-on writes beside a drawing, drawn where the drawing's own
section and elevation marks say.*

**The file** (`beside.rs`) is `Plan.drift-model.obj`, known by its first lines: `# Drift model 1`, `# unit: m`,
`# up: Z`. It is in the drawing's coordinates, so nothing is asked, and a mark says all there is to say. Every
couple of seconds it is looked at, on a thread of its own that also reads it (`model_follow.rs`).

**Cutting** (`marks.rs`, `project.rs`)

- **One stretch at a time.** Seen square on, only the depth of the cut at a place matters there. So each stretch
  of a jogged line is drawn by itself with the code a straight cut uses, across its own part of the view, and
  the lines meet where the stretches do. A test compares 12 heaps of boxes with straight cuts on either side.
- **Where it jogs** nothing is drawn, as is usual, if a solid is cut on both sides: its two outlines are made
  one, so it is one hatch. Cut on one side only, its outline runs up the jog, since the solid is not cut past it.
- **Not drawn, and said:** a line with a corner that isn't square (it has no one way it looks), and one that goes
  back on itself (it would draw something twice).
- **A section ends where its line does**, as its line in the plan says and as Make view crops it. Going on past
  the ends was tried first: the test plan's curved wall, well outside the house, turned up in the house's section.
- **An elevation is a cut where its mark stands**, without ends. Outside, that cuts nothing. In a room it cuts the
  walls beside it, which is how an interior elevation is drawn. What is behind the mark isn't drawn either way.
- **No hidden lines** in either. A floor without a thickness is a line where it is cut, not a gap to warn of.

**Whose view it is** (`drift_edit::model_marks`)

- A mark's way that points nowhere gets a view: right of all there is (notes, dimensions and what is on a
  layer that is off too), in a row, at the drawing's scale if that
  fits 180 × 120 mm of paper. All have one middle, so their floors are in line.
- A view is its mark's while the mark points at it. A mark that points at a view the user made is left alone: what
  is in it is theirs, and to point the mark elsewhere would change their sheets. It says so.
- A deleted mark's view stays, said once. A mark pointed at that view later takes it over.
- A mark that turned past 15° has its view drawn afresh, matching nothing: the back of a house has lines where the
  front has, and a dimension on one isn't of the other.

**When.** The notice comes when the file's sum isn't the record's, when a mark has no view, or when a mark isn't
where the record has it; answered, not again until one of those changes. A mark the file has nothing for is kept in
the record as such, so it isn't offered again either, also once the drawing is reopened. (If nothing at all could be
drawn, nothing is recorded, and it is offered at the next opening.) By itself is a preference, off: then only where
nothing is lost, and never in the middle of something of the user's. Nor where the user has undone to, however far
back: it would do again what was undone and leave nothing to redo. There it is only offered, until a mark or the file
changes.

**Nothing to draw at.** If every mark points at a view of the user's, that is said when the model first comes, and
again by File → Update 3D views…, which also says when there is no mark. Where the drawing has an imported model's views as
well, the command does those at the marks first, if they are behind, and then asks for the other's file.

**Not sent back.** The link file leaves out the curves of the record, and any other on their layers inside such a
view: a line that was split is two, and the record has only the one.

With the experiment off Drift says once where to turn it on.

Not done: a mark that sees only so deep (Drift's marks have no depth), cutting at a slant, choosing objects or
hatches for these views (a hatch changed by hand stays), and drawing off the interface's thread: a very large model
holds the window up while its views are drawn.

## The panel

*Owner: "The panel is visually cluttered and needs an apple-HIG review."* What was one column of
nine rows is four groups under Drift's section headers, each under the picture it is about:
**Model** (size, file's unit, make front) and **Sheet** (new sheet, third or first angle as a
segmented control) under the model; **Views** (with hidden lines) and **Sections** (tick, number,
what it is from, in columns) under the sheet. Under 620 points wide they are one column. What needs
looking at first isn't there otherwise: an unlikely size, and what would put it right, is under the
file's unit, and the rest (gaps in a cut, a layer that is off) is below the groups, so that a warning
coming or going doesn't move the sections. The dialog keeps the most height it has had. The pictures have the room that saves: up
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
- **Follow the model by itself.** A changed file updates the views when asked
  ([above](#updating-the-views)), not when it is saved. The one that comes back from Blender beside its
  drawing is offered, or [follows](#at-the-drawings-marks).
- **Free-form outlines as smooth curves.** The outline of a sphere or a sculpted surface comes in as
  short lines. Only circles are recognised.
- **True widths of round shapes seen from the side.** A cylinder's outline is where the mesh's
  corners are, so it can be narrower than the real one by up to r·(1 − cos(π/n)): 0.06 mm for
  r = 50 at 64 steps. The circle seen end-on is right.
- **Lines where parts pass through each other** without being joined in the modeller.
- **Center lines and center marks**, or imported sections that jog (those at marks do).
- **Keep the drawing true.** The curves are free: a driving dimension put on one would change it.
  Dimensions on the sheet only measure.
- **Work in the background.** Views are drawn on the UI thread, so a mesh of several hundred
  thousand triangles will hold the window up at each change in the dialog.

## Proposed next: a live link from Blender

*Asked for by the owner. Drift's side is done: [updating](#updating-the-views), and
[following](#at-the-drawings-marks).* Save in Blender, and the views in Drift follow. Two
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

1. **Updating.** Answered: by position, saying what it lost ([above](#updating-the-views)).
2. **Lock the layers?** That would keep the views true to the model, at the cost of not being able to
   tidy a line without unlocking.
3. **Is 31° the right crease?** It could be a setting in the dialog, for low-poly models.
4. **Plasticity.** Not checked yet: what it exports now, which way up and in what unit, and whether
   it has added drawings of its own. The issue asks for this before starting for real.
