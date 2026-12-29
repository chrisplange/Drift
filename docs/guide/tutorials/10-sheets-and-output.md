# Sheets and output

**What you'll make:** an A3 sheet of the example plate with a title block, a 2:1 detail of
the bore drawn as a view on the canvas and placed on the sheet, and a PDF of it.

![An A3 sheet of the plate with the modern title block, and the Inspector's summary of its setup](../images/sheet.png)

Time: about 20 minutes.

## The idea

You draw in **model space**, at full size. A **view** is a named crop of the model at a
scale, like a Revit view with its crop region. You draw it on the canvas, where its crop
and name show. A **sheet** is a piece of paper with a title block. You place views on it,
and move them around the paper.

The sheet shows the view, not a copy of it. Reframe a view's crop, on the canvas or on a
sheet, and every sheet it's on follows (unless a sheet gives it **Own crop and scale**, see
below). One view can go on several sheets (Revit allows
only one). What you see in the sheet preview is exactly what prints.

## 1. Make a sheet

1. Open the example (**File → Open example**). Hatch the plate if you like (see
   [Fills and hatches](06-fills-and-hatches.md)).
2. Click **+** in the tabs over the canvas (or **New sheet** in the **Sheets** panel).
3. In the **Inspector**, click **Add a view of the whole drawing**.

Drift makes sheet **A-101**, A3 landscape, with the **Modern** title block, empty: the
sheet is shown, with a summary of its setup in the **Inspector**. **Add a view of the whole drawing**
makes a view, **View 1**, and places it to fill the drawing area, at the annotation scale
(**Drawing settings → Drafting → Annotation scale**) if the drawing, dimensions included, clears the
title block at it, and otherwise at the largest standard scale at which it does. (Views also go on
from the **Views** list, or with **V**: see below.) The next sheet you make is **A-102**,
and so on.

The tabs over the canvas are the model and each sheet: click one to show it. On a sheet,
scroll to zoom, drag with the middle button to pan, and press Shift+F to fit the
sheet. The rail holds what you can do on paper: **Select**, **Note**, **Dimension**,
**Line**, **Rectangle**, **Circle**, **Arc**, **Add view**,
**Detail view** and **Back to model**. The **Model** tab or **Back to model** returns to the model, and Ctrl+PgDn and
Ctrl+PgUp step through the tabs (Esc never leaves a sheet). Picking a drawing tool never takes you
from a sheet to the model either: **Line**, **Rectangle**, **Circle** and **Arc** (by their keys, the
rail, a menu or the command palette) draw on the paper there, **Measure** measures through the views,
and a tool that only works in the model (from a menu, a key or a panel, such as a block to place) says
so and is not taken. To draw in the model from a sheet, double-click a view to enter it; with
**Line**, **Rectangle**, **Circle** or **Arc** in hand and nothing begun, the double-click enters
the view with that tool, as the message at the foot of the sheet says.

Sheets are in the order of their tabs, which is the order they print in. To change it,
drag a tab (or a row of the **Sheets** list) to where it should go. Right-click a tab or
row for more:

- **Duplicate with views:** a copy right after it, numbered on (A-101 makes A-102, or the
  next number free), with its paper, title block and fields, and copies of its views. The
  copies are views of their own, so you can change them without changing the first. The
  revisions stay with the original.
- **Duplicate empty:** the same, without the views.
- **Sheet setup…:** its paper, title block and revisions (see below).
- **Move earlier** / **Move later**, and **Delete sheet**. With views on it, it asks
  first (the views stay in the model); an empty sheet goes at once. Undo brings it back.

## 2. Set up the paper and title block

Click bare paper on the sheet and the **Inspector** sums up how it is set up, such as "A3
landscape · Color". Click **Sheet setup…** there to change it. The same dialog opens from the
right-click menu of the sheet's tab, its row in the Sheets panel or bare paper on the sheet,
from **File → Sheet setup…**, and from the command palette. Changes show on the sheet as you
make them. Each is one undo step, and so is what you type in one go in a field; Ctrl+Z works
with the dialog open. Esc or **×** closes the dialog.

- **Sheet:** its **Number** (A-101), **Name** and **Status** (what it's issued for: type
  one, or pick **For review**, **For permit**, **For construction** and so on from the menu
  beside it). Its tab and the Sheets list show the number and name.
