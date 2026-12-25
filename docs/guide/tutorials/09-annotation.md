# Annotation

**What you'll make:** the example plate, annotated for the workshop: a note with a leader, a
centre mark, section and elevation marks, and a dimension marked TYP. Then you'll hide some
annotations on the canvas or leave them off the sheets.

![The plate with a note (DEBURR ALL EDGES) and a centre mark on the bore](../images/annotate-notes.png)

Time: about 15 minutes.

Open the example (**File → Open example**). The annotation tools are in the **Annotate**
group of the tool palette (**Elevation mark** and **Center mark** are in **Section mark**'s
flyout: right-click it, or hold it down), and in the **Annotate** menu.

## 1. A note with a leader

1. Press N for the **Note** tool.
2. Click the plate's top edge. That's where the leader's arrow goes.
3. Click above the plate, where the text goes.
4. Type `DEBURR ALL EDGES`, then press Esc or click away. (Return starts a new line.)

For a note without a leader, click empty canvas in step 2 and go straight to typing.
For several leaders, Shift+click more geometry after the first, then click where the text
goes.

Leaders attach to points, or anywhere along a line or curve, so they follow the geometry
when it moves.

### More leaders, and changing them

Pick a note with **Select** and it shows grips:

- **+** on either side of the text: drag from one to anything to add a leader there.
- A square at each leader's end: drag it to attach the leader somewhere else.
- A circle at a bent leader's bend, or at a curved leader's middle: drag it to move the
  bend, or to bow the curve further, less, or the other way.
- A diamond where a leader meets its shoulder: drag it along the text's line to lengthen
  or shorten the shoulder (all the way in turns the shoulder off).

Click a leader's line to pick just that leader, and press Delete to remove it. The text stays
where it is. **Add leader** in the **Inspector** does the same as a **+**: click it, then
click what the leader points to.

The **Inspector**'s **Leaders** section has a row for each leader, with:

- its end: **Arrow**, **Open arrow**, **Tick**, **Heavy tick**, **Dot**, **Open dot**,
  **Box**, **Triangle** (a datum triangle), **Loop** or **None**;
- its shape: **Straight**, **Bent** (through a bend you can drag), or **Curved** (drag its
  middle to bow it);
- a tick box for a shoulder: a short level line into the text, as on Revit and SolidWorks
  notes (its length is set on the canvas);
- **×** to remove it.

Two rows under the list go for the leader you have picked, or for all of them with none
picked. **End size**, ticked, gives the end a size of its own instead of the note's arrow
size. **Attach** is where the leader meets the text: **Top** (its first line), **Middle**,
**Bottom** (its last line) or **Underline**, which runs on under the first line. In a frame
there is nothing to underline, so it isn't offered there.

### The text

The **Inspector**'s **Style** section sets the note's text: a **Font** (the drawing's, or one
of its own, kept in the drawing where its licence allows), a **Size** of its own (or the
drafting style's), **B**old, *I*talic and **U**nderline, **Align** (left, centre or right),
**Spacing** from one line to the next (× 1 is the font's own), **Wrap** to a width, a
**Frame** (a box, a rounded box, a circle, a hexagon, a slot or a triangle, sized to
the text) and **Fill background**, which makes it opaque: paper
behind the text so it reads over hatches and lines. Double-click a note to edit its text.

- **Part of a note:** while typing, select some words and press Ctrl+B, Ctrl+I or Ctrl+U to make
  them bold, italic or underlined; again takes it off. With nothing selected, the keys set the
  whole note. The words stay bold as you type round them.
- **List: Numbers** or **Bullets** puts a number or a bullet before each line you start with
  Return; a line that wraps goes on under its text. An empty line has none, and the count goes on.
  The numbers aren't part of the text, so they are always in order.
- **Angle** turns the note about its middle, counterclockwise, with its frame and its leaders'
  shoulders. Rotate and Mirror leave a note as it is.
- In a font with no bold of its own, the monospaced one say, bold words are set as the others are.

## 2. A centre mark

1. Click **Center mark** (in the **Section mark** flyout of the tool palette), or choose it
   from the **Annotate** menu.
2. Click the bore.

Click another circle, arc or point next, and you get a centre line through both centres.
Click two lines to get a centre line midway between them. Esc stops.

To mark several circles at once, pick them with **Select** and click **Add 4 centre marks**
(the button counts them) in the **Inspector**.

## 3. Section and elevation marks

1. Click **Section mark**, then click where the cutting line starts and where it ends.
   Press X or Y before the second click to keep it along an axis. Each end gets a flag
   with the next free letter (A, then B…).
2. Choose **Elevation mark** (in the **Section mark** flyout, or the **Annotate** menu),
   click where the mark goes, then click towards what it looks at. X and Y keep it to an axis; Alt allows any angle. It gets the next free number.

![A section mark (A) across the plate and an elevation mark (1), with the elevation's Inspector](../images/annotate-marks.png)

Pick a mark to edit it in the **Inspector**: its **Label**, **On sheet** (the sheet it's
drawn on, shown under the label, such as `A-201`, or beside the flag in the **Ring with
caption** style; see [The drafting style](#the-drafting-style)), and which way it looks
(a section's **Direction** has **Flip**, to look the other way, and **Swap ends**; an
elevation's **Facing** has an angle and →, ↑, ←, ↓ buttons). Drag a mark to move it whole.

To jog a section's line, Shift+click its corners between the two ends, or pick it and click
**Add jog**. Then drag the squares at its ends and corners. **Straighten** takes the corners out.

An elevation can look up to four ways: pick it and tick **Left**, **Behind** or **Right** beside
**Also looks**. Each way has its own number and view, and **Make view** (right-click the mark)
makes a view for every way that has none.

**Beside it** writes a short label next to a mark, such as `SIM`. **Hide → Below a scale** leaves
the mark off views on sheets at a smaller scale; you still see it in the model. If the view a mark
points at is placed more than once, **Reads** chooses which placement's number and sheet it shows.

### Grid lines

1. Choose **Grid line** (in the **Section mark** flyout, or the **Annotate** menu) and click
   where the line starts and where it ends. Its bubble goes where you click last.
2. Draw the next one: it is named on from the last that runs the same way (A, B, C…). The
   first line across them starts at 1.
3. Pick a bubble to change its name or to give the other end one in the **Inspector**. Drag a
   bubble to the side to make room for its neighbor.

A grid line is a center line, so you can snap to it and dimension from it. To name lines you
already have, pick them and click **Make grid line** in the Inspector.

On a sheet, a view cropped inside the grid keeps its bubbles: they move in to the crop's edge.

**Annotate → Grid system…** draws a whole grid at once. Type the spaces between the lines each
way, with a repeated one as `3 @ 6000`.

### Levels, coordinates and slopes

1. In a drawn section or elevation, choose **Level or spot** (in the **Dimension** flyout, or
   the **Annotate** menu), click a point or a line, then click to the side for the text. It
   reads the height above the drawing's origin, such as `+2400`.
2. To measure from somewhere else, pick the level, click **Origin** beside **From** in
   the **Inspector**, then click the point. Levels you add next are measured from there too.
3. Press Space before the first click for a point's coordinates, and again for a line's slope.

They follow the geometry. **Prefix** and **Suffix** go round the value, and **Instead**
replaces it.

### Marks linked to views

A mark can point at a view of the model, the way a Revit section points at its section
view. Its flag then reads the view's number over the number of the sheet it's on, such as
`2 / A-501`, and keeps up by itself: renumber the sheet or the view (see
[Sheets and output](10-sheets-and-output.md)), or move the view, and the flag follows.

- **Right-click a mark → Make view** makes a view of what it looks at, named after the
  mark (**Section A**, **Elevation 1**) and linked to it. A section's view runs along its
  cutting line, as deep as the drawing goes the way it looks; an elevation's takes in what
  is in front of it. It gets the largest standard scale at which it fits 180 × 120 mm of
  paper. The view is picked in the **Views** list of the Sheets panel, ready to place on a
  sheet (see [Sheets and output](10-sheets-and-output.md)). One undo takes it all back.
- In the mark's **Inspector**, **View** links it to any view, or to **None**. While it's
  linked, **Reads** shows what the flag says, in place of **On sheet**.
- Until the view is placed on a sheet the flag reads `– / –`. Delete the view and the mark
  goes back to its own label and sheet.

## 4. Dimension text

Double-click a dimension's value. Under the value field are:

- **before** and **after** fields, for text either side of the value.
- **Chips** that toggle common text on and off: **×**, **Ø**, **±**, **TYP**, **REF**,
  **MIN**, **MAX**, **VIF**, **THRU** and **EQ**.

![A dimension's value editor with TYP chosen; the Inspector shows the same settings](../images/dimension-chips.png)

Pick a dimension (click its value once) for more in the **Inspector**:

- **Prefix** and **Suffix**, and the same chips.
- **Over line** and **Under line:** a line of text over the dimension line, such as
  `CLEAR OPENING`, and one under it, such as `TO FACE OF STUD`.
- **Show instead:** text shown in place of the value, such as `EQ`. The dimension still
  holds its value; only the text changes. (Dual units aren't shown with it.)
- **Tolerance:** what the size may be off by, written after the value. The menu starts at
  **None**; choose **Symmetric** (±), **Deviation** or **Limits** (an upper and a lower
  size) or **Fit** (a class such as `H7`), and its sizes appear under the menu. Choose
  **None** to take it off again.
- **Driven (reference)**, as in [Constraints and dimensions](02-constraints-and-dimensions.md).

## 5. Hide annotations, on the canvas or on sheets

Every dimension and annotation has two switches, in the **Inspector**'s **Show** section:

- **On the canvas.** Turned off, it isn't drawn and can't be picked. A hidden dimension
  still holds its value.
- **On sheets, in print and export.** Turned off, it stays on the canvas (marked with a
  struck-through sheet badge) but is left out of sheets, PDF, SVG, DXF and printing.

Once the drawing has views (see [Sheets and output](10-sheets-and-output.md)), **In views**
says which of them it's drawn in on sheets: **All views** (the default, which includes views
you make later), or only the ones you tick. A note meant for the detail alone, say, then
stays out of the plan. It's always on the canvas. If you delete the only view it was in, it's
left off sheets rather than appearing everywhere.

Shift+click picks several dimensions and notes to change at once. The right-click menu has
**Hide on canvas** and **Leave off sheets** too.

To bring hidden ones back, press Alt+H (or **View → Hidden things (faded)**, or click the
**3 hidden annotations** pill in the status bar). Hidden annotations then show faded, so you can pick
them and switch them back on. Alt+H again hides them.

Alt+D hides or shows every dimension and note at once (**View → Dimensions and notes**).
That's a view setting; it doesn't change the drawing.

## Notes and dimensions for one sheet

Everything above is drawn in the model, so it shows in every view of it. A note or
dimension meant for one sheet, at that sheet's scale, goes on the sheet instead: open the
sheet's tab and use **Note** or **Dimension** there. It shows only on that sheet, its text
is a paper size, and a dimension reads the model's true size through the view you clicked
in. See
[Notes and dimensions on the sheet](10-sheets-and-output.md#notes-and-dimensions-on-the-sheet).

## Annotations at print size

On the canvas, dimensions, notes, leaders and section and elevation marks show at the size
they print at for the annotation scale (**File → Drawing settings… → Drafting → Annotation
scale**). They
zoom with the drawing, so the canvas shows what a sheet view at that scale prints: at 1:50,
3.5 mm text stands 175 mm high in the model. Dashed, hidden, centre and phantom lines show
their printed dash lengths too (never shorter than the usual dashes on screen).

![The example plate at print size, its dimensions as big as a 1:1 sheet prints them](../images/annotation-print-size.png)

On the model the size has limits, so annotations read at any zoom: text of the drafting
height stops shrinking at 10 points on screen and stops growing at 40, and arrows and gaps
with it. Only sizes are limited. Dimension lines, labels and notes stay where you put them,
and what prints doesn't change. While the limits are in play the status bar says **Larger
than print** or **Smaller than print**; click it, or use **View → Zoom to print size**, to
see annotations as big as they print. Relation symbols, grips and temporary dimensions keep
one size on screen.

Zoomed far out, a number with no room for its text shows as a faint bar in its place; its
lines and arrows stay. Point at the bar or pick it to read it, or zoom in. In a view you work
in on its sheet, annotations are at print size at any zoom.

Set the annotation scale to the scale you'll print at. When it doesn't suit the drawing (a
building plan left at 1:1, say), its annotations read on the canvas but print too small, and
a hint at the foot of the canvas offers **Set annotation scale…**.

## The drafting style

The look of dimensions and notes is set for the whole drawing in **File → Drawing
settings… → Drafting**:

- **ISO 129** or **ASME Y14.5**. ISO writes text aligned above the dimension line; ASME
  writes it horizontal, in a break in the line.
- Text height, **Arrows** (closed, open, tick, heavy tick, dot, open dot, box, triangle, loop
  or none) and **Arrow size**, extension line gap and overshoot (**Ext. gap**, **Ext. past**), leading and trailing **Zeros**, and
  **Dual units**.
- **Ext. lines:** which extension lines are drawn: **Both**, **Start only**, **End only** or
  **None**. Where two dimensions meet, the line they share shows if either has it. **Ext. length**
  runs them to the geometry, or makes each a **Fixed** length back from the dimension line; one you
  have dragged by its grip stays where you put it.
- **Dim. lines** (**Line weight** on one dimension): how thick a dimension's lines print. Ordinates,
  levels, notes and callouts keep to 0.18 mm.
- **Value:** where a linear dimension's value goes: **Above**, **In line**, **Below**, or
  **Horizontal**. The line stops either side of a value set in it.
- **Fill background:** hides what is behind a dimension's text. Turn it off to see through it.
- **Marks**, how section and elevation marks are drawn: **Teardrop ring** (a ring with a
  solid pointer, the label over a short rule and the sheet under it), **Solid teardrop**
  (one solid shape with the label and sheet cut out of it; the default) or **Ring with
  caption** (the label alone in the ring, the sheet written beside it). Every mark in the
  drawing follows, on the canvas, on sheets and in exports. (DXF and DWG have no paper
  to cut text out of, so a solid teardrop is written there as a teardrop ring.)
- **Colour** on the canvas (paper output isn't affected), and a **Font** for all
  annotation and title-block text. A font you pick is kept inside the drawing, where its
  licence allows, so it looks the same on another computer and in PDFs.

Sizes are paper sizes: text set 3.5 mm high prints with capitals 3.5 mm high, whatever the
sheet's scale. A label you place keeps its distance from what it measures on paper too: one
10 mm off its line sits 10 mm off it on a 1:20 detail, a 1:100 plan and a 2:1 enlargement
alike.

**Annotation scale** is the scale the model's dimensions and notes are laid out for, picked from the same list as a view's (see
[Sheet scales](../reference/units.md#sheet-scales)) or typed under **Custom**. The canvas shows
annotations at print size for it, new text and drafting hatches are sized by it, and a new
sheet's view starts at it when the drawing fits.

### One dimension or note in its own style

Pick a dimension (or several, or a mark or note) and open the Inspector's
**Drafting style** section. Each row shows what it is drawn with. Change one, say
**Arrows** to **Tick** for a detail, and that setting becomes the object's own: its label
turns blue and a reset arrow appears beside it. Everything you leave alone keeps following
the drawing, so a later change to the drawing's style still reaches it.

- The reset arrow puts one setting back to the drawing's; **Reset all** puts them all back.
- **Units**, **Decimals** and **Round to** say how its value is written, whatever the drawing is
  in: levels in metres in a drawing in mm, say, or a size to the nearest 5 mm. **Angles** can
  read in degrees, minutes and seconds. You still type values in the drawing's units. A
  dimension that is rounded has a **~** before it, as does a level or a callout that a step
  rounds.
- **Named style** gives it a set of these under a name. Type a name in that menu to make one from
  how this looks, then pick it for others. A change of the style changes everything that follows
  it, in the model and on sheets, except what you changed on one of them yourself. Change it in
  **File → Drawing settings → Named styles**, or change one of its followers and press **Update
  style**.
- Text height (0.5 to 100 mm), arrows and arrow size, a dimension's extension lines, line
  weight, value and background, zeros, dual units and colour can be overridden. The
  standard and the scale belong to the drawing.
- For a different head at each end of a dimension, choose **Different ends** at the foot of
  its **Arrows** menu: the row becomes **Start** and **End**. The reset arrow beside **End**
  makes them the same again. (A radius has one end.)
- A note on its own has no **Arrows** row: each of its leaders has an end of its own. Its
  **Arrow size** sets how big those ends are, except for a leader with an **End size**.
- With several picked, a row says **Mixed** where they differ.
- A note keeps its own text size in its **Style** section, as before.
- **Drawing style…** at the foot of the section opens the drawing's settings.

## What you learned

- N places notes (with a leader if you start on geometry); **Center mark**, **Section mark**
  and **Elevation mark** are in the **Annotate** group (the last two in **Section mark**'s
  flyout).
- Double-click a dimension for before / after text and chips like TYP and EQ.
- Each annotation can be off the canvas or off the sheets; Alt+H shows hidden ones.
- The drafting style is the drawing's (**File → Drawing settings…**); a picked dimension or
  note can override any of it for itself, with a reset arrow to go back.

## Next

[Sheets and output](10-sheets-and-output.md).