- **Paper:** **Size** (A4 to A0 and ANSI A to E, each with its dimensions), **Orientation**
  (**Landscape** or **Portrait**) and **Plot style** (**Color**, **Grayscale** or **Black &
  white**; see [Colour, greyscale or black & white](#colour-greyscale-or-black--white)).
- **Title block:** its **Style** is **Modern**, **ISO 7200**, **ASME Y14.1**, **Border only**
  (the ISO border and centring marks, no title block) or **None** (blank paper: nothing
  printed, for boards and sheets placed into a layout program; the drawing area is the paper
  less a 5 mm print margin). Drawings that chose **None** before blank paper came in open as
  **Border only**, so they print as before. **Template** loads a title block from a file,
  saves this one, or opens it to [edit](#edit-a-title-block). Then the fields:
  title, company, drawn by, checked, material and date (**Today** fills it in). The scale,
  the sheet number ("1 / 2") and the revision fill themselves in. You can also click any of
  the title block's text on the sheet and type there.
- **Revisions:** **Add revision** adds a row with the next letter, today's date and the
  author. The latest revision shows in the title block.
  For a revision that goes on several sheets, use the drawing's own list instead: see
  [One list of revisions](#one-list-of-revisions).
- **Project settings…:** what every sheet shares, the logo included (see below).

### Edit a title block

**Sheet setup → Title block → Edit…** opens the sheet's title block in an editor. It works on
a copy, so any of the built-in styles is a fine place to start.

- **Click** something in the preview, or in the list, to pick it. **Drag** it to move it, or drag
  one of its grips to resize it. It comes to rest on the edges of what is around it; hold **Alt**
  to place it freely. The arrow keys nudge it, and **Delete** deletes it.
- **Add** puts in a line, box, fill, text, field, cell, click spot or logo. The settings beside
  the list are the picked item's. The button at the end of a text's row inserts one of the
  sheet's fields, such as `{number}`.
- **Block and border**, at the top of the list, has the block's name, size and place, the
  revision table's style, and the border.
- **Shown on** tries it on other paper, and **With a logo** with or without one. Across the
  sheet, **Keeps to** says which side an item stays by as the paper gets wider.

**Apply** puts it on this sheet, in one undo step. **On every sheet**, back in Sheet setup, puts
it on the others. **Save as…** writes it to a file for other drawings.

### Share a title block between sheets

A **title block master** is a title block that sheets share: change it once, and every sheet on it
changes.

1. In **Sheet setup → Title block**, open the **Master** menu, type a name under **New from this**
   and click **Add master**. This sheet follows it now.
2. On the other sheets, choose it from the same menu. Pick several in the Sheets panel to set them
   up together. A new sheet follows the last sheet's master, on the same paper.
3. **Edit…** and **Load…** on any of those sheets now change the master, and so all of them. The
   number, names, dates and other text stay each sheet's own.

Choose **None** to take a sheet off its master: it keeps its title block, as its own. **Edit
masters…** goes to **File → Drawing settings → Title block masters**, which renames and deletes
them. The first time you edit a built-in style it takes the border of the paper it is shown on, and
keeps that on other sizes.

A master can have **guides**: lines on the screen, never printed, that views, notes and drawn points
snap to on every sheet that follows it. Right-click bare paper and choose **Add vertical guide** or
**Add horizontal guide**, or type their places in Drawing settings. **View → Sheet guides** hides
them.

### The project

**File → Drawing settings → Project** holds what every sheet's title block shares: the
project's **Name** (the title on every sheet), **Number**, **Client**, **Address** and
**Company**. Your first sheet names the project after the file; change it once here and
every sheet follows.

**Logo → Choose SVG…** there puts a logo in every sheet's title block. It's kept in the
drawing, and new drawings start with it.

A sheet's own **Title** or **Company**, typed in Sheet setup, wins over the project's.
Left empty, the field shows the project's in grey ("· from project").

**Title block fields** says what else the title blocks carry:

- **Mechanical:** each sheet's material.
- **Architectural:** the client, the project number and each sheet's status, and on paper
  A3 and larger the address too. Material is left out.

A drawing from an earlier version of Drift, with the same title (or company) on every
sheet, opens with it as the project's.

### Fields of your own

Under **Your own fields** in the same place, type a name such as `Phase` and choose **Add**. What
you type beside it is on every sheet; a sheet that needs another value has its own in **Sheet
setup**, under the title block. Write `{Phase}` where you want it: in a title block template, a
sheet note, a table's cell or the names of exported files. **Insert field** lists it with the
others, and a sheet index can have a column of it. The **×** beside a field takes it off the
drawing, with every sheet's value.

### Several sheets at once

In the **Sheets** panel, **Shift**-click or **Ctrl**-click to pick several sheets; the one on the
canvas stays. The filter above the list narrows it by number, name or group. Then right-click one
of them:

- **Set up 3 sheets…** opens **Sheet setup** for all of them. **Mixed** means they differ; what you
  change goes to every one, in one undo step. Number, name, title and revisions stay each sheet's
  own.
- **Renumber…** counts on from the number you type under **Start at**: `A-101` gives A-101, A-102,
  A-103. You see the old and new numbers first.
- **Group** puts them in a group.

A number that two sheets have is shown in the warning color. Drift says so but doesn't stop you.

### Groups of sheets

Put sheets that belong together in a group: right-click one in the Sheets panel or on its tab,
then **Group**, or choose its **Group** in Sheet setup. The panel shows each group under its name;
click the name to fold it. A group's sheets are always next to each other, in the tabs and in
print too. Drag a sheet under another name to move it to that group. Right-click a name to rename
the group or move it.

## 3. Draw a view on the canvas

1. Click the **Model** tab (or **Back to model** on the rail) to go back to the model.
2. Pick the **View** tool (**Annotate → View**, or under **Annotate** in the tool palette).
3. Drag a rectangle round the bore, or click two opposite corners.

The new view is called **View 2**, at the scale of the last view made. Its crop shows as a
dashed rectangle with its name and scale above it. It's picked, with grips, and you're back
on the select tool. The top bar shows the view:

4. Type `Detail A` for its name, and choose **2:1** from the scale menu.

![The Detail A view's crop round the bore, picked with its grips](../images/view-crops.png)

With the select tool:

- **Click a crop's edge or name** to pick its view. Geometry under the pointer comes first,
  so a crop never gets in the way of picking a line.
- **Drag a picked crop's grips** to reframe it, or **drag its edge or name** to move it.
- **Esc**, or a click anywhere else, lets it go. **Delete** deletes the view. If it's on a
  sheet, Drift asks first, in a small dialog.

### Showing and hiding crops

Crops and their names are for working on the canvas. They never print or export.

- **View → View crops** (Shift+Alt+B) shows or hides every crop.
- A view's own **Crop** switch (in the top bar, or **Show crop** in the Inspector once it's
  on a sheet)
  hides just that one,
  like Revit's **Crop Region Visible**. A hidden crop can't be picked on the canvas, but you
  can still pick its view in the list. Its crop then shows faintly while picked.

## 4. The Views list

The **Views** section of the Sheets panel lists every view in the drawing, with its scale
and the sheets it's on (or **not placed**). Each sheet in the list above also shows the
views on it, under its name. With many sheets, click the **Sheets** heading to fold that list
and bring the views up.

- **Filter views** narrows the list to the names containing what you type (any case; the
  **×** or Esc clears it). **Not placed** lists only the views on no sheet yet.
- **Click** a view to pick it. Its crop shows on the canvas with its grips. **Ctrl-click**
  adds another, **Shift-click** picks the run between.
- **Drag** a view onto a sheet (its row above, or the paper) to place it. Several picked
  views go together, each on free paper clear of the others, as one undo step (dropped on
  the paper, the first goes at the pointer). Views that no free paper is left for stay off
  the sheet, and the status bar says how many. Their right-click menu has **Place N views
  on** the open sheet, **New sheet for each view** and **Delete views**; the Delete key
  deletes them all too, asking first if any is on a sheet.
- **Double-click** it, or right-click it for **Zoom to view**, to see its crop in the model.
  Chosen while a sheet is shown, **Back to sheet** then appears at the bottom of the rail
  (and in the command palette): it returns to that sheet as you left it, with its zoom and
  what was picked.
- **Right-click** it for its actions. In the Views list: **Place on** the open sheet (the
  item names it; **Place again on** if it's there already), **Zoom to view** and **Delete
  view**. Under its sheet, the same list as everywhere else a view is on a sheet: **Fit
  scale to frame**, **Fit frame to drawing**, **Fill drawing area**, **Turn 90°**, **Zoom to view**, **Move to
  sheet**, **Remove from sheet** and **Delete view…**. Dragging it onto another sheet's row moves it too.
- **Duplicate view** (same menus) makes a second view of the same part of the model, with
  the same scale, layers and switches, named "… copy"; nothing in the model is copied.
  **Duplicate view with notes and dimensions** also draws in the copy what is drawn in
  this view alone, and on a sheet copies the sheet's notes and dimensions through it.
  **Duplicate with contents** is the one that copies the geometry too.
- **Referenced by** lists the section and elevation marks that point at the view. Click
  one to pick it in the model.
- **Delete view** (on its right-click menu) deletes it. If it's on sheets, the item reads
  **Delete view…**: Drift asks first, naming the sheets, and deleting takes it off them
  all. Marks that pointed at it are unlinked in the same step. Undo brings it all
  back. With a view's crop picked on the canvas, the Delete key, the right-click menu's
  **Delete view…** and **Delete view…** in the command palette do the same.
- On a sheet, right-click a view for the same list, with **Remove from sheet** (it stays
  in the model, for placing again) beside **Delete view…**.

## 5. Put the view on the sheet

1. Click the sheet's tab, **A-101**.
2. Drag **Detail A** from the **Views** list onto the sheet, and let go where it should go.
   You can also right-click it for **Place on A-101**: Drift puts it beside the views already there.

**Add view** in the rail (or V on a sheet) makes a view from the sheet: the canvas shows
the model with the **View** tool, you drag the crop, and you're back on the sheet with the
new view picked in the **Views** list. It goes on no sheet by itself: drag it onto this
one, or another, when you want it there. Esc gives up.

The view goes on the sheet with its title under it. Its frame is its crop at its scale: a
50 × 40 crop at 2:1 is 100 × 80 mm on the paper.

![A sheet with the main view and a framed 2:1 detail of the bore](../images/sheet-views.png)

On the sheet:

- **Drag a view** to move it on the paper. It stays inside the border (hold Ctrl to take it
  past). A view that fills the drawing area has nowhere to go, so a plain drag on it does
  nothing.
- **Drag its handles** to crop it. The drawing stays where it is on the paper, and the
  view's crop in the model changes with it.
- **Alt-drag** inside it to slide the drawing within the frame. This moves the crop over
  the model.
- **Pick several views** with Shift-click or Ctrl-click (each click adds a view or takes it
  out), a box dragged on the paper (left to right: views wholly inside it; right to left:
  views it touches; Shift adds them, Ctrl toggles them), or Ctrl+A for every view
  on the sheet. Drag any one of them and they
  all move, keeping their places relative to each other, in one undo step. The arrow keys
  nudge the picked views a millimetre (ten with Shift). Delete takes them off the sheet;
  the **Inspector** lists them, with **Remove from sheet** and **Delete views…**. Handles
  for cropping show only with one view picked.

Cropping or sliding a view changes it on every sheet it's on, and on the canvas. To frame it
differently on one sheet, pick it there and tick **Own crop and scale** in the **Inspector**.

To keep something where it is, right-click it on the sheet and choose **Lock**. A locked view,
note or table isn't moved, resized or deleted until you **Unlock** it; what it says or shows can
still be changed. To move things together, pick them and choose **Group** (Ctrl+G): a click on
one then picks them all. **Ungroup** (Ctrl+Shift+G) takes them apart.

Views snap as you drag them: their edges and middles line up with other frames and the
drawing area, and drawings at the same scale line up level or in line with each other. A
view moved in beside others also stops where two gaps come out equal: midway between its
neighbours, or as far from the next view as that one is from the one after, and a dashed
mark across each gap shows it. Dashed guides show what lined up. Hold Ctrl to place freely.

To put a view where its counterpart sits on another sheet (the first floor plan where the
ground floor plan is), trace that sheet: right-click its tab or its row in the Sheets panel
and choose **Trace under the current sheet** (or, for the sheet before this one, search the
commands for **Start tracing the previous sheet**). Its page shows faintly, in one blue
tint, under the sheet you are laying out, with the frames of its views outlined, and a view
you drag lines its frame and its drawing up with them. (Equal gaps are still found between
this sheet's own views, and notes don't line up with a traced sheet.) The rail shows which
sheet is traced, with a slider that sets how strongly it shows and a close button; on the
slim rail, click the tile for them. **Stop tracing** is also on the sheet's menu and in the
command palette. A traced sheet is never saved, printed or exported.

### The views on a sheet

Pick a view by clicking it on the sheet, or under its sheet in the **Sheets** panel. The
**Inspector**'s title names it and the sheets it's on ("A-101  Ground floor · also on
A-104"). Its **⋯** menu holds what you can do with it, the same list as its right-click menu:
**Fit scale to frame**, **Fit frame to drawing**, **Fill drawing area**, **Turn 90°**, **Zoom to
view**, **Move to sheet**, **Remove from sheet** and **Delete view…**. Below are two sections.
**View** is the view itself, shared by every sheet it's on:

- **Name:** its name, as the canvas and the marks show it.
- **Scale:** choose from the menu, or type one under **Custom** at its foot (`1:75`,
  `5" = 1'-0"`, `2:1`) and press Enter. The crop stays as it is in the model, so the frame
  grows or shrinks on every sheet the view is on. The menu is the one the annotation scale
  uses: metric scales from 10:1 to 1:10000, architectural scales from 2" = 1" and full size
  (1" = 1") through 6" = 1'-0" down to 1/32" = 1'-0", and engineering scales (1" = 10' to
  1" = 200'), with your drawing's units first. See
  [Sheet scales](../reference/units.md#sheet-scales).
- **Width** and **Height:** the size of its crop in the model, in the drawing's units. Type
  one and the frame grows or shrinks about its middle, as far as the edge of the drawing
  area (a round detail has a **Diameter**).
- **Template** gives the view settings it shares with others: see
  [View templates](#view-templates).
- **Shows:** **Dimensions**, **Notes**, **Construction**, **Fills** (with hatches), **Text** and **Opening marks** (each door's, window's and opening's mark in a ring beside it; off to start with). **Construction** puts the view's construction geometry on the sheet as thin, light grey
  dashed lines (off to start with). It prints and exports to PDF and SVG as the preview
  shows it, in the sheet's **Colours**. Points and an import's fill edges stay out.
- **Layers:** reads **All layers** (**All visible layers** when some are hidden in the
  **Layers** panel), or how many of those it draws ("3 of 12 layers"). Open it and
  untick a layer to leave it out of this view, wherever the view is placed: a setting-out
  layer in the plan but not in the details, say. **All** and **None** set them all, and with
  many layers a search box finds one. Dimensions and notes on nothing but that layer's
  geometry go with it. A layer hidden or set not to print in the **Layers** panel is greyed
  out here: it's off in every view.
- **Layer looks:** **Add layer look** gives a layer a color, weight or line type of its own in
  this view, or **Halftone**, which prints everything on it at half strength: a plan behind a
  ceiling layout, say. What you don't set follows the layer, and **Reset** puts it all back.
- **Hidden** appears once the view hides something by itself: see
  [Hide or restyle one thing](#hide-or-restyle-one-thing).
- **Model canvas:** **Show crop** shows its crop and name on the model canvas (they never
  print).
- **Referenced by:** the marks that point at the view, when there are any.

**On this sheet** is how this sheet shows it:

- **Crop:** **Own crop and scale** frames the view on this sheet alone. **Scale**, **Width**,
  **Height**, **Dimensions** and **Notes** then move down here and change this sheet only;
  dragging its edges does too. Its name, layers and the rest stay shared. Untick it to go
  back to the view's crop and scale.
- **Shows:** which view this placement shows. Pick another and it takes this one's place,
  where it is on the paper, with the same title and border settings; the sheet's notes and
  dimensions through it stay on what they point at. The menu marks the views already **on
  this sheet**, and with many views has a search.
- **Prints:** **Title** prints its name, with the scale beneath it, under the view;
  **Border** prints the frame's outline.
  **Halftone** prints all of it at half strength. **See-through** leaves out its own paper, so a
  view or a traced sheet under it shows.
- **Plot style:** **As sheet**, or colors, grays or black and white for this view alone.
- **The title**, once it is ticked, can be dragged on the sheet: the view stays, and the title
  goes on following it. **Title text** replaces the view's name on this sheet, **Rule** gives the
  line a length of its own, and **Under it** adds a **Scale bar** and the sheets the view is **Referenced on**.
- **Angle:** turns the view a quarter turn clockwise or counterclockwise on this sheet, about
  its middle. Its title, notes and bubbles stay level, and dimensions read from the bottom or the
  right. Text made with the **Text** tool turns with the drawing. A north arrow in the view turns
  with it, and so does one beside the only plan on the sheet; otherwise Drift asks you to check
  it. (A block used as a north arrow is yours to turn.)
- **X** and **Y:** where the middle of its frame is, measured from the lower left corner of
  the sheet's drawing area (in mm, or in inches in an imperial drawing). Type the same
  numbers for a view on another sheet and it sits in the same place there. A typed place
  stops at the edge of the drawing area, as a dragged view does.

In the **⋯** menu, **Fit scale to frame** picks the largest scale at which the whole drawing
fits the frame, centred (the frame stays as it is on the paper, and the crop changes to
suit). **Fit frame to drawing** does the opposite: the drawing stays where it is, at its
scale, and each side of the crop closes in on what the view draws in it (its dimensions,
notes and fills too), with a little room around it. It never opens the crop out: a side
that cuts through the drawing stays where it is. **Fill drawing area** frames the view to
the sheet's whole drawing area, after a change of paper size, say. **Turn 90° clockwise** and
**Turn 90° counterclockwise** turn it, and the other views picked with it. A view that fills the
sheet keeps its frame, so it takes in another part of the model once it is turned.

If the views on a sheet have different scales, the title block's scale reads **As shown**.

Each view on a sheet has a number, shown in the ring beside its title when the sheet has
more than one view. A view takes the lowest free number when it's placed (1, 2, 3 on a new
sheet) and then keeps it: placing or removing other views, or changing which is drawn over
which, renumbers nothing. To change it, click the ring and type, or type it under **On this
sheet → Number** in the Inspector; it can be letters too (`A1`), up to six characters. A
number another view on the sheet already has is refused, with a message. A section or
elevation mark linked to the view reads that number over the sheet's number (`2 / A-101`),
on the canvas and in print. When a view is on several sheets, marks read the first one.
See [Annotation](09-annotation.md) for **Make view**.

Views are drawn in the order they were placed, the newest on top. With a view picked,
**Object → Arrange → View to front** and **View to back** (also in the view's right-click
menu on the sheet and in the command palette) draw it over or under the sheet's other views.
The sheet's own notes, dimensions, lines and fills are always over the views. With one or more
of those picked, **Bring to front**, **Bring forward**, **Send backward** and **Send to back**
(**Object → Arrange**, their keys, the right-click menu or the Inspector) move them over and
under each other. Until you do, fills are under lines, and lines under notes and dimensions.

In a drawing saved by an older Drift, views are numbered by their order until the first
time you place, remove or reorder a view on that sheet; from then on each keeps the number
it had.

**Align with** lines the picked view up with another one: **Left**, **Centre**, **Right**,
**Top**, **Middle**, **Bottom**, **Drawings level** or **Drawings in line**.

With several views picked (Shift-click, or drag a box on the paper), the Inspector, the
right-click menu and **Object → Align on sheet** line them all up at once: their left,
center or right in line, or their top, middle or bottom level. The view you clicked last
stays where it is and the others go to it. With three or more picked, **Space on sheet**
spaces them evenly across or down the sheet, between the outermost two, by their centers
or with equal gaps. Sheet notes picked along with the views line up and space with them,
by their text; with only notes picked, the first one you picked stays (of notes picked
together with a box, the oldest). The status line names what the others were lined up
with. A view stops at the sheet's border, as it does when you drag it, and a view that
fills the sheet stays where it is. Each is one undo step.

**Remove from sheet** (in the Inspector's **⋯** menu, or Delete on the sheet) takes the
picked view off
the sheet. The view
stays in the drawing, in the **Views** list, to place again. A sheet can be empty.

### Notes and dimensions on the sheet

Notes and dimensions drawn in the model are laid out for the annotation scale (see
[The annotation scale on sheets](#the-annotation-scale-on-sheets)). For a sheet that needs
its own, at its own scale, put them on the sheet itself, as in
AutoCAD's paper space or a Vectorworks viewport's annotations. With a sheet's tab open, the
rail has **Note** (N) and **Dimension** (D) beside **Select** (S). Esc gives up a pick in
progress, then puts the tool down.

- **Dimension:** click a line, circle or arc inside a view (or two points, two lines, or a
  point and a line), then click where the dimension goes, inside the view's frame or out
  of it. It measures the model through that view and reads the model's true size whatever
  the view's scale: 4200 at 1:50 and at 1:20 alike. Its text and arrows are their paper
  size, so a 1:100 plan and a 5:1 detail both read at 3.5 mm. In the tool's **Chain** or
  **Baseline** mode a row goes on as it does in the model: after the first dimension, each
  click on the next point or line adds the next one, through the same view and on one
  line, until Esc, Enter or a right-click (B switches between chain and baseline). In
  **Angle (3 points)** mode, click a corner and a point on each side. Each
  one is its own undo step, and with **Overall** on, the row ends with its overall.
- **Note:** click the paper for a note there. Click geometry inside a view first for a
  leader tied to it, then where the text goes; Shift+click more geometry for more leaders.
  Alt+click inside a view starts a leader at that spot of the model, on geometry or not.
  Type the text in the Inspector.

What they make belongs to the sheet. It shows on that sheet only: not in the model, and not
on another sheet that shows the same view. It prints with the sheet and is in its PDF and
SVG. In DWG and DXF the layouts of the sheets have it; the
model in them doesn't.

A sheet dimension is a reference: it reports the size and never holds it, so it can't
over-define the sketch and never moves anything on its own. When the model has a dimension
that drives the same size (one it was brought from, say), double-click the sheet's to type
a new value: that sets the model's, as SolidWorks does with a drawing's model dimensions. A
sheet dimension with nothing driving it in the model says so in the status bar.

Double-clicking a driving dimension of the model's where a view shows it does the same.

Sheet dimensions on one line that meet end to end in one view are a chain, and can be
worked on as one. Drag one by its line and the whole chain moves (hold Alt to move it
alone; dragging by its text slides its label). Right-click a picked dimension for the rest:

- **Select dimension chain** picks every dimension of the chain. A double-click on one that
  drives nothing does the same.
- **Add point to chain**, then click a point inside the view: the dimension across it
  becomes two, or the chain grows at its end. For a chain square to lines (between walls,
  say), a line alongside them can be clicked too. An aligned chain takes only points on
  its own line.
- **Remove point from chain**, then click a point of the chain, anywhere along its
  extension line: the two dimensions that meet there become one.
- **EQ on chain** writes EQ in place of every value. Choose it again for the values. A
  dimension with text of its own keeps it. When the dimensions are all the same and an
  overall runs across them, the overall gets the count and size below it (4 × 250), and
  loses it again with the EQ. EQ is text: it does not hold the dimensions equal, and the
  status bar says when they are not.

Add and Remove keep taking clicks until Esc or a right-click, and each click is one undo
step. A radius dimension on a sheet has **Radius** and **Diameter** in the Inspector, to
switch it after it is placed.

A dimension's two ends and a leader's tip
follow the model: change the geometry, move the view on the sheet, pan its crop or change
its scale, and they go along. A note's text stays where you put it on the paper.

With **Select**, click one to pick it. Drag a note's text or a dimension's label to move
it (Esc during the drag puts it back); double-click a note to type in it; Delete deletes
it. A note's text lines up as a view does: its edges and middle with the other notes', the
views' frames and the drawing area, and evenly between its neighbours (hold Ctrl to place it
freely); its **X** and **Y** in the Inspector place the middle of its text by typing, from
the lower left corner of the drawing area. A dimension's label dragged near another parallel dimension's line snaps
level with it, and a dashed guide shows which (hold Ctrl to place it freely). Shift+click several parallel
dimensions, then right-click for **Align dimensions** (on the first one's line) or **Space
dimensions evenly** (three or more, between the outermost two); they line up on the paper,
from one view or several. The Inspector has a note's text,
**Font**, height, bold, italic and underline, alignment, **Spacing**, **List** (numbers or
bullets), **Wrap** (tick it and type the width its lines break at), **Angle**, frame and
background (see [Notes](09-annotation.md)), and a dimension's prefix, suffix, the line below, text in place of the
value and **Tolerance** (None, or a kind and its sizes). Under **Leaders** each of a note's
leaders has its own end (an arrow, a tick, a dot, a box and more) beside it, and **All
leaders** sets them together; **End size** and **Attach** under them are for the leader you
have picked, or all of them (see [Leaders](09-annotation.md)). A dimension can have a
different head at each end: **Arrows › Different ends**. Both have a **Drafting style** section, the same as the model's: a dimension's
text height, arrows and arrow size, extension lines, line weight, where its value goes
and its background, zeros, dual units and colour, and a note's arrow size and colour, each the drawing's
until you change it, with a reset arrow to go back. Each change is one undo step; a run of
typing in one field (a note's text, a dimension's prefix or a tolerance's size or fit) is
one step too.

Pick several (Shift+click) and the Inspector shows what they share: several notes how their
text is set and their leader ends, several dimensions their tolerance, and any of them the
drafting style. A row says **Mixed** where they differ, and a change goes to them all as
one undo step.

Views, notes and dimensions on a sheet copy like anything else. Pick them (Shift+click for
several, or drag a box), then Ctrl+C or Ctrl+X. Ctrl+V holds the copies on the pointer
until a click puts them down, on this sheet or another one; Ctrl+Shift+V puts them at the
same spot on the paper they were copied from, which keeps a view in the same place from
sheet to sheet. Shift+D does both at once: the copies are on the pointer, and Esc lets
them go. A copied view is the same view placed again (**Duplicate with contents** on its
right-click menu makes a new view with its own geometry). The dimensions placed on it, and
the notes that point only into it, come with it, tied to the copy. Views stay inside the
sheet's border. Copies stay on sheets, in the drawing they were made in: pasting one into
the model does nothing.
A sheet note can name the sheet's fields, and reads them wherever it is drawn: write
`SEE {number}` and the note reads the sheet's drawing number, on the sheet, in the PDF and
in the SVG, and reads the new one when the sheet is renumbered. Under the note's text in
the Inspector, **Insert field** lists them and writes the one you choose where the caret
is, or over what is selected: the caret in the Inspector's box, or the one in the note
itself if you were typing it on the sheet (that typing ends, and the Inspector's box takes
over after the field). You can also type one yourself, in the Inspector or on the sheet.

- The fields are the ones a title block template has: `{title}`, `{name}`, `{number}`,
  `{company}`, `{author}`, `{checked}`, `{date}`, `{material}`, `{status}`, `{project}`,
  `{project_number}`, `{client}`, `{address}`, `{rev}`, `{rev_date}`, `{rev_description}`, `{scale}`, `{sheet}` (this sheet's
  place, as `2 / 5`), `{sheet_no}`, `{sheets}`, `{size}` and `{paper}`.
  `{client|TBC}` reads `TBC` while the client is empty.
- A note with a leader into a view also has `{view}` (the view's name), `{view_scale}`,
  `{view_number}` and `{view_sheet}` (the number of the sheet it is on), from the view its
  first such leader points into. In a note with no leader into a view they stay as written,
  or read their stand-in (`{view|-}`).
- To refer to a view anywhere in the set, choose it under **View** in the note's Inspector:
  `SEE {view_number}/{view_sheet}` then reads `SEE 3/A-501`, and follows the view when it is
  moved or renumbered. If the view is placed more than once, choose which under **Reads**.
- The note keeps the field as you wrote it. While you type in a note on the sheet it shows
  what you wrote, braces and all, and what the fields read when you finish.
- A note whose fields all read empty (`{client}` alone, before there is a client) is
  drawn as written, so it can still be seen and picked; it reads the client once there is
  one.
- Anything else in braces is left as written. To write a field's own name, double the
  opening brace: `{{number}}` reads `{number}`.
- A note written before sheet notes had fields, with one of these names in braces, now
  reads the field. Double its opening brace to get the words back.
- A version of Drift from before this shows and prints the braces as written; the note
  itself opens unchanged.

When what one is tied to goes, it goes the way the model's own do, in the same undo step:

- Delete the geometry, and a dimension on it is deleted with it. A note loses the leaders
  that pointed at it and keeps its text where it was.
- Make the geometry into a block, or change a curve into one of another kind that the
  dimension can't measure, and the same happens: in the model it is no longer there to
  point at.
- Take the view off the sheet, or delete the view, and the same happens to what was tied
  to the model through it.
- **Move to sheet** takes a view's dimensions, and the notes that point only into it, to
  the other sheet with it. A note that also points elsewhere stays, without its leaders
  into the view.
- **Duplicate sheet** with its views copies them onto the copy, tied to the copy's views.
  Without views, only notes on the paper alone come along.

Undo brings the geometry or view back with everything that was tied to it.

Center marks, callouts, ordinates and section and elevation marks are drawn in the model.

### Hide or restyle one thing

To leave one thing out of a view, right-click it in the view on the sheet and choose **Hide in
this view**: a line, text, block copy, fill, wall, door, window, dimension or note. It goes from
that view on every sheet, and from print. Your other views and the model keep it. To hide several
at once, double-click the view to work in it, pick them, then right-click one.

To get something back, press Alt+H (or tick **Show hidden** in the view's Inspector). What the
views hide shows faded; it still doesn't print. Right-click a thing and choose **Show in this
view**, or click **Show all** in the Inspector.

**Restyle in this view** gives one thing a color, weight or line type of its own there, or
**Halftone**. It opens in the view's Inspector, where **Reset** takes it off. Dimensions and notes
can be hidden but not restyled.

A hidden wall takes its doors and windows with it. Schedules still count what a view hides.

### Detail callouts

Pick a detail view to change its callout, the outline on the view it is of:

- **Bubble** shows the detail's number over its sheet in a ring, instead of its letter. Drag the
  ring where you want it, or type how long its **Leader** is. A new detail follows the last one
  you drew: a bubble if that has one, a letter if not.
- **Beside it** is a short label, such as `SIM`.
- **Hide → Below a scale** leaves the callout off views at a smaller scale.
- **Reads** chooses which placement it refers to, when the detail is placed more than once.

### View templates

When several views should show the same things, set them up once. Pick a view that looks right,
open **Template** in the Inspector, type a name under **New from this** and choose **Add
template**. Then give it to the other views: pick one, or several, and choose it under
**Template**, or right-click them for **View template**.

What the template sets is greyed on those views. To change it, open **File → Drawing settings →
View templates**: every view that follows it changes. Each setting can also be left **By view**.
A **layer combination** is a template that sets only which layers show; **New layer combination**
makes one.

Choose **None** to take a view off its template. It keeps the look it has. Scale and crop are
always each view's own.

### Tags

A note can read what its leader points at. Point one at a door and write `{mark}`, or choose it
from **Insert field**, which lists what that thing has:

| Points at | Fields |
|---|---|
| A door, window or opening | `{mark}`, `{type}`, `{kind}`, `{width}`, `{leaf}`, `{height}`, `{sill}`, `{head}` |
| A block | `{type}`, `{block}` |
| A wall | `{thickness}`, `{height}` |
| A fill or hatch | `{area}` |
| A [room](15-openings.md#rooms) | `{room}`, `{room_number}`, `{area}` |

To point a leader at a fill or a room, **Alt**+click inside it with the Note tool, or drag a leader's end
there.

**Tag all** does it for a whole view. Right-click the view, then **Tag all**, and choose
**Doors**, **Windows**, **Openings**, **Blocks**, **Walls**, **Fills** or **Rooms**; beside each is
how many have no tag yet. Doors get their mark in a circle, windows in a hexagon, blocks their type,
walls their thickness, fills their area, and rooms their number, name and area. Run it again after adding doors and only the new ones are
tagged.

A tag is a note: drag it, type in it, or change its frame and size in the Inspector. It follows
the drawing, so a door given another mark, or a block that is moved, is right on every sheet. If
the thing is deleted its tag goes too, unless you wrote words of your own in it.

#### Lines on the paper

While a sheet is shown, **Line** (L), **Rectangle** (R), **Circle** (C) and **Arc** (A), by
their keys, the sheet's rail, the **Draw** menu or the command palette, draw on the paper itself, in paper millimetres. A message at the foot of the sheet says so for as long as the tool is in
hand: *Drawing on sheet*, beside an amber dot. The status bar says what the next click does, as
it does on a sheet for **Note**, **Dimension**, **Measure**, a chain taking clicks and a detail
view being drawn. What they make belongs to the sheet and is tied to nothing in
the model, so it stays where you put it whatever the views do: a matchline, a border round
a group of views, a triangle round a revision.

- **Line:** click its points, then press Enter or right-click (or click the last point
  again). More than two clicks make a polyline; click the start to close it. Hold Shift to
  keep to 45° steps.
- **Rectangle:** click two opposite corners. Hold Shift for a square.
- **Circle:** click its centre, then a point on it.
- **Arc:** click its centre, where it starts, then where it ends. It goes the way you move
  the pointer from its start. (The paper has this one arc, whichever of the model's arcs you pick.)

A point snaps to the corners and middles of the views' frames and the drawing area, to
notes and to other lines (hold Alt to put it exactly where the pointer is). Esc lets go of
the points clicked so far, then puts the tool down.

Pick a line and the Inspector sets its **Weight**, **Line type** and **Color**, and for a
shape with two ends the head at its **Start** and **End** (the same heads dimensions and
leaders have).
Drag a line to move it, or one of its square grips to move a corner, an end or a centre, or
to change a radius. Lines are picked, boxed, copied, pasted, duplicated and deleted along
with the sheet's notes and dimensions, and print as drawn, under them.

#### Fills, hatches and white-outs on the paper

**Fill** (H) on a sheet fills an area of the paper. Drag a rectangle, or click corners and
close on the start (or press Enter or right-click). The bar at the top sets what it fills
with, and pressing H again switches between solid and the hatch you last used:

- **Solid:** a colour, as strong as its **Opacity**.
- **Paper:** a white-out. It hides whatever part of a view is under it, on screen and in
  print; nothing in the model changes.
- **Hatch:** a pattern at its size on paper. One with a real size, such as brick, is set at
  the drawing's scale.

A fill belongs to the sheet and stays where you put it. Click anywhere inside to pick it, and
the Inspector sets its fill and an **Outline** with a weight, line type and colour. Drag it, or
its square grips, as you would a line. A double-click on a fill over a view still enters the
view.

#### Symbols on the paper

**Symbol** on the sheet's rail opens a menu of things to put on the paper. Each click places
one, and the tool stays in hand until Esc.

- **North arrow:** click where it goes, then turn it by the grip at its top or type its
  **Angle**.
- **Scale bar:** click on or beside a view. The view it will read is outlined. It is divided at
  round lengths in the drawing's units, and its marks follow if you change that view's scale.
  **View** in the Inspector points it at another view.
- **Break line:** click its two ends (Shift: 45° steps).
- **A block:** any block of the drawing, at a size on paper that no view's scale changes.
  Clicking a block in the **Blocks** panel while a sheet is shown does the same. The block goes
  in as it was drawn, not as one of its types.

Pick a symbol to move it, or drag its grip to turn and size it; the Inspector has its size and
angle. A scale bar goes along when its view is moved, copied or taken off the sheet.

#### One list of revisions

**Drawing settings → Revisions** has the drawing's revisions, first to last. **Add revision** adds
one; open it with the arrow at its right for who it is **By**, who it was **Issued to**, and
**Sheets**, where you tick the sheets that have it, or pick **On every sheet**. Change it there, in
**Sheet setup** or on a sheet, and it changes on every sheet that has it.

- **Issued** locks a revision's text until you untick it.
- In **Sheet setup**, **Add from drawing** puts one on that sheet, and × takes it off that sheet
  only. × in Drawing settings takes it off them all.
- **Collect from sheets** (or **Collect revisions** in the command palette) makes the list from
  revisions typed on single sheets. No sheet's table changes.

A sheet can still have revisions of its own. Notes and title blocks can show the latest one's
`{rev}`, `{rev_date}` and `{rev_description}`.

#### Revision clouds

**Revision cloud** on the sheet's rail draws a cloud round what changed: drag a box, or click its
corners and finish on the first one, with Enter or with a right-click. Inside a view, the cloud
belongs to that view and stays on what it is round when the view moves or changes scale.

A new cloud is for the drawing's latest revision that isn't marked **Issued**, and its tag shows
that revision's name. The sheet's revision table and title block list the revision for as long as
the cloud is there. Pick a cloud to choose another **Revision** or make a **New revision**, to set
its **Arc size** or to take its **Tag** off. Drag the tag by itself, or drag a corner.

In **Drawing settings → Revisions**, **Clouds** shows a revision's clouds on every sheet, only
their tags, or neither. Once a revision is marked **Issued**, its clouds can't be changed until
you untick it.

#### Keynotes

A keynote is a short key on the drawing (`A3`) whose words are in a list beside it, so the same
note isn't written twenty times. The drawing has one list of them, used on every sheet.

**The list.** Open **File → Drawing settings… → Keynotes → Edit keynotes…** (or **Keynotes…** in
the command palette). Type a key, a text and, if you like, a group in the first row and press
Enter. To bring in a list you have:

- paste rows copied from a spreadsheet into the window: key, text, group;
- or **Import…** a tab-separated text file. Revit's keynote file works as it is: the headings its
  keynotes are under become their groups.

Importing again changes the texts of the keys that are there and adds the new ones. It never
deletes any. **Copy list** copies it for a spreadsheet or another drawing.

**On a sheet.** Click **Keynote** on the sheet's rail and pick one from the list (type to find it,
or **New** to add one there). Then click what it is about in a view, and where it goes; Shift+click
for more leaders, or click the paper for one without. It stays in hand for the next place until
Esc. The first is a key in a hexagon; later ones are set like the last one you placed.

Pick a keynote to choose another in the Inspector, or whether it shows the **Key**, the **Text** or
**Key and text**. A double-click chooses another too. In any sheet note, `{keynote}` and
`{keynote_text}` write the key and the text, so `{keynote} TYP.` works.

**The legend.** **Table → Keynotes** lists the keynotes used on that sheet, in order, under their
groups' names. **Shows** in the Inspector lists those of all sheets instead, or the whole list.

Change a text in the list and every note and legend follows. Delete a keynote and the notes that
used it read `?`, so you can find them; undo brings it back.

#### Tables on the paper

**Table** on the sheet's rail opens a menu of them. One click puts the table's top left corner,
and the tool is put down.

- **Sheet index:** every sheet of the drawing, in the order of their tabs, with its number, name,
  latest revision and its date.
- **Revision list:** the revisions on the drawing's sheets, each with the sheets that have it.
- **View list:** each view placed on a sheet, by its number.
- **Opening schedule:** the doors, windows and openings, a row for each type and size, with their
  marks, sizes and how many there are. **Shows** in the Inspector lists doors or windows alone,
  and **A row for each** gives every opening its own. Tick **Sill** and **Head** among its columns
  for how high each starts and ends; openings of one size at different heights then have a row
  each. A cell is empty where the drawing doesn't say.
- **Block schedule:** how many copies there are of each block and type.
- **Area schedule:** the [rooms](15-openings.md#rooms), by number, with their areas and the total.
- **Keynotes:** the keys and texts of the [keynotes](#keynotes) on this sheet.
- **Pattern**, **Line type**, **Layer** and **Block type legend:** what this sheet's views draw,
  each beside a sample. See [Legends](#legends).
- **Typed table:** rows and columns of your own.

All but the last follow the drawing: rename a sheet, or place a door, and its row changes. **Add row** in the
Inspector adds a row you type after them, for a sheet someone else draws. To leave a sheet out of
the index and lists, untick **In sheet index** in its **Sheet setup**.

Double-click a cell, a heading or the title to type in it. **Tab** goes to the next, and `{number}`
and the other fields work as they do in notes. Right-click for rows and columns, and drag a
column's edge to change its width. The Inspector has the table's source, headings, text height and
columns; drag a column by its dots there to change the order. A table too long for the sheet isn't split: the Inspector says that it runs off.

#### Legends

A legend fills itself from the sheet's views: hide a layer in a view, or move its crop, and the
rows follow. **Shows** in the Inspector lists what every sheet's views draw instead, for a cover
sheet.

- Double-click a description to type what it means (`Existing brick`). The words belong to the
  drawing, so you type them once and every legend says them. Empty them, and it reads the
  pattern's, layer's or block's own name again.
- Right-click a row to **Hide row**, for what needs no explaining; **Show all rows** brings them
  back.
- In the Inspector, **Rows** lists them all: drag one by its dots, untick it, or type its words.
- Fills of one pattern and color are one row, whatever their angle or scale. Give a second
  material a color or a pattern of its own.

The same five tools draw in the model once you are inside a view: double-click a view on
the sheet to enter it, and every tool and key is the model's there until Esc or **Finish**
takes you back to the sheet. The model's other tools (**Pen**, **Polygon**, **Wall**,
**Offset**, **Trim** and the rest) have nothing to draw on paper: picked on a sheet, they
are not taken, the sheet stays, and a message says the tool works in the model.

#### Bringing the model's notes and dimensions onto a sheet

A drawing annotated in the model can hand those notes and dimensions to a sheet, so each
sheet gets its own, placed for its scale.

- Right-click a note or dimension where a view shows it and choose **Move this note onto
  the sheet** (or **dimension**), or **Bring**. It becomes the sheet's own, tied to the same
  geometry through that view, where it is in the model, with its text, leaders, style,
  prefix, suffix and tolerance.
- For everything a view shows at once, pick the view and use **Move onto sheet** or **Bring
  onto sheet** under **Model annotations** in the Inspector (or in the view's right-click
  menu). The number beside them is how many notes and dimensions the view shows. A view at
  a scale other than the annotation scale, which leaves them off, offers only **Bring**.

**Bring** leaves the model as it is, so the view still prints the model's own beside the
sheet's copy: use it when the model's annotation should stay on other sheets, then hide the
model's in this view with its **In views** setting. **Move** takes a note or a reference
dimension out of the model. A dimension that drives the geometry is not taken out, since
that would let the geometry change: it stays in the model, still holding its size and still
on the canvas, and stops printing in that view. The status bar says how many stayed.

A dimension's label and a note's text keep their place in the model, seen through the view,
as SolidWorks brings a model's dimensions into a drawing; their text and arrows keep their
paper size. In a view at the annotation scale the page looks the same after a move; at
another scale, tidy them for that view. Each move or copy, of one or of a whole view's, is one
undo step. Marks, callouts, ordinates and a wall's thickness dimension stay in the model.
A dimension's extension-line starts set by hand don't come along, a dimension linked to an
expression loses its Σ, and a reference dimension loses its brackets (on a sheet every
dimension is a reference).

### The annotation scale on sheets

The model is always full size. Its dimensions and notes are laid out for one scale, the
**annotation scale** (**Drawing settings → Drafting → Annotation scale**; the
status bar shows it, **Annotations 1:50**, say, and a click there opens the setting). The canvas
shows them at the size they print at that scale.

- **A view at the annotation scale** shows the model's dimensions and notes, as the canvas
  does: they print where you put them.
- **A view at another scale** starts with its **Dimensions** and **Notes** off, since what
  is laid out for 1:50 crowds at 1:100 and spreads at 1:20. Pick it on a sheet and the
  Inspector's **Model annotations** offers **Bring onto sheet**: each becomes the sheet's
  own copy, where it is in the model, to tidy for that sheet. The model keeps its own.
- Turn a view's **Dimensions** or **Notes** on at another scale and they show, laid out for
  the annotation scale; the Inspector says they may crowd or spread there.

Change a view's scale (in the Inspector, with **Fit scale to frame**, or by Add view
fitting it to the paper), or change the annotation scale, and its **Dimensions** and
**Notes** follow: on at the annotation scale, off at any other, while they are as a new view's
would be (on at the annotation scale, off elsewhere). Once you set either otherwise by hand,
both stay as you set them. Detail views start with them off too. Opening a drawing leaves
every view's switches as they were saved.

### Drawings from before views

In drawings made before views came in, each view a sheet held becomes a view of its own.
It's named after its title, or its sheet. Every sheet prints as it did. A view that filled a
sheet keeps its crop if you change the paper size. Choose **Fill drawing area** in its **⋯** menu
to frame it to the new paper.

## 6. Output

From **File → Export** and **File → Print…** (or the command palette). For one sheet,
right-click it in the Sheets list or on its tab for **Export PDF…**,
**Export SVG…** or **Print…**:

| Output | What you get |
|---|---|
| **PDF…** | The sheets you choose, one page each, at true scale and true line weights. With several sheets, a dialog lists them: tick the ones to export (**All**, or **This sheet**). Each keeps its number in the set (a reissued A-102 still reads 2 / 5). In one PDF, with a bookmark for each sheet, or **One per sheet**, in a folder you pick. Without any sheets, the drawing fitted to A3. Text stays selectable. |
| **SVG…** | A sheet at true scale, in millimetres. With several sheets, the same dialog, and a file for each. |
| **DWG / DXF…** | The model at full size, in the drawing's units, with the sheets as layouts if you like, for CAD. A dialog asks which format: **DWG** or **DXF** for AutoCAD 2018 and later (the default), or **DXF R12** for laser cutters, CNC and older software. See [About DWG and DXF](#about-dwg-and-dxf). |
| **Model as SVG…** | The model at 1 : 1 in millimetres, with no paper, title block or border: the page fits the drawing with 5 mm all round. A named group per layer, and outlines as single joined paths, ready for Illustrator, Affinity, Inkscape, laser software or Blender. |
| **Model as PDF…** | The same, as a one-page PDF at true size. |
| **Print…** (Ctrl+P) | Asks which sheets as **PDF…** does, writes the PDF and opens it in your system's PDF viewer, to print from there. |

Exporting never replaces your `.drift` file.

The sheets you tick for **PDF…** or **SVG…** are kept in the drawing, and are ticked next time:
**In exports**, in a sheet's **Sheet setup**, is the same choice. Printing starts from it and
changes nothing, and **This sheet** is for once. With a file for each sheet, **File name** says
what they are called, `{number} {name}` to start with; its menu has the sheet's other fields. If
some of the files are there already, Drift asks before it replaces any.

### The model at 1 : 1

**Model as SVG…** and **Model as PDF…** are for flat shapes that go on to another program:
laser cutting, signage, patterns, profiles. They're in **File → Export** and in the command
palette (**Export model as SVG…**).

- **What goes out:** with nothing picked, everything that prints. With curves, copies of
  blocks, text or fills picked, only those, with the dimensions and notes picked or on the
  picked curves.
- **Left out**, as on a sheet: points, construction geometry, and hidden layers and layers
  that don't print.
- **Dimensions and notes**, ticked to start with, includes them. They're sized for the
  annotation scale, as in DXF. Clear it for clean outlines.
- Fills and hatches go out as filled paths and hatch lines.
- The page's bottom-left corner is the drawing's bottom-left, less the 5 mm margin, so
  exports of different shapes don't share an origin.

### Colour, greyscale or black & white

Each sheet has its own **Plot style** in **Sheet setup**, under **Paper**. The sheet preview shows it, and the
PDF, SVG and print come out the same:

| Choice | On paper |
|---|---|
| **Colour** | Layer and item colours, as drawn. |
| **Greyscale** | Every colour becomes its grey (by how light it is). Light fills stay light and dark ones dark. |
| **Black & white** | Like a CAD monochrome plot style. Lines, text and hatch lines print black. Solid fills print as their grey, so a dark fill doesn't hide the lines on it. White stays white: the masks behind dimension text, and lettering knocked out of a dark box (the Modern title block's sheet number). |

A new sheet starts in **Colour**. The choice is saved with the sheet. In a DWG or DXF
it goes with the sheet's layout; the model there keeps the layer and item colours.

What goes on paper:

- Points, hidden layers and layers whose print flag is off are left out, and so are the
  layers a view leaves out (its **Layers**).
- Construction geometry is left out, except in views whose **Show** has **Construction**
  ticked. The model in a DWG or DXF never has it; its layouts have, as they are the sheets.
- Views' crops and names on the canvas are left out. Only the sheet's frames (with
  **Border**) and titles print.
- Dimensions and notes are left out where a view's **Show** says so, where they're set off
  sheets, or of views they aren't in (their **In views**; see
  [Annotation](09-annotation.md)).
- Drafting hatch patterns are sized for the sheet's scale.
- What draws over what is as on the canvas: layers in their order, and on each layer its
  fills and shapes in their **Arrange** order (see
  [Fills and hatches](06-fills-and-hatches.md)). Text and block copies go on top of their
  layer.
- Curves whose stroke is **None** are left out; their fills print.
- Underlays, and the pictures that came in with them, are left out.
- Each view holds only what its frame shows: what lies outside is left out, and what crosses
  the edge is cut there (arcs stay arcs, hatches keep their pattern). Releasing the clipping
  mask in Illustrator shows nothing extra.
- A block open for editing prints and exports as if you'd finished editing it.

### About DWG and DXF

**File → Export → DWG / DXF…** (or **DWG / DXF…** in the Output section) asks which format:

| Format | For |
|---|---|
| **DWG (AutoCAD 2018 and later)** | AutoCAD, AutoCAD LT, BricsCAD, DraftSight and the programs that read DWG. The default. |
| **DXF (AutoCAD 2018)** | The same drawing as the DWG, as text, for programs that read DXF but not DWG. |
| **DXF R12 (laser, CNC, older software)** | Lines, arcs and polylines only, which every program reads. |

DWG and DXF for AutoCAD 2018 keep the drawing as a drawing:

- Lines, arcs, circles and ellipses stay true curves. A pen curve is one exact spline.
- Layers keep their names, colours (true colours, not the nearest of AutoCAD's 255), line
  types and line weights. A curve's own colour, line type or weight goes with it.
- Fills and hatches are hatches: a solid fill in its colour and transparency, with its holes;
  a hatch with its pattern (each line family written into the file, so every program draws
  it as Drift does), scale and angle, over its background colour if it has one.
- Blocks are blocks, with their fills and hatches inside; a mirrored copy stays mirrored.
  Parts drawn in their layer's look go out "by block", so each copy takes its own layer's
  colour and weight.
- Text keeps every character as it is, in a text style per font (Drift's own fonts as Arial
  and Courier New, a system font by its name).
- Dimensions are dimensions, on a layer called **ANNOTATIONS**: they look as they do in Drift,
  and measure again as soon as they are edited. Prefix, suffix, text over and under
  the line, replaced text and tolerances go with them, and so do where the text sits, which
  extension lines are drawn and how long, and the weight of the lines. The background hidden
  behind the text doesn't. The drawing's style goes out as a dimension style called **Drift**,
  and each named style that is used as one of its own name. What one dimension has otherwise is
  a setting of its own over its style.
- A dimension CAD can't hold, such as an angle between parallel lines, goes out as the lines
  and text it is drawn with. The export says how many did.
- Notes, levels and callouts go out as the lines, arrows and text they are drawn with, on the
  same layer.
- Everything is written in its stacking order, bottom first.

#### Sheets as layouts

With **Sheets as layouts** ticked, the file also has a layout tab for each sheet you tick, at the
sheet's paper size and with its title block. The ticks are kept with the drawing, as for a PDF.

- **Views are viewports** onto the one model, at their scale and locked. Zoom into one, or measure
  through it, as with any other.
- **A layer hidden in a view** is frozen in its viewport. Layer looks, halftone and the sheet's plot
  style are set for the viewport, so the layers themselves keep their colors.
- **On the paper** are the title block, view titles, tables, notes and dimensions, those of the
  views included, as lines and text. The model keeps its own dimensions, which can be edited.
- **What a viewport can't show** as it prints is drawn on the paper: a thing hidden or restyled in one
  view, a hatch sized on paper in a view at another scale, or a solid fill on a black and white
  sheet. In the model, such things and what overlaps them are on a layer beside their own, called
  **Walls (by view)** for the layer Walls.
- **A fill that isn't fully opaque** goes out as the pale, solid color it prints in, in the model too,
  since most programs plot transparent fills at full strength. Without the sheets it keeps its
  transparency.
- **In an imperial drawing** the layouts are in inches, so 1/4" = 1'-0" reads as that.
- **Dashes** are as long on every layout as on paper. A program that doesn't know AutoCAD's
  MSLTSCALE shows them very small in the model, as solid lines.

DXF R12 has no layouts: it has the model only. Reading a file back into Drift makes a sheet of each
layout and a view of each viewport; what is on the paper itself, and what is frozen, isn't read.

DXF R12 has no ellipses, splines or hatches:

- Ellipses and pen curves go out as polylines that stay within 0.01 mm of the curve.
- Fills go out as solid triangles, and hatches as their lines.
- Dimensions go out as the lines, arrows and text they are drawn with, so they no longer
  measure.
- Text keeps its accents and symbols (é, ½, m², “quotes”) as the escapes CAD programs read.
- Colours are the nearest of AutoCAD's, and line weights are left out.
- Blocks go out as blocks (BLOCK and INSERT).
- Layer and block names are written as R12 names: capital letters, digits, `_`, `-` and `$`,
  with any other character as `_`, at most 31 long. Two that come out the same, such as
  "Walls new" and "walls_new", stay apart as `WALLS_NEW` and `WALLS_NEW_2`.

To bring DWG and DXF in, see [Underlays and DXF import](11-underlays-and-dxf.md). A
drawing's layouts come in as sheets, and each of their viewports as a view.

## What you learned

- A view is a named crop of the model at a scale. Draw it with the **View** tool, and
  reframe it with its grips.
- **View → View crops** and each view's **Crop** switch show or hide crops. Crops never
  print.
- Views go on sheets from the **Views** list. Reframing a view changes every sheet it's on,
  and one view can be on several sheets. **Own crop and scale** frames it on one sheet alone.
- **New sheet** makes an empty sheet with a title block; **Add a view of the whole drawing**
  lays the drawing out on it at a fitting scale.
- PDF and SVG export the sheets you choose, as one PDF or a file for each; DWG and DXF the model at full size, and the sheets as layouts.
- **Model as SVG…** and **Model as PDF…** export the model, or the selection, at 1 : 1 with
  no sheet.
- Each sheet prints in colour, greyscale or black & white, as its preview shows.
- **Note** and **Dimension** on a sheet's tab make notes and reference dimensions that
  belong to that sheet: paper-size text, true model sizes, tied to the model through a
  view.
- **Line**, **Rectangle**, **Circle** and **Arc** on a sheet draw on the paper itself, each
  with its own weight, line type, color and arrowheads; inside a view (double-click it)
  they draw in the model. Picking a drawing tool never takes you from the sheet to the
  model.

## Next

[Underlays and DXF import](11-underlays-and-dxf.md).
