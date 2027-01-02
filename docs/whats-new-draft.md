# What's new in Beta 2.1.0

Baseboard, crown and casing drawn along a path, pictures you can place and trace, Illustrator files both
ways with their layers, one-click repair for faulty CAD blocks, and a Blender link that goes both ways, with
views that follow your cameras as you move them.

**Before you update:** the file format is still 54, so Beta 2.0.7 and 2.0.8 open drawings saved by 2.1.0
and keep what they don't know. They leave out JPEG pictures and crops, though, and show trim as plain
lines. Beta 2.0.6 and earlier can't open them. **The Blender add-on now needs Blender 5.0 or later.**
There was no Beta 2.0.9: this is everything since 2.0.8.

## Trim along a path

- **Sweep tool** (Shift+W, in the Wall tool's flyout): draw baseboard, chair rail, crown or casing point by
  point, or pick a line or curve that is there. Corners are mitered for you.
- **Four profiles to start with**, or use any block as the profile. Set the reveal, side, flip, miters and
  end caps on the bar or in the Inspector.
- **Square stock** in any width and thickness, or **draw your own** profile, or take one from a shape
  you have drawn.
- **Handles on the trim itself** move a corner, an end or one run. A click picks one run; a double-click
  picks it all.
- **Align** (Shift+A) brings a run of trim, or its end, flush with anything else.
- **Trim follows its path** and its profile as you edit either, and is copied with its path.

## Pictures

- **Insert picture…** (File), or drop a PNG or JPEG on the window. Move, turn, scale, crop and pin it. It
  prints, and goes out in PDF, SVG and PNG.
- **Trace…** on a picked picture draws its lines as curves over it. Set the detail, smoothness and
  symmetry, then **Keep** the curves or **Make block**.
- **Pictures in a PDF imported as geometry now print**, when their layer does.

## Illustrator

- **Export to Illustrator** (File › Export): your layers are Illustrator layers, blocks and groups are
  named groups, text is text, and hatches are pattern swatches.
- **Import `.ai` files of every kind**, with layers, text, clipping masks and pattern swatches, also when
  they were saved without a PDF copy.

## Cleaning up files

- **Repair**, in the Simplify panel, mends a block drawn in hundreds of short lines: they become a few arcs
  and curves, gaps close and stray points go. Drift offers it when such a file comes in.
- **Smoother corners:** an arc that meets its line a little off is blended into it.
- **Reduce to outline** (command palette) leaves a detailed drawing's silhouette and main lines, with a
  **Detail** slider for how much stays.
- **AI Assist**, in both panels, hands a clean-up that isn't right to an assistant connected over the AI
  link.
- **One import dialog** for every way in, dropped files too. A DWG or DXF asks what to bring in: the whole
  drawing, a view of its 3D model, or one of its blocks.

## Blender

- **Open in Blender** (File › Export, desktop) starts Blender on your plan, installs or updates the add-on,
  and goes back to the same .blend next time.
- **More of the plan comes through:** floors for rooms, doors and windows, a material for each layer, wall
  and sill heights, and storeys.
- **Back to Drift** (experimental, with views from 3D models): the Blender model is drawn at your section
  and elevation marks, orthographic cameras become views, and what you built in Blender shows in the plan.
  **Update views** draws them again when the model changes, and keeps your dimensions where it can.
- **Views move with their cameras:** drag an orthographic camera in Blender and its view in Drift follows, if
  **Update the views from Blender by itself** is ticked in Preferences. A view waits where a dimension on it
  would change. For cameras in a linked plan.
- **A camera's own frame:** tick **Own Frame** to give it a width and height apart from the render size. Drag
  the frame's handles and they snap to your model, or click **Fit Frame to Selected**.
- **Any Blender scene**, not only a linked plan, can be sent to Drift.

## Drawing

- **Curve | Chain** on the top bar (Shift+Alt+C): on Chain, a click picks all the curves joined end to end.
  It takes the place of the setting in Preferences.
- **Smooth** and **Even curvature** where a pen curve meets another curve, with a tag that says how
  smoothly they meet, G0 to G3.
- **Categories…** (Blocks panel menu) sorts blocks by what they are, such as doors or appliances, with
  heights.
- **An array made circular and then linear again** is the row it was, until you close the drawing.
- **A shape's fill goes on the shape's layer**, not the current one.
- **A picked elevation mark shows what it sees:** its width and how far it looks.

## On the canvas

- **Lines and text show on fills** of any color, in the dark and the light theme.
- **Line weights are drawn as they print**, at the drawing's scale. Weighted lines look thinner than before
  when you zoom out and heavier when you zoom in.
- **Menus follow the canvas:** the model's leave out a sheet's tools, and a sheet's the model's.
- **Keep drawing** while **Check sketch** or the import report is open.

## Export PNG

- **Choose the annotations** kind by kind: dimensions, notes, callouts, marks, grid bubbles and more.
- **Line weight** and **Contrast** sliders for the picture alone.
- **A bigger window** that you can resize.

## AI link and scripts

- **Sheets and text without the screen:** an assistant can place and line up views, set title blocks, add
  sheet dimensions, put notes in columns, and choose fonts.
- **`dim plan`** in a script dimensions a floor plan.
- **Arrays** made by an assistant or a script follow their original.
- **Faulty CAD blocks** come in clean in one call, and their areas can be filled by number.

## Fixed

- **An arc resting on a side** could take away every closed area in the drawing.
- **Sections** hatch each solid whole where solids overlap or touch.
- **Offsets with arcs** no longer say they were repaired when you open the drawing, and corners by lines drawn
  the other way round, pen curves and ellipses come out right.
- **Combine** keeps a circle whole when it is touched twice at one place.
- **Fills in imported SVG, PDF and Illustrator files** follow the file's own rule, so a shape inside another
  isn't always a hole.
- **Files with impossibly large shapes** no longer make a drawing that won't open again.
- **The Σ of a formula** no longer prints or goes into PDF, DWG and DXF.
- **"Make driving" on a wall gap** keeps the size it shows.
- **A parameter's slider** keeps its range after a drag.
- **Quarter turns** never leave a dimension on a variable it no longer matches.
- **Big moves** are smoother.

<!-- PRs: #977 to #980 #986 #988 to #991 #994 #995 #997 to #1001 #1003 #1004 #1006 to #1012 #1014 to #1018 #1025 to #1031 #1033 to #1035 #1038 to #1045 #1047 to #1051 #1053 to #1056 #1059 to #1064 -->

# What's new in Beta 2.0.8

Rooms with area schedules, arrays you can change after you make them, linked files, plans that stand
up in Blender, and sheets that share a title block, carry keynotes and legends, and go into CAD files
as layouts.

**Before you update:** the file format is still 54, so Beta 2.0.7 opens drawings saved by 2.0.8 and
keeps what it doesn't know. **Don't edit or print them there**, though: it saves an angle of 210° made
from three points as 30°, prints a turned view level, and leaves out text in blocks and a note's new
settings. Everyone who shares drawings should update together. Beta 2.0.6 and earlier can't open them.

## Rooms

- **Room tool:** click inside walls for a named, numbered area measured to the wall faces. Move a
  wall and the area follows. Drawn lines can bound a room too, for an open plan.
- **On sheets:** room tags, and an **Area schedule** with a total.

## Arrays that stay arrays

- **Copies follow their source** after Apply: its shape, fillets, look and fills. Change the count,
  spacing, length or angle in the Inspector or by handles on the canvas, with units and expressions.
- **Grids:** give a row a second direction, with its own count, spacing and angle.
- **Arrays along a path:** copies follow lines, arcs, ellipses and pen curves, turned with them or not.
  Reshape the path and the copies move with it.
- **Spacing, length and angle as dimensions** on the drawing. Double-click one to type a value.
- **Tie** a ring's center or a row's end to a point, and the array follows it.
- **One copy by itself:** double-click to open an array, then leave a copy out, put it back, or
  detach it.

## Linked files and blocks

- **Link a file…** places a `.drift`, DWG or DXF drawing as a block that follows its file, as an XREF
  does. Save the file and the block is drawn again in place; an update that would lose something asks
  first. **Linked files…** lists, updates, relinks and unlinks them. Desktop only.
- **A linked drawing's layers** can be shown or hidden one by one, and its dimensions and notes come with
  it.
- **XREFs in a DWG or DXF you import** are linked where the drawing places them, when Drift finds their
  files.
- **Text in blocks:** a whole drawing placed as a block keeps its text.
- **3D models as blocks:** **Insert block from file…** takes an OBJ or STL file, or a DWG or DXF with 3D
  faces, and draws its plan, front and side.
- **Replace file…** on an underlay and **Replace from file…** on a block bring in a newer version and
  keep where everything is.

## Blender

- **Link to Blender** (File › Export, desktop) stands the whole plan up in Blender, walls with their
  openings cut, and follows each change you make in Drift. What you change in Blender is kept.
- **Profiles** follow every change too, with **Sweep** and **Lathe** in one click.
- Install the add-on that comes with this release to use them.

## Drawing

- **Simplify** (command palette) cleans up faulty curves: doubles, overlaps, lines in pieces, circles made
  of segments, and ends that just miss. A panel switches each kind of repair and sets the tolerance,
  with the original shown over the result. It also runs on files as you import them; one **Undo** gives the
  file as it was drawn, and Preferences › Editing turns it off.
- **A relation made once.** The new **Keep / Once** switch on the quick bar and in the Inspector: Once
  moves what is picked into place and stores no relation. It takes over from **Flush once** and
  **Parallel once**.
- **Click picks: Whole chain** (Preferences › Editing) lights and picks all the curves joined end to end
  at once; Tab takes the one curve. Single curve stays the default.
- **Angle by three points**, up to 360°: a corner and a point on each side, no lines needed.
- **Curvature combs** are smooth, zoom with their curves, and work on arcs, circles and ellipses. The Pen
  tool's bar sets their scale.

## Sheets

- **Title block masters:** sheets can share one title block. Change it once and every sheet on it
  changes. A master can have guides that views and notes snap to.
- **Turn a view** on a sheet by quarter turns. Its text stays readable.
- **View templates:** give any number of views the same layers, layer looks and what they show, and
  change them all in one place.
- **Hide or restyle one thing in one view**, from its right-click menu.
- **Tag all** puts tags on every door, window, block, wall, fill or room a view shows. Tags read what
  they point at and follow it.
- **Keynotes:** one list for the drawing, typed, pasted or imported from a Revit or ArchiCAD text
  file, a tool that places them, and a table of the ones used.
- **Legends** of the patterns, line types, layers and block types a sheet's views draw.
- **The Sheets list** has a filter, groups and **Renumber**, sets up several sheets at once, and warns
  of a number used twice.
- **Fields of your own**, such as Phase, for title blocks, notes, tables and file names.
- **Marks that say more:** callouts as a number over a sheet in a ring, a label such as SIM beside a
  mark, and marks left out below a scale. A note can name a view on any sheet and follow it.

## Notes and dimensions

- **Notes** can have their own font, line spacing, angle, numbers or bullets, and bold, italic or
  underline on part of the text.
- **Dimensions** can have their own line weight, extension lines and text placement, and text over the
  line as well as under it.
- **Architectural drafting preset:** ticks, with text over the line. New drawings in feet and inches start
  on it.
- **Preset styles** for dimensions, notes and view templates, to start from.
- **Seven fonts come with Drift**, two of them hand-drawn. Three are in the browser version.

## Panels and settings

- **The Inspector stays in view** above Layers, Sheets, Blocks and Parameters on a tall window. Drag the
  line between them, or change it with **Keep above the tabs** in a panel's menu.
- **Inspector sections fold** and stay as you leave them, in the same order for every kind of thing.
- **Drawing settings** has pages down the side, as Preferences does.
- **A scale bar** in the status bar takes the place of the zoom percentage on the model.

## CAD files and pictures

- **Sheets as layouts:** DWG and DXF export makes each sheet a layout tab, its views real viewports at
  their scale. It starts ticked when the drawing has sheets; untick it for the model alone.
- **Dimensions go out as real dimensions** in DWG and DXF (2018), so they can be edited there.
- **Export PNG's preview** zooms and pans, so you can check a look before you export.
- **A CAD file Drift can't read**, such as STEP or SketchUp, now says what to export instead.

## Opening and saving

- **Windows: a file you double-click opens as a tab** in the Drift that is already running.
- **Saving over a file that changed elsewhere asks first.**
- **After a crash, older work no longer comes back under the name of a newer file.** It opens as a
  "(recovered)" drawing of its own.
- **The file dialog** no longer flashes a notice first, and on Windows can't end up behind Drift.

## Faster

- **Moving big selections** takes about half to two thirds of the time it did.
- **Big drawings in tabs behind** use about half the memory or less after a minute.
- **Zooms you click ease into place.** Turn it off with **Animate solves** in Preferences.

## Fixed

- **Drags that keep an arc's radius** stopped short in some sketches. More of them now go through.
- **Center and phantom lines** show their real dashes in the sheet preview.
- **Walls in a closed ring far from the origin** (about 500 km, survey coordinates) keep their inside.
- **Views from a 3D model** (experimental) no longer lose the outline of rounded edges, and OBJ files
  from Blender come in at the right size. Each section's cut can be dragged into place.
- **A wall's thickness and an offset's distance** show on the canvas when you ask for them.
- **PNG export writes notes and dimensions in the drawing's font**, as the PDF does.
- **A narrow Inspector** keeps its right margin.
- **Quarter turns keep what dimensions say.** Rotating by 90° or 180° unlinked X and Y dimensions from their
  variables and made reference dimensions drive.
- **Scaling with dimensions** makes a changed dimension a plain value. Before, its old expression could put
  the old size back later.
- **Circles far from the origin** keep equal radii as closely as those near it.
- **Dragging a line in a very long chain** starts at once.

<!-- PRs: #880 #890 to #922 #927 to #936 #939 #943 to #949 #953 to #958 #960 #961 #971 to #976 (#253, #285, #370, #425, #689, #758, #766, #805, #871, #872, #874, #885, #886, #918, #916, #924, #925, #940, #941, #950 to #952) -->

# What's new in Beta 2.0.7

The biggest update since November, and most of it is sheets: you can draw on them, put tables
and symbols on them, track revisions, control how each view looks, and issue the set.

**Before you update:** drawings are now file format 54. Beta 2.0.7 opens older drawings, but
Beta 2.0.6 and earlier can't open one that 2.0.7 has saved. Everyone who shares drawings should
update together. Keep a copy of anything you may need in an older version.

## Several drawings at once

- **Open drawings are tabs.** New, Open and recent files each get one. **Ctrl+Tab** switches, and
  dragging puts them in order. Each keeps its own undo history, picks and view.
- **Every open drawing is autosaved.** After a crash, the drawing that was in front and every
  drawing with unsaved changes come back.

## Work on the model from a sheet

- **Double-click a view on a sheet to work in it**, with every tool, snap and key, on the sheet's
  own paper. **Esc** with nothing in hand, **Finish** or a double-click outside the frame goes
  back to the sheet, with what you had picked.
- **Back to sheet.** After **Zoom to view** on a sheet, the rail offers the way back to it.
- **A tool picked on a sheet stays on the sheet.** Line, Rectangle, Circle, Arc and Fill draw on
  the paper and Drift says **Drawing on sheet**. A tool that only works in the model says so.
- **Sheet paper** (Preferences › Interface) can match the dark theme on screen. It prints the same.

## Draw and annotate on the sheet

- **Lines, rectangles, circles and arcs** on the paper, with weights, line types and arrowheads.
- **Fills, hatches and white-outs**, and **Arrange** to put things over and under each other.
- **Symbols:** a north arrow, a scale bar that reads its view, a break line, and any block at a
  size on paper. With a sheet shown, a click in the Blocks panel puts the block on the sheet.
- **Tables:** a sheet index, revision list and view list that follow the drawing, schedules of
  doors, windows and block copies, and tables you type yourself.
- **Find and replace, Select similar and Match properties** for notes and dimensions.
- **Dimension rows edited as one:** move a whole chain, add or remove a point, mark it EQ, or
  switch a radius and a diameter.

## Marks and dimensions

- **Grid lines** with bubbles that name themselves. **Grid system…** draws a whole grid from its
  spaces. A bubble moves in to the edge of a cropped view.
- **Levels, coordinates and slopes** that follow what they mark.
- **Jogged section lines**, and **elevation marks that look up to four ways**.
- **Door and window marks**, D01 or W01, shown per view with **Opening marks**.
- **Named styles** for dimensions and notes: change the style and everything that follows it
  changes.
- **Units, decimals and rounding** for one dimension or a style, and angles in degrees, minutes
  and seconds.
- **Ten arrowheads** everywhere, a different one at each end if you like, and new note frames.
- **Along wall** dimensions several walls at once, in rows of openings, wall faces and overall.
- **Annotations stay readable at any zoom** on the model. This replaces **Annotations at print
  size**; **Zoom to print size** shows them as they print.

## Control each view

- **Layer looks:** give a layer its own color, weight and line type in one view, or halftone.
  **Fills** and **Text** can be turned off per view.
- **Own crop and scale**, **plot style**, **halftone** and **see-through** for a view on one sheet.
- **View titles** can be moved and given their own text, rule length, scale bar and a
  "referenced on" line.
- **View numbers stay put** when views are added or reordered, and you can type them.
- **Lock** things in place on a sheet, and **group** them (**Ctrl+G**).
- **Place views exactly:** type a position or crop size, even out the gaps between views, fit the
  frame to the drawing, or **trace** another sheet under the one you are laying out.
- **The Views list** has a filter, and places or duplicates several views at once.

## Revisions and issuing

- **One list of revisions** for the drawing (Drawing settings › Revisions). Tick the sheets each is
  on, and **Issued** locks its text.
- **Revision clouds and tags** that belong to a revision and stay with their view.
- **Export a set:** choose the sheets once, and get one PDF with bookmarks or a file for each,
  named from the sheet's fields.
- **Title block editor:** Sheet setup › Title block › **Edit…**

## Drawing, walls and blocks

- **Yes/no values** in parametric blocks show or hide part of a block, copy by copy.
- **Kitchen cabinets and appliances are parametric**, with doors that open. Scripts that used the
  old names with a size, such as `"Base cabinet 24"`, need the new ones.
- **X and Y during a move** go along the page's axes first; press again to follow the line you
  rest on.
- **Typed radii and sizes between walls** move the drawing less.
- **Two walls meeting a third at one point** now open its faces on both sides.
- **Check sketch's Fix** updates reference dimensions and offsets in the same step.

## Pictures, scripts and the AI link

- **Export PNG can draw by hand:** felt pen, pencil or watercolor looks, with a live preview, and
  white ink on a clear background for dark slides.
- **`layers plan`** puts a scripted floor plan on proper layers in one line.
- **The AI link follows the tab in front**, and is told when you switch drawings.
- **Experimental:** draw views from a 3D model (OBJ or STL). Turn it on in Preferences ›
  Experimental.

## Fixed

- **Printing on Windows is safer.** A drawing with a crafted name could make Windows run a command
  when it was printed. Drift no longer passes the name to the command line.
- **Views that overlap keep their order in an SVG.** Before, the one underneath showed through.

<!-- PRs: #817 #818 #819 #821 to #849 #851 to #853 #855 to #870 #877 to #879 #881 to #883 and the SVG fix (#426, #766, #774, #798, #799, #805, #820, #846) -->

# What's new in Beta 2.0.6

Walls and openings get a big step forward, sheets get more editing tools, and there are new ways
to combine shapes, space objects and share blocks.

**Before you update:** drawings are now file format 51. Beta 2.0 through 2.0.5 can still open
them. Walls and openings now solve only with each other, so on opening an older drawing, any
relation between a wall and sketch geometry is removed, a driving dimension between them becomes
a reference, and Drift says how many.

## Walls and openings

- **Walls and sketch geometry are kept apart.** You can still snap to sketch geometry,
  construction and grid lines included, but a wall never shares a point or a relation with it.
- **Temporary dimensions on openings.** Pick a door, window or opening to see its width and the
  distance each way along the wall, and type a value to slide or resize it. Walls now measure
  face to face by default (change it in Preferences › Editing).
- **Driving dimensions on openings.** A dimension from a jamb to a corner, a wall face or another
  opening holds the opening that far away. One across both jambs holds its width.
- **Walls read as split by their openings.** Each piece shows its length. The Dimension tool's
  **Along wall** mode places a whole row through every jamb in one step.
- **Deleting a layer takes its walls and openings with it** (they move to the first layer).
  Before, this could save a drawing that wouldn't open again; those drawings now open.

## Sheets

- **Copy, cut, paste and duplicate views**, with their sheet dimensions and notes. **Move to
  sheet** now takes them along too.
- **Align and space** views and sheet notes together.
- **Fields in sheet notes**: `{number}`, `{rev}`, `{scale}`, `{project}`, `{view}` and the other
  title block fields fill themselves in and follow changes.
- **Sheet setup is now a dialog** instead of a long Inspector. Annotation scale is in Drawing
  settings and the status bar.

## Drawing

- **Combine shapes:** Add, Subtract, Intersect and Divide closed shapes. Arcs stay arcs.
- **Distribute:** space picked objects evenly, by centers, equal gaps or a typed gap.

## Blocks

- **Save a block to a file** and **insert blocks from files** (drift files keep their relations
  and types).
- **Library folders** list your own blocks in the Blocks panel, and the built-in library can be
  exported.
- **End chairs** on the 2, 4, 6 and 8 Top dining tables: tick either end or both.

## AI link and scripts

- Rooms, walls, doors and windows made by a script are now real walls and openings.
- Assistants and scripts can furnish a plan from the built-in block library by name.
- Scripts can set the drawing's scale, and the assistant's pictures put dimension labels where
  the drawing has them.

## Known issues

- Where two walls meet a third at one shared point, the third wall's faces stay closed.
- Check sketch's Fix can leave reference dimensions showing old values until the next edit.

<!-- PRs: #789 #790 #791 #793 #794 #795 #796 #800 #801 #802 #803 #804 #806 #808 #809 #810 #811 #812 (#313, #314, #662, #754, #757, #775, #777, #805) -->

# What's new in Beta 2.0.5

Another quick update (Beta 2.0.4's notes are below). Drawings are still file format 50, so Beta 2.0
through 2.0.5 open each other's drawings.

## Dimensions

- **Drag a dimension's value off its line.** Pull a linear dimension's label clear of its line
  and it stays where you drop it, with a thin leader to the line; within about a text height of
  the line it goes back on and slides along it. The place is kept in paper units, so it follows
  the dimension at any drawing scale. **Leader** and **Reset Label Position** are in the
  Inspector and the right-click menu. This works for sheet dimensions too, and a dimension
  moved onto a sheet brings a moved label with it.
- **The dimension line is its own drag target.** Dragging the line moves the dimension (still
  snapping level with the others), and a moved label rides along.
- **Chain and baseline rows stay picked** when you finish them, and dragging the line of any
  picked dimension moves them all together, keeping their spacing, in one undo step. Dimensions
  can be dragged while the Dimension tool is active, so a row can be moved straight after it is
  placed. On sheets too.
- **Dimensions on one line** draw their shared arrowheads and extension lines once.

## Sheets

- **Title block templates.** Sheet Inspector › Title block › **Template** loads a `.drifttb`
  file onto a sheet (with its logo, if the file has one) and saves the sheet's title block as
  one. A template can be a block in the border's corner or a strip that stretches across the
  sheet, and new sheets start with the one you loaded. ISO 7200, ASME Y14.1 and Modern save as
  they are laid out.

<!-- PRs: #783 #784 #785 #786 #787 (#445, #780, #781, #782) -->

# What's new in Beta 2.0.4

Another quick update (Beta 2.0.2's notes are below; a 2.0.3 was never released, and this covers it). Drawings are still file format 50, so Beta 2.0
through 2.0.4 open each other's drawings.

## Export PNG

- **File → Export → PNG…** makes a picture of the selection or the whole drawing, cropped tight
  to what's drawn and drawn as it prints at the annotation scale. Size it **Auto**, by **PPI**, or
  by an exact **Width** or **Height** in pixels; the dialog shows the size it will make. The
  background is clear unless you tick **White background**. **Copy** puts the picture on the
  clipboard instead of writing a file, and it stays clear when pasted into apps that keep
  transparency.
- **Edit → Copy as PNG** (Ctrl+Shift+C) copies with the same settings, no dialog: the
  selection, or everything that prints when nothing is picked.

## The annotation scale on sheets (#426)

- **Drawing scale is now Annotation scale** (Drawing settings › Drafting). The model is always
  full size; this is the scale its dimensions and notes are laid out for. The status bar shows
  it (**Annotations 1:50**; click it to change it), and a sheet's Inspector has it under the
  paper.
- **Views at another scale start without the model's dimensions and notes**, which would crowd
  or spread there. A new view at the annotation scale shows them as before. Pick a view at
  another scale on a sheet and **Bring onto sheet** gives the sheet its own copies, where they
  are in the model. A view's switches follow when its scale or the annotation scale
  changes, while they are as a new view's would be; set by hand otherwise, they stay. Turned
  on anyway, the Inspector says they may crowd. Opening a drawing leaves them as saved.
- **A new annotation scale leaves dimensions where they are.** Changing it no longer moves
  every label further from or closer to what it measures: labels keep their place in the
  model, and only text and arrows change size, as in Revit and AutoCAD.
- **Double-clicks on sheets register every time.** Two quick double-clicks in a row both
  count (a third quick click no longer turns into a triple-click), and they, and picks,
  reach as far from a dimension or note as on the canvas.
- **Brought onto a sheet, dimensions keep their place in the model.** Move or Copy onto sheet
  sets a dimension's label where it is in the model, seen through the view, as SolidWorks
  brings model dimensions into a drawing (notes already did); text and arrows keep their
  paper size.
- **Driving dimensions are set from the sheet.** Double-click a dimension that drives the
  model, where a view shows it or as a sheet dimension brought from it, and type a new value:
  the model follows, as with SolidWorks' model dimensions on a drawing.
## Why won't this move?

- **Ask what holds a point.** When a drag of picked geometry ends with nothing moved, or from
  **Why won't this move?** in the canvas menu on a picked point or curve, a card says what holds
  it (a fix, a locked layer, a relation, or several) and draws the nearest holders picked. When
  one relation or dimension is all that stops it, the card offers **Remove …** (one undo step).
  Nothing is removed on its own.

## Sheet dimensions

- **Chain and Baseline rows on sheets**, as on the canvas: each click adds the next dimension
  through the same view, **B** switches chain and baseline, and Esc or Enter ends the row.
- **Align and Space evenly** work on picked sheet dimensions, and a dragged label snaps level
  with a parallel one (Ctrl places it freely).

## Moves

- **Moves follow a line passed over** is now a preference (**Preferences → Editing → Move**),
  off by default. Off, a line you rest on still lights up as a guide, but X and Y stay global
  (or follow the coordinate base). On, X goes along the line as in 2.0.1.

## Views

- **Add view no longer puts the new view on a sheet.** Drag its crop in the model as before;
  the view joins the Views list, picked, and goes on a sheet when you drag it there (or use
  Place on). **Add a view of the whole drawing** on an empty sheet still places it.

## Arrange and underlays

- **Icon buttons for arrange.** Bring to front, Forward, Backward and Send to back are one row
  of icon buttons, in the Inspector's Arrange section and on the underlay card. Each tooltip
  names the step and its shortcut.
- **Quarter turns.** An underlay's 0 / 90 / 180 / 270 buttons are now two quarter-turn buttons
  beside its Angle, turning 90° either way about its middle.

## Faster

- **Dragging everything in a big drawing** spends less time finding what overlaps.

## Fixed

- **Typing one end of a slot's radius** moves the slot by about the change. Before, typing a
  new radius on one rounded end of an unequal slot could slide the whole slot about 100 mm.
- **Sheet logos** no longer grow spikes or break at sharp corners, whatever the zoom.
- **Dimension lines** stop inside a closed arrowhead instead of poking out past its tip, on the
  canvas, on sheets and in PDFs.
- **Ctrl+Shift+C** runs Copy as PNG; before, it copied the selection as drawing data.
- **Fix on a sliding point.** A Fix on a point that slides along a fixed line is no longer
  refused as already implied.

<!-- PRs: #753 #759 (fixes #750, part of #531) #760 (fixes #688, #690) #764 (#513) #765 #767 #768 #769 #772 #776 (fixes #427) #778 (part of #774) -->

# What's new in Beta 2.0.2

Another quick update (Beta 2.0.1's notes are below). Drawings are still file format 50, so Beta 2.0,
2.0.1 and 2.0.2 open each other's drawings. A block's value limits, new here, are kept by the
older builds but not enforced by them.

## Walls

- **A click picks a segment; a double-click picks the whole wall.** A click on a wall's face,
  end, fill or centreline picks that segment only: Delete, Move, Copy, a drag by the face and
  relations act on it, and only its faces light up. Shift adds segments, Ctrl takes them away.
  Double-click (or Tab, then click) for the whole wall; a box still picks whole walls. The
  Inspector says which segment it is ("Segment 2 of 4"), and wall settings such as thickness,
  justify and joins still apply to the whole wall.
- **Changed:** dragging a wall by its face without picking it whole first moves that segment,
  and the segments joined to it stretch. Double-click first to move the whole wall.

## Parametric blocks

- **Value limits.** Give a block's values a Min, Max and Step in the types table. A value below
  Min, above Max or between steps is refused, with the limit named ("between steps: 600 mm or
  700 mm"). Dragging a value in the Inspector keeps within the limits and moves by the Step.
  Narrowing a limit changes no copy that is already drawn.
- **Check types.** A button in the types table draws the block with every type, every copy's
  values and each limited value at its ends and steps, and lists what breaks a limit or can't
  be drawn. It changes nothing.

## Fixed

- **Parameters sliders.** Dragging one length's slider no longer runs it down toward zero. A
  slider now ranges from half to one and a half times the value (an angle ±45°), and a scrubbed
  value is written in the drawing's units, such as `5'-2"`.
- **Big moves are quicker.** Dragging a large selection does less work each frame.
- **Drag.** An arc made on points that are being dragged now shows where it is during the drag.
- **Fewer crashes.** More of the editor recovers from an unexpected state instead of closing.

<!-- PRs: #739 #741 #743 #746 #747 #748 #749 #751 (also #744 website, #745 CI) -->

# What's new in Beta 2.0.1

A quick update to Beta 2.0 (its notes are below). Drawings are still file format 50, so Beta 2.0
and Beta 2.0.1 open each other's drawings.

## Fixed

- **Scale.** Three fixes that missed Beta 2.0. The dashed 100% ring is gone. Scale by reference
  measures from the reference's first end, and the end picked second follows the pointer. After
  choosing a base point with B, 100% sits a quarter of the part's size out from it, so a base
  point close to the part no longer makes the scale jump.

## Moves along a slanted line

- **Rest on a line, and X and Y follow it.** During a move (G or a drag), rest the pointer on a
  straight line: small axes turned to match it ride on what is moving. X goes along the line,
  Y square to it, and a typed distance goes exactly that far. Without a lock, the typed boxes
  are **Along** and **Across**. Press the key again for the global axis, then again to let go.
- **Set as coordinate base.** For several moves the same way, pick a line, a wall or a block
  copy and press Shift+B (or use the canvas or Object menu); Shift+right-click sets it to what is
  under the pointer. A ring and dot mark where its axes meet. Moves follow it until you click
  **Base at …°** in the status bar or clear it, which goes back to global coordinates. A turned block copy
  gives its own turn, so a turned chair can slide along its own side. It lasts for the session
  and isn't saved in the drawing.
- **New preference, off by default:** Preferences → Editing → Show where a move, rotate or scale
  began keeps a faint outline at the start.
- **Changed:** Shift+right-click with the Select tool sets or clears the coordinate base instead
  of opening the menu. Preferences → Input turns that off.

<!-- PRs: #732 #733 #735 #736 -->

# What's new in Beta 2.0

Beta 2.0's notes (Beta 1.9's are below). Drawings saved by this version are file format 50.
Older drawings open as before, but **Beta 1.9 and earlier can't open a drawing saved by this
version**: they ask you to update Drift. Keep a copy saved from Beta 1.9 if you need to go back.

## Smart guides you can trust

- **A guide that shows is true.** A move lands on the guide it shows, by G or by mouse, with
  grid snap on or off. A guide isn't drawn if the move stopped short of it, and rotating shows
  none.
- **You choose what guides start from.** Rest the pointer on a point and a small + marks it;
  passing over does nothing. Ends, points, centres, midpoints, quadrants and the origin can be
  marked, in the drawing, in block copies and in underlays.
- **Guides work with geometry.** A level line near a slanted wall face ends exactly where the
  two meet. A 45° line stops level or plumb with a marked point. A point off the grid still
  guides with grid snap on.
- **Extensions, crossings and parallel.** Rest on a line and a guide runs on past its ends.
  Mark two lines and a point goes where they would meet. Where two curves cross is a snap of
  its own. A line drawn near the angle of a marked line comes out parallel, and one drawn
  beside it can snap perpendicular.
- **Whole objects line up as you move and place them.** Edges, middles and the base point
  line up with nearby shapes, groups, block copies and wall faces, with a dashed guide between.
- **Automatic relations never move what was there.** A line ending on other geometry gets
  Horizontal, Vertical, Perpendicular or Tangent only if it already has that direction exactly.
- **A line pulled by its end keeps its direction**, so you can lengthen or shorten it without
  turning it.
- **A switch.** The **Smart guides** button on the status bar turns them on and off, with
  separate checks for **Points and directions** and **Objects**. Perpendicular & tangent is
  part of it now; **Object snaps** turns every snap but the grid's off and on.
- **Moves can be based on the centroid**, and B marks it for rotate and scale too.

<!-- PRs: smart guides (#703, #704, #705, #706, #707, #711, #712, #713, #729), keep direction (#717), grid snap along curves (#634) -->

## Align, Scale, Measure and Lasso

- **Align (Shift+A).** Click the edge that stays, then each edge to line up with it: flush or
  parallel, the whole shape or one side, one undo step each, and no relation left behind.
  Space flips it to the other side. What moves and what stays are lit.
- **Flush once, Parallel once.** With things picked and a line picked last, the quick bar and
  the canvas menu line the others up with it in one click.
- **Scale (SC)** is a real command: scale live about the middle, type a factor (`2`, `3/4`),
  B for a base point, R to scale by reference.
- **Measure (Ctrl+D)** gives distance, angle and area without adding a dimension.
- **Lasso.** A freehand select in Select's flyout; S switches between them. With Select,
  Alt+drag still draws a lasso.
- **Moves, turns and scales carry on past the canvas edge**, as in Blender: the pointer wraps
  to the other side, and crossing a panel no longer stops the operation.

<!-- PRs: quick alignment (#715, #722, #723, #724, #730), Scale (#719), Measure (#697), Lasso (#716), continuous grab (#721) -->

## Dimensions and the solver

- **Chain dimensions work like SolidWorks:** in Chain or Baseline, click entities one after
  another, and each click adds the next dimension.
- **Dimension to a block copy's box**: its corners, side middles, centre and insertion point.
- **A typed radius or temporary distance no longer moves other geometry.** Typing into a
  temporary distance keeps the side it is measured from in place.
- **Fewer false alarms.** A sketch is no longer called conflicting because of free curves
  hanging off it, and the L section's inner corner is no longer read as fully defined when it
  isn't.
- **A held arc keeps its radius** when its dragged end is fixed.

<!-- PRs: chain dimensions (#701), block box dimensions (#656), solver batch (#687), false conflict (#675), temporary distance (#676), constant lines for linked views (#725) -->

## Walls and locked layers

- **Walls move as walls.** Move, Rotate, Copy, Duplicate, the clipboard and arrow-key nudges
  take what a pick moves, and a lone door slides along its wall.
- **Trim, Extend, Split, Fillet and Chamfer** work on a wall pick instead of refusing it.
- **Relations go on the segment you clicked**, not the whole run of walls.
- **Wall faces, jambs and corners** snap and dimension as references.
- **Locked layers stay locked.** Geometry on one no longer moves through relations, fixes,
  shared ends, fillets, welds or wall changes, and a box selection leaves it out. Drawing or
  placing onto a locked or hidden layer warns and is refused.

<!-- PRs: walls #589 (#650, #652, #653, #654, #655), locked layers (#691, #696, #726) -->

## The look and the menus

- **The menus are grouped by job.** View is regrouped; new **Object** (groups, blocks,
  Arrange) and **Inspect** (Measure, Check sketch) menus; Modify only edits geometry.
- **The rail** reads Select, Measure | Draw | Build | Transform | Modify | Annotate, with Scale
  in Transform.
- **Preferences in five grouped pages**, the way Blender's are.
- **An Illustrator-style keymap**, beside Drift default and AutoCAD-style.
- **Arrow nudge distance** is a preference, and rotate by reference shows lines from the pivot.
- **Section and elevation marks** come in three teardrop styles, chosen per drawing.
- **Text sizes in in, mm or pt**, a drawing setting. Several texts or notes can be edited at
  once in the Inspector.
- **Trim's drag trail** is a thin red line: everything it crosses goes.
- Text that overflowed its space in several places now fits.

<!-- PRs: menus (#727), rail (#718), Preferences (#684), Illustrator keys (#637), nudge and rotate (#696), marks (#667), text sizes (#646), several texts (#644), trim trail (#720), text fit (#682, #686) -->

## Blocks and the library

- **Blocks with no copies** can be found, placed, deleted and purged from the Blocks panel.
- **Desk – Task Chair**, a parametric family, and a task chair on its own.
- **Library blocks that stand on the floor hide what's under them**, and the dining chairs'
  fills are fixed.

<!-- PRs: blocks (#686), desk (#702), opaque blocks (#651, #660) -->

## Files and steadiness

- **Import, export and AI link fixes**, including two ways the AI link could overwrite a
  drawing.
- **Pasted formulas** the drawing's variables don't match are unlinked instead of broken.
- **Offsets too large for the shape** are refused instead of leaving pieces that don't join.
- **A sheet view hatches only what it shows.**
- **Crashes fixed:** hostile expressions, a hatch too big for its pattern, and the rest of the
  app no longer stops on an unexpected value.
- **Typing 5'-6 means 5' 6"**, with or without the inch mark.
- **Faster on big drawings:** drags and big moves search less.
- **On the Mac,** Finder shows a .drift file as a Drift drawing, not JSON text.
- **Drift is open source again**, under GPL-3.0-or-later.

<!-- PRs: import/export (#661), paste (#663), offsets (#664), hatch window (#665), crashes (#682, #709, #710, #714), feet-inches (#682), perf (#674, #679, #681, #658), Mac (#685, #699), DWG (#680), licence (#647, #648) -->

# What's new in Beta 1.9

Beta 1.9's notes (Beta 1.8's are below). Drawings saved by this version are file format 49.
Older drawings open as before, but **Beta 1.8 and earlier can't open a drawing saved by this
version**: they ask you to update Drift. Keep a copy saved from Beta 1.8 if you need to go back.

## Parametric blocks

- **Make block keeps how the shape behaves.** Curves with relations or dimensions become a
  parametric block: it keeps them and the variables they use. Each copy can take values of its
  own in the **Inspector**, under **Values**. A value the block can't take is refused.
- **Name a value by typing.** Type a new name (say `Width`) into a dimension and it becomes a
  variable.
- **Types.** A type is a named set of values, such as a bed's Queen. Pick one from the
  **Type** field in the Inspector, the chip beside the copies, or Alt+T; the canvas shows each
  before you choose. **Edit types…** (Shift+Alt+T) shows every type in a table. While placing,
  Space steps through them.
- **Furniture and lighting in the library are parametric:** one block a family, the standard
  US and metric sizes as its types, and any other size typed on a copy.
- **Restaurant dining tables** replace the residential ones, in US sizes, with a new 20 × 22
  chair. **Overhang** tucks the chairs under the table.
- **Dimension to block copies.** Dimension picks a copy's points and curves, in the model and
  on sheets. These are reference dimensions, and follow the copy and edits to its block.
- **A right-click ends block placement.**
- **The Blocks panel is New block and the library.** It no longer lists the drawing's own
  blocks: rename one, set its base point or pick all its copies in the Inspector, with a copy
  picked. To place one again, duplicate a copy.

<!-- PRs: parametric blocks (#609), library (#611, #621, #622, #625), block dimensions (#623) -->

## Sheets

- **Detail views (Shift+V).** Draw a circle or box round part of a view, then click where its
  enlarged detail goes. The outline and letter follow what the detail shows.
- **Type in the title block.** Click text in the title block, revision table or a view title
  and type there. Tab goes to the next field and Esc puts the old text back. The sheet count
  and detail letters can't be typed in place.
- **Pick sheet notes and dimensions together,** and with views, to move, nudge, copy, paste or
  delete. A note whose leaders all point into moved views goes with them.
- **Leaders on a sheet note:** add, re-attach, reshape or delete one.
- **Dimensions stop at a view's crop** with a break mark.
- **Duplicate with contents** copies a view and everything in it in one step.
- **A view's frame shows only on hover** or when picked, and a round detail's is a circle.
- Long sheet and view names end in "…", with the full name in a tooltip.

<!-- PRs: detail views (#624), fields in place, view bounds (#626), sheet annotations (#620), duplicate view (#574), long names (#575) -->

## Colors, hatches and fills

- **A new color picker:** a large preview, HSL, RGB and OKLCH sliders, an eyedropper, and swatch
  groups (Tailwind, Material, Apple, RAL Classic, AutoCAD's index and your own).
- **A pattern library:** 102 patterns in six sections, some with true curves, and every finish
  at its real size. Browse swatches, search, and keep **Favorites**.
- **Tile, plank and brick made to size,** with the joint and layout you set, a count of whole
  and cut pieces, and the smallest cut.
- **Paper fill,** beside Solid and Hatch, hides what it covers: the background's color on
  screen, white in print.
- **A lost fill keeps its last shape** when the drawing is saved and reopened.
- A hole in nested circles and ellipses goes to the right shape.

<!-- PRs: colour picker (#590, #626), patterns (#565), paper fill (#625), lost fill (#560), holes (#577) -->

## Walls and doors

- **Temporary dimensions on the wall segment you click:** its length, the distance to the walls
  either side, and the thickness.
- **Type a door or window's width and offset** on the canvas: double-click either label.
- **Doors stay put when a wall end moves,** and moving a door can't break its wall.
- **Door jambs** are drawn with the door. Set their width and depth in the Inspector.

<!-- PRs: walls and doors (#591, #616, #619), jambs (#586) -->

## Drawing and dimensions

- **Swap dimensions.** When a new dimension would over-define the sketch, **Swap** makes it
  drive and turns the one in its way into a reference, in one undo step.
- **A typed size keeps the radii it doesn't name.**
- **Drags don't flip lines.** A drag stops at the last valid shape instead of turning a held line
  or arc round, and a **G** move is confirmed where its preview was.
- **A Ctrl box toggles** what's in it. Shift still adds.
- **Bold and italic texts:** Ctrl+B and Ctrl+I, or the Inspector.
- **Mirror:** click a vertex to start a temporary axis.
- **Scrolling on Automatic** no longer takes a fast mouse wheel for a touchpad.
- **Switching construction on or off** keeps the shape you're drawing and the pointer.
- Values no longer show noise such as `46.00000000000001 in`.
- New layers take a name no layer has.

<!-- PRs: swap (#569), typed size (#570), drags (#561, #603), Ctrl box (#617), bold and italic (#579), mirror, scrolling, construction (#626), decimals (#618), layer names (#627) -->

## Files, the AI link and the look

- **Four crashes on damaged input are fixed.**
- **Imported texts with no size are skipped** and counted in the import report. Before, they
  could stop a saved drawing from opening again.
- **AI link:** it makes and changes parametric blocks and their types, and dimensions the gap
  between two parallel lines.
- **A new logo:** an open D, and a Drift wordmark on the start screen and in About.

<!-- PRs: hostile inputs (#585), imported texts (#580), AI link (#566, #609, #611), logo (#563, #564, #567) -->

# What's new in Beta 1.8

Beta 1.8's notes. Beta 1.7 was not published, so this release also brings everything in
"What's new in Beta 1.7" below. Drawings saved by this version are file format 46. Older
drawings open as before, but **Beta 1.7 and earlier can't open a drawing saved by this
version**: they ask you to update Drift. Keep a copy saved from an earlier version if you
need to go back.

## Pies and the Selection filter

- **One Selection filter control** at the right end of the top bar, with every tool. It
  names what Select picks (**All**, **Edges**, **3 kinds**) and opens a list of the kinds,
  each with its icon and name, plus **Pick everything**.
- **A click on a filtered-out kind says so:** "Fills are filtered out · Selection filter:
  Edges only". Click the message to pick everything again.
- **Selection filter pie (Shift+Q).** Hold Shift+Q and flick towards a kind to pick only
  it, or towards **All** for everything. Tap it to leave the ring open and click kinds on
  and off; every kind you click stays.
- **Snap pie (Shift+S)** turns kinds of snap on and off. What you set is kept for every
  drawing and across restarts.
- **Snap kinds button** in the status bar. It lights up while a kind of snap is off that no
  other switch there shows, and its menu turns each kind on and off and has **Snap to every
  kind**.
- **All three pies work the same way:** hold the key and flick, or tap it and click. While
  a pie is open, each choice's letter picks it too. A pie closed while its key is still held
  stays closed.

<!-- PRs: Selection filter control (#504), Selection filter pie (#541, replaced by #549), pies and snap kinds (#558) -->

## A new Layers panel

- **Click a swatch for a color picker:** **Ink**, the drawing's colors, recent ones, a
  palette, a hex value or **More…**. A fill can follow the stroke with **Match stroke**.
- **A line cell** shows each layer's weight and line type. Click it to pick either.
- **Print is a switch on the row**, beside snap, show and lock.
- **Change several layers at once.** Ctrl-click or Shift-click rows, then set a color,
  weight, line type or print setting on one of them: it goes to all, in one undo step.
- **The filter is always there.** In a narrow panel the names keep their room and the
  switches every layer has on fold away first.
- An unset fill, hatch, dimension or underlay color shows what it falls back to. Esc on an
  open menu closes just the menu. The underlay blurb is now the Import button's tooltip.

<!-- PRs: Layers panel (#558), underlay blurb (#507) -->

## Relations, dimensions and fillets

- **Relation symbols sit on their curve**, and a tangency symbol sits at the joint, as in
  Onshape. Symbols no longer pile on top of each other, and picking a wall moves no other
  symbol.
- **Dimension the gap between two concentric circles or arcs.** With **Dimension**, pick
  one, then the other. The AI link can add one too. This is why the file format is now 46.
- **Pick a dimension by its extension lines**, not only its text. Click again to pick the
  curve underneath.
- **A typed angle turns the side** instead of flinging the corner far away. Changing a
  triangle's 90° to 145° swings the side round at its full length, and a fillet at the
  turned corner keeps its radius.
- **Changes ease into place.** A typed value, a new relation, undo or redo moves the
  geometry smoothly over a moment instead of jumping. Turn it off with **Preferences →
  General → Animate solves**. Walls ease too, without a wobble.
- **Fillets clamp, like Blender's bevel.** A fillet too big for a side takes the side whole
  and joins on to the next one, on one corner or on several. Two fillets meet wherever they
  meet, and they stay smooth when a dimension changes later.
- **A side a fillet takes keeps what's on it.** A leader's tip moves onto the arc. Anything
  else tied to the side keeps it as construction, and the message says so.
- **Kept corners and fillet centers are small muted crosses** until you hover or pick the
  fillet or its lines.

<!-- PRs: relation symbols (#558), gap dimension (#521), extension lines (#540), typed angle (#518, #520), easing (#517, #558), fillets (#558), muted corners (#503) -->

## Drawing and editing

- **Trim and Extend ignore what's picked.** They always cut against every curve, as Power
  Trim does in SolidWorks, and leave the selection as it was. A trim drag across a shape
  you just drew no longer takes a whole side away. This replaces the picked-curve cutting
  described under Beta 1.7.
- **Drags don't snap to themselves.** Nothing a drag moves, or pulls along, is a snap
  target, and a snap holds a little way before letting go, so dragged shapes don't jitter.
- **The right button no longer pans.** Pan with the middle button or scrolling. A right-click
  that wobbles or is held a moment still finishes the tool.
- **G can pick a base point first:** turn on **Preferences → Editing → G picks a base point
  first**. Nothing moves until you click the base point, then the destination.
- **Fill tool: H again** switches between Solid and the last hatch pattern.
- **Tangent arc: Space** steps through tangent, reverse tangent and free.
- **Grid spacing: Auto or Fixed spacing**, under **View → Grid spacing**. Type the spacing
  (`600`, `1'`, `3.6 m`) and the divisions per major square. Grid snap and arrow-key nudges
  follow it.

<!-- PRs: power trim (#555), drag snaps (#546), right button (#556), G base point (#539), papercuts (#503), grid (#542) -->

## Walls and openings

- **Resizing an opening moves no other opening**, on its wall or any other. An opening
  grows only into its own free stretch, and its offset stays put when a neighbor changes.
- **Joining walls keeps a dimensioned, fixed or locked end** where it is. The other wall
  moves to meet it instead.
- **Walls are never flagged as overlapping**, in the status bar or by **Select overlapping**.
- Walls no longer twitch when an opening is moved from the Inspector.

<!-- PRs: openings (#550), wall joins (#552), overlap check (#548), walls ease (#558) -->

## Panels and sheets

- **Floating panels open where they cover nothing:** back where they last floated, or the
  next free spot, never on another panel or on what you've picked. They snap to the canvas
  edges and to each other as you drag them.
- **The drawing holds still** when a dock opens, closes, folds or is resized.
- **Panels are never narrower than their contents.** Dragging a floating panel's left edge
  widens it as you drag, and dragging its right edge past the canvas no longer shifts it.
- **Views nest under their sheets** in the Sheets panel. Right-click a view to place, zoom
  to, move or delete it, or drag it onto another sheet. It keeps its spot on the paper.
- **Export or print one sheet** from its right-click menu. Export and Print otherwise live
  in the **File** menu.
- **A placed view's Inspector** says which sheets it's on, and keeps its actions in a **⋯**
  menu by its name.
- **A new sheet stays in the background:** the canvas stays where it was.
- The empty canvas no longer shows a prompt, and the start screen's unit switch slides.

<!-- PRs: floating panels (#554, #557, #507), Sheets panel (#508), new sheet (#519), canvas and start screen (#558) -->

## Your settings

- **Change any keyboard shortcut** in **Preferences → Input**. Search for a command,
  click its key and press a new one. Start from **Drift default**, **AutoCAD-style** or **Illustrator-style**; your
  changes become your own preset, which you can rename or reset.
- **New drawings use your units.** Set **New drawings** in **Preferences → General**. On
  first run Drift follows your computer's region.
- **Your title block logo carries over.** Choosing a logo on a sheet makes it the one new
  drawings start with.

<!-- PRs: keyboard shortcuts (#543), units and logo (#511) -->

## Faster and steadier

- **Letting go of a big move is faster.** On a 70,000-curve drawing with every curve moved,
  recording the move for undo and checking the drawing again take a fraction of the time.
- **A DXF whose blocks place themselves imports quickly**, cut where the loop begins, with a
  note saying so.

<!-- PRs: big moves (#524, #527), DXF blocks (#545) -->

# What's new in Beta 1.7

Beta 1.7's notes (Beta 1.6's are below). Drawings saved by this version are file format 45.
Older drawings open as before, but **Beta 1.6 and earlier can't open a drawing saved by this
version**: they ask you to update Drift. Keep a copy saved from Beta 1.6 if you need to go back.

## A new look

- **One top bar** holds the menus, undo and redo, the Model and sheet tabs (centred, with
  **More sheets** for the ones that don't fit), search, and the switches that show and hide
  the panels. It replaces the menu row and the tab strip.
- **A slim tool rail** with rich tooltips. A toggle at its foot brings the tool names back,
  and it takes two columns when the window is short.
- **Quick-constrain bar.** With Select, the relations and dimensions that fit what you've
  picked are one click away on the canvas. Turn it off in **Preferences → Drawing aids**.
- **Panels on one grid:** the Inspector, Layers, Parameters, Sheets and Blocks share one
  layout, with fields that fill the column and themed sliders, checkboxes and menus. A
  sheet's paper and scale are in the status bar.
- **The status bar** leads with the tool's hint, zooms with − / % / +, and shows X and Y
  while the pointer is on the canvas.
- **Looks: System, Midnight, Obsidian and Light**, under **View → Appearance**. Text contrast
  meets 4.5:1 in all of them.
- The start panel, command palette, messages and menus are restyled to match. In the menus,
  only the first tool of a key cycle shows its key; its tooltip says what pressing it again
  does.

<!-- PRs: Studio redesign (#490), menu bar and rail polish (#479), looks (#374) -->

## A view's settings in one place

- **A placed view's Inspector has two sections.** **View** is the view itself, the same on
  every sheet it's on: name, scale and Fit, what it shows, and its layers. **On this sheet**
  is how this sheet shows it: frame, title, border and alignment. The Sheets panel's Views
  list no longer edits the same things under other names.
- Panels stay in front of the canvas, and **Poché** is now called **Fill**.

<!-- PRs: right panels (#488) -->

## Smoother drags

- **Dragging no longer jumps.** A small move of the pointer could make geometry leap, or run
  one way and snap back. A long move is now taken in steps from where the drag began, so
  each frame follows on from the last.
- **A point dragged across its circle's centre goes straight through**, and a line hanging
  from what you move keeps its length instead of being stretched.
- **Edits keep shapes.** Adding a relation or a dimension keeps arcs' radii and lines'
  directions where it can: Parallel no longer stretches the lines it turns.
- **The same drag gives the same result** at any drawing size and distance from the origin.
- Whole-move drags, and what happens when you let go, are faster on big drawings.

<!-- PRs: smooth drag (#489), circle centre (#365), solver redesign (#391, #394, #399), same at any size (#377), big-drawing drags (#363) -->

## Type notes and texts on the canvas

- **Notes and texts are typed where they are**, with no popup, as in a design app. Placing a
  note or double-clicking one starts typing at once. Click places the caret, drag selects,
  double-click picks a word, triple-click a line, and Ctrl+A everything. Up, Down, Home and End
  follow the lines as they are set on the canvas.
- Return adds a line. Esc, or a click away, finishes and keeps the text; a new note left empty
  goes. Ctrl+Z undoes the whole edit. Ctrl+B and Ctrl+I switch the note's bold and italic.
- The frame and leaders follow the text as you type. Model notes, sheet notes and texts all
  work the same.
- **A leader's tip stays put** when you split, trim, extend, fillet or chamfer the curve it
  points at, and through undo and redo.
- **Zoomed-in text stays sharp:** text taller than the screen's text cache is drawn as outlines.
- **Liberation Sans is the standard font**, on screen, in PDFs and in SVGs. It is the same
  width as Arial and Helvetica, so labels don't move. Arrowheads are slimmer (22.5°).

<!-- PRs: live text (#478), leader tips (#474), vector text (#375), font and arrows (#374) -->

## Picking, chaining and relations

- **Tab chains only within one shape.** Each curve remembers the shape it was drawn in, so Tab
  no longer runs on into a shape that only shares a corner with it. A new path joins a shape
  only where it continues from that shape's open end. Older drawings chain as before.
- **Click again to pick the next thing underneath.** With Select, a second click on the same
  spot picks the next overlapping item, and wraps round.
- **Show relations: Off, Picked only or All.** **View → Relations**, or Alt+R to step through.
  **Picked only** shows the relations on what you've picked, on both curves of a pair. Relation
  symbols are larger and keep clear of the transform handles.
- **The red "N conflicting" pill picks the conflicting relations** when clicked, ready to
  delete or change one. Redundant relations are marked in the Relations list.
- **Automatic relations** leave out ones the drawing already implies, for every snap. Sketched
  lines within 3° of level or plumb get Horizontal or Vertical.

<!-- PRs: figures (#475, #477), pick cycling (#419, #449), show relations (#457, #382), conflicts pill (#469), automatic relations (#437, #380) -->

## Points join only when you want them to

- **Auto merge, off by default.** Dragging a point onto another shape's point no longer fuses
  the two: it lands there and stays its own. Lines and arcs drawn on another shape's point
  get their own point too. Turn **Auto merge** on in the status bar (Shift+Alt+M) to join
  them, or hold Ctrl as you drop to join just once. The snap marker shows **Join** when a
  drop would join.
- **Weld points.** Pick points and press **1** to weld them onto the one you picked last, or
  **Shift+1** to weld them at their centre.
- **Layers never join.** Drawing or dropping onto another layer's geometry snaps to it, but
  the two stay separate points, even with Auto merge on. With automatic relations on, a
  Coincident relation holds them together. Welding points on different layers does the same.

<!-- PRs: auto merge and weld (#493), layers never join (#428) -->

## Tools

- **Mirror without drawing a line first:** click two points for a temporary axis. Clicking a
  line still mirrors about it.
- **Trim across walls** trims them whole.
- **Space while drawing a wall** steps Left → Right → Centre.
- **PDF export or Print with no sheets** asks how to place the drawing: at 1:1, or fitted to
  the page and labelled with its scale.
- **Shift+D** leaves no stray copy when the pointer is off the canvas or the layer is locked.
- **A new drawing starts with "Layer 1".** Layer 0 shows only in drawings that have one, such
  as DWG and DXF imports.
- The Custom scale field starts empty after Esc or a click outside.
- **Esc no longer leaves a sheet.** Go back with **Back to model**, or step through the Model
  and sheet tabs with Ctrl+PgDn and Ctrl+PgUp.
- **No stray `~` on dimensions** whose value only differs by rounding noise.
- A floating panel's resize stops at the canvas edge instead of growing the other way.

<!-- PRs: mirror axis (#418), trim walls (#413), papercuts (#416, #412, #447, #492), floating-panel resize (#493), PDF with no sheets (#417), Layer 1 (#454) -->

## Drift script and the AI link

- **Blocks from a script:** `block`, `place` and `explode`. The AI link has a `blocks` tool
  to make, place, list and explode blocks.
- Each `add_geometry` item is its own shape, so Tab doesn't chain across shapes that share
  corners.

<!-- PRs: script blocks (#470), blocks tool (#458), figures (#477) -->

## Steadier

- **Undo keeps to 64 MB** as well as 500 steps, so a long session on a big drawing doesn't run
  out of memory.
- **Guards against crashes** in tool input, commands and opening files. A double-click on a
  locked layer no longer crashes, and a PDF with an odd character code imports.
- Fills, walls and openings stay right when a drawing is far from the origin or very small.

<!-- PRs: undo budget (#471), never-crash (#443, #444, #449), PDF import (#402), regions (#472), openings (#473) -->

## Notes and dimensions on sheets

- **Annotate a sheet, not just the model.** With a sheet's tab open, **Note** and
  **Dimension** work on the paper, as in AutoCAD's paper space or a Vectorworks viewport's
  annotations. What they make belongs to that sheet and shows only there, so a 1:50 plan
  and a 1:10 detail of the same room each get notes placed for their own scale.
- **True sizes at any scale.** A sheet dimension measures the model through the view you
  click in and reads its real size, whatever the view's scale, with text and arrows at
  their paper size. It is a reference: it never holds or moves the geometry.
- **They follow the drawing.** A dimension's ends and a leader's tip stay on the model as
  the geometry changes, the view is moved on the sheet or its scale changes. A note's text
  stays where you put it.
- **Bring the model's annotations onto a sheet.** Right-click a note or dimension in a
  view for **Move** or **Copy onto the sheet**, or do a whole view's from its Inspector.
  It lands where it was on the paper, so a drawing annotated in the model can be turned
  into per-sheet annotations without redoing them. A dimension that drives the geometry
  stays in the model and stops printing in that view.
- **Pick, drag, edit, delete.** Each is one undo step. Deleting the geometry or the view
  one is tied to takes a dimension with it and a note's leader off, in the same step.
- They print and export with the sheet (PDF and SVG; DWG and DXF are the model, so
  they have none), and save with the drawing.
  Older drawings open as they were. The file format is 45: Beta 1.6 and earlier ask
  you to update Drift before opening a drawing saved by this version.

<!-- PRs: sheet-annot (#432, part 1 and part 2) -->

## Arrays preview before you apply them

- **Linear and circular patterns are now arrays**, and they show before they're made.
  **Modify → Linear array…** or **Circular array…** draws the copies on the canvas as a
  preview, and every change to the count, spacing, angle or centre redraws them as you type
  or drag. Nothing is added until you click **Apply** (or press Enter), and the whole array
  is one step to undo. **Cancel** or Esc leaves the drawing as it was.
- The Inspector's **Array** section switches between **Linear** and **Circular** at the top.
  Its fields still take expressions and units (`W/3`, `3 m`); one that doesn't work out
  turns red, and the preview keeps its last good value.
- The palette still finds them by "pattern", AutoCAD's ARRAY and AR.

<!-- PRs: array preview (#455) -->

## Trim and Extend cut against what you meant

- **Trim and Extend no longer pick up curves you didn't pick.** With curves picked, Trim and
  Extend cut only against those, and keep them picked as they go. Starting Trim or Extend
  again later used to cut only against those leftovers, without saying so, and could remove
  a whole side past a crossing and leave a filled shape open. Now the next Trim or Extend
  cuts against every curve unless you pick curves again.
- **The picked curves count from your first click.** Before, whatever was picked when the
  pointer first crossed the canvas was used, even if you changed the selection before
  clicking. The hint shows which curves will cut until you click.

<!-- PRs: trim cutting set (#461) -->

## Annotations at print size

- **The canvas shows dimensions and notes as they print.** Dimensions, notes, leaders and
  section and elevation marks show at their printed size for the drawing's scale and zoom
  with the drawing, as in AutoCAD or Vectorworks: at 1:50, 3.5 mm text stands 175 mm high
  in the model. Zoomed far out, text too small to read shows as a faint bar. **View →
  Annotations at print size** turns it off for the fixed screen size of before.
- **Dashes at print length.** Dashed, hidden, centre and phantom lines show their printed
  dash lengths for the drawing scale on the canvas, never shorter than before.
- **Text prints at its stated height.** Dimension and note text set 3.5 mm high now prints
  with capitals 3.5 mm high, as the guide always said (it printed about 2.5 mm). Text on
  sheets and PDFs is larger than before; no setting changed.
- **Labels keep their place on paper.** A dimension label you place sits the same distance
  from its line on every sheet, at any view scale, instead of crowding in on a 1:100 plan or
  floating off a 2:1 detail. Older drawings' sheets look as they did.
- **New text follows the drawing scale.** The Text tool, a paste, the AI link and scripts
  all make text at the drafting text height times the drawing scale, so it prints at that
  height (at 1:1, 3.5 mm rather than 10 mm). The Text tool's **Height** is a paper height,
  with what it comes to in the model beside it.
- **One scale menu** (drift-releases#33) for the drawing scale, views and underlays:
  architectural scales up to 2" = 1", 1" = 1" (full size) and 6" = 1'-0", engineering and
  metric scales, and a **Custom** field that takes `1:37`, `5" = 1'-0"` or `2:1`. Imperial
  drawings write full, half and double size the architectural way.
- **New views at the drawing scale.** A new sheet's view, and a view made from a section or
  elevation mark, start at the drawing scale when the drawing fits, so the sheet's hatches
  and annotations match the canvas.
- **A hint when the scale doesn't suit.** If a drawing's annotations are too small to read
  even with the whole drawing in view (a plan left at 1:1), a hint offers **Set drawing
  scale…**.

<!-- PRs: anno-scale (this PR) -->

# What's new since Beta 1.5 (draft)

A running draft for the next release's notes and the website's What's new. It lives outside
`docs/guide`, so the site doesn't publish it. Grouped by what you notice; the PR list for the
release notes is in the comment at the end.

Drawings saved by this version are file format 44 (Beta 1.5 wrote 33). Older drawings open
as before, but **Beta 1.5 can't open a drawing saved by this version**: it says the file is
newer than it supports, and opens nothing. Keep a copy saved from Beta 1.5 if you need to go
back.

## What you draw is what you print

- **Print, PDF and SVG match the screen.** Fills, curves, pictures and text stack the same
  way on paper as on the canvas.
- **Arrange.** Bring a fill or shape forward or back with Ctrl+] and Ctrl+[ (add Shift to
  send it all the way), from the right-click Arrange menu, or in the Inspector.
- **Shapes are objects.** A click inside a filled shape picks the whole shape. The Inspector
  shows it as one thing with a Stroke and a Fill, like a drawing program. Set Stroke to None
  for a fill with no outline: the outline still bounds it but doesn't draw or print.
- **Fill as you draw.** Rectangle, Polygon, Circle, Ellipse, Slot and Pen have a Fill switch
  that fills each closed shape as you draw it.
- **Fills keep to their own shape.** A fill stays inside the shape it was put in, whatever
  else crosses it, and follows that shape through splits, fillets and trims. When an edit
  divides an area fill, it's marked "Covers N areas" so you can fit, split or keep it.
- **Hatch alignment.** A picked hatch shows handles to move its origin and turn it. The
  Inspector's Pattern alignment sets the origin by value or on a corner or the centre, and
  **Align to edge…** lines the pattern up with any edge. Moving or rotating a shape now
  carries its hatch with it.
- **One rule for shapes.** A fill is a shape when its outline is one closed shape or a closed
  chain of curves; otherwise it's an area fill. The Inspector's title says which, and when it
  isn't a shape, why ("4 corners not joined", "bounded by walls", …).
- **Join corners** (Modify menu, Inspector) joins corners that touch but aren't one point, as
  imports leave them, so the outline makes a shape.
- **Edit fill** (right-click a filled shape) picks its fill on its own, to restyle or move it
  apart from its outline. A double-click inside the shape does the same.
- A trimmed ring keeps its fill as a cut ring. Fills on sheets have smooth edges.

## Picking and moving

- **Selection filters.** Toggles in the top bar choose what Select picks: points, edges,
  fills, areas, blocks, text and annotations, in any combination. Alt-click or double-click
  one to pick only that kind. Ctrl+A follows the filter.
- **Moves you can type.** Dragging a selection is a proper move: X or Y locks it to an axis,
  and typing a distance and pressing Enter moves it exactly.
- **Predictable drags.** Dragging a point gives the same result however you get there, and
  geometry with nothing holding it moves without waiting for the solver.
- **Layers.** Alt-click a layer's lock or snap toggle to lock (or make snappable) that layer
  alone; Alt-click again to put the others back.
- **The last thing you pick is the active one.** When you add a relation, the active element
  stays where it is and the others conform. Pick the line to turn, then the one to match:
  Perpendicular turns the first, Equal gives it the second's size. Shift-click a picked element
  to make it the active one. It's drawn heavier in a colour of its own, and the Inspector says which
  one stays.
- **Drags that hold together.** A drag no longer crushes an arc to a point, closes it into a
  full circle or leaves its end off its circle: it stops at the last shape that works. When the
  solver can't finish a step, the drag tries a smaller one, or carries along the curve the
  dragged points are held on. A drag that can't land no longer flings the radius of an arc or
  circle you aren't moving, or shortens a line you aren't moving while swinging its end far
  past the pointer: it stops at the last shape that went.
- **A typed distance in a mouse drag.** Dragging a selection shows how far it has moved; type a
  distance and press Enter to move it exactly.
- **Big drawings draw, drag and edit much faster.** Curvature combs are drawn only while 50 or
  fewer Béziers are picked; with thousands picked they covered the drawing.
- **Picking you can predict.** Hovering lights only what a click picks: geometry on a locked
  layer no longer lights up, and a click on a locked line goes through to what's beneath.
  Groups pick whole whatever the pick filter says. An arc's or circle's centre shows, and can
  be picked, only while the curve is hovered or picked.
- **Move to layer moves the whole thing:** a shape with its fill, block copies, texts, walls
  and openings. **Layer** is the first row of the Inspector for anything that has one, and shows
  **Mixed** for a mixed pick.
- **Tab** picks a chain only along curves on the same layer. **Zoom to selection** (Shift+Z) is
  in the right-click menu.
- **A transform box on one closed curve.** One picked circle, ellipse or closed pen curve gets
  the box. A circle scales evenly from every handle.
- **Trim against picked curves.** Pick curves before Trim or Extend, and only they cut or are
  reached.

## Walls, doors and windows

- **Walls.** Build → **Wall** (W) draws walls along a centreline, with real faces, corners and
  poché that are made again whenever the wall changes. Ends that meet join by themselves, as an
  L, a T or a cross. **Join walls** and **Unjoin walls** decide by hand; **Explode walls** turns
  them into plain lines and fills.
- **Dimension a wall's face.** A dimension or relation on a wall's face drives the wall.
- **Doors and windows.** Build → **Door / window** (Shift+O) places an opening in a wall. Space
  turns through the four swings; type the distance from the nearer corner, and Tab to the width.
  A picked opening slides along its wall and flips with the arrows on the canvas, and the
  Inspector sets its offset, width, swing and size set (US or metric). Openings follow their
  wall when it moves, splits or joins.
- **Walls from lines.** A plan drawn as pairs of face lines, as imported DWG, DXF and PDF plans
  are, becomes walls in one step: Build → **Walls from lines**. The Inspector lists what it
  skipped, with a **Pick** button for each. **Walls from curves** makes walls along picked
  centrelines.
- Moving, pasting, mirroring and patterning walls keeps their faces and room fills with them.

## Offsets that follow

- **An offset is one object.** Edit the curves it came from and it follows them, for every kind
  of curve: lines, arcs, circles, ellipses, pen curves and chains of them, open or closed.
- **One distance.** Type a value into its dimension, or drag any side, and the whole offset
  changes.
- **Detach offset** (Modify menu) turns it into plain curves that no longer follow.

## Fillets, relations and expressions

- **Fillet or chamfer several corners at once.** Shift-click corners, or pick a shape before
  pressing F to take all its corners, then drag or type a size: every corner gets it, in one
  undo step. If a corner hasn't room, nothing changes; the corner is marked and the status bar
  says what size fits them all.
- **Fillets keep what you measured.** A dimension or relation on a sharp corner carries on after
  you round or chamfer it: the corner is kept as a construction point. A midpoint or an equal
  length on a side that was cut short still counts from corner to corner. **Remove fillet**
  gives the sharp corner back.
- **Closing a shape keeps its direction.** Ending a line on a snapped point keeps the Horizontal
  or Vertical it was drawn with. **Fix** on a partly defined shape pins only what's still free.
- Trim, Extend and Split no longer drop a dimension on the end they cut away.
- **An edit that would leave geometry broken is undone.** If solving an edit would leave an
  arc's end off its circle, a line's midpoint off the line, an ellipse's axes skewed or a wall
  end off the wall it meets, the edit is undone with "… undone: it conflicts with existing
  constraints". Before, it was kept with the geometry broken. Where part of a drawing already
  conflicts, an edit that creates an arc, an ellipse or a midpoint there (drawing an arc, a
  fillet, a split or a mirror) is undone the same way: clear the conflict first. A relation
  that would collapse a curve is refused as degenerate.
- **Expressions:** a plain number added to a length is in the drawing's unit, so `W + 2` in a
  feet-and-inches drawing adds 2 inches. It's stored as `W + 2 in`, so changing units later
  never changes the value.

## Menus, keys and commands

- **Draw, Modify and Annotate menus** list every tool and command, with their keys.
- **Repeat the last command** with Enter or Space while Select is idle.
- The command palette, menus, right-click menus and the shortcuts list now all come from one
  list, so they always agree.
- The thin-lines toggle moved to **Shift+Alt+W**.
- **The tool rail groups related tools.** Rectangle holds Polygon and Slot, the arcs share a
  place, Fillet holds Chamfer, and so on; a small triangle marks a family. Right-click it, or
  hold it down, for the rest. The rail goes **Draw, Build, Modify, Annotate**, like the menus,
  and fits a 1280×800 window. Move, Rotate and Pattern are on it.
- **A new Build menu** holds Wall, Door / window, Walls from curves, Walls from lines, Place
  block, and Join, Unjoin and Explode walls.
- **3-point arc leads the arcs.** A starts it, and A again steps through Tangent and Centre arc.
- **Help → Show logs folder** opens Drift's log and crash log, to attach to a report.
- Notices that aren't errors (such as "Copy removed") no longer show as errors.

## Options, groups and blocks

- **Options replace variants and snapshots.** In the Parameters panel, save the current
  state as an option: its values only, or the whole sketch. Apply one to switch to it, and
  turn on its eye to see it ghosted over the drawing.
- **Groups and blocks convert either way:** Make block from group, and Explode to group.
  A click on a fill in a grouped shape picks the group.
- **F2 renames** the picked block or group, and renaming from the Blocks panel works again.
- **Block base points.** Make block asks for the base point; Set base point moves it later
  without moving any copy.
- **Block editing stays in the block.** While a block or group is open for editing, clicks,
  Ctrl+A, box select, Fill and Trim see only what's inside it, and in a block, snapping too.
  Only Esc or **Finish editing** leaves.
- **What you make in a block edit goes into the block.** Offsets, walls, openings and pasted
  copies become the block's own curves when you finish. Undo and redo stay in the edit. Saving,
  exporting or printing mid-edit gives the drawing as if you'd finished.
- **Mirror and Pattern take block copies**, and Pattern takes texts and notes picked with the
  geometry too.
- **Esc after Shift+D or Paste** removes the copy instead of leaving it stacked on the original.
  Copies stacked exactly on one another count as overlapping, so Select overlapping finds them.
- **Copying a whole group gives a new group** ("Panel" becomes "Panel 2"). A block copy no
  longer snaps to itself while you move it. The block **Name** fields take spaces as you type.

## Bringing drawings in

- **One way in.** File → Import… takes SVG, PDF, Illustrator, DXF and DWG, with the same scale
  controls for each, as editable geometry or as an underlay to trace.
- **Hatches from DWG and DXF come in right.** Patterns come in at their real size; they came
  in at a size that depended on Drift's drawing scale. Each brings its own pattern, so
  AutoCAD's and your office's patterns come in exactly instead of as diagonal lines. Hatches
  inside blocks come in. Solid fills come in opaque (or as transparent as the file says),
  SOLID shapes such as dimension arrowheads are filled, and gradients take their first colour.
- **Blocks from DWG and DXF come in right.** Mirrored blocks, such as doors swung the other way,
  were turned 180° instead. Blocks stretched in one direction were stretched in both. Parts
  drawn "by block" now take each copy's colour. A dynamic block is named after itself
  instead of `*U12`. A block of the same name already in the drawing is only reused when it's
  the same. External references are named in the import report instead of vanishing.
- **Dropping a file** on the window asks whether to open it as a new drawing or import it into
  the one you have open.
- **Underlays show their text.** A PDF underlay's text is drawn as the outlines of its letters,
  at the right place, size and angle; DXF, DWG and SVG underlays show their text too.
- **PDF and Illustrator files** keep their layer order, and words with ligatures ("first",
  "office") come in whole.
- **Imported plans close properly.** Ends that stop a hair short of another curve join it,
  lines drawn twice become one, lines overlapping along each other are trimmed to meet, and
  hatches in blocks find their edges, so more rooms make areas you can fill.
- **Line weights stay as imported** when you reopen the drawing: a 0.09 mm line stays 0.09 mm.
- A damaged DWG that crashed Drift's DWG reader is refused with a message instead of
  crashing Drift.

## Settings

- **Preferences are simpler:** three pages (General, Drawing aids, Updates & Labs).
- **Rules that change the drawing travel with it.** How closed areas and fills behave (areas
  per layer, fills covering what's beneath, what happens when an edit divides a fill, the gap
  tolerance) moved to Drawing settings and is saved in the file. Older drawings keep the
  values they had on your computer.
- **View switches** live in the View menu and the status bar, and say what they did. Hidden
  dimensions or relations show a chip to bring them back; hidden dimensions come back at
  each start.
- **Relations** can show for what is picked only: View → Relations is Off, Picked only or
  All, Alt+R steps through them, and the choice is kept.

## Output

- **Export the model at 1 : 1** as SVG or PDF (File → Export), with or without dimensions and
  notes.
- **Export DWG.** File → Export → DWG / DXF… writes DWG or DXF for AutoCAD 2018 and later,
  and it comes out as a drawing, not a picture of one: true ellipses and curves, layers with
  their names, true colours, line types and weights, blocks with their fills, solid fills and
  hatches as real hatches (with their patterns, scale and angle), and text in any script.
  DXF R12 stays in the same dialog for laser cutters, CNC and older software. A block placed
  on several layers shows each copy in its own layer's colour, weight and line type.
- **Dashes and weights come in alike from every file.** A dashed line imports as the same
  line type from DXF, DWG, PDF and SVG, and weights keep AutoCAD's values (0.30 mm stays
  0.30 mm). R12 layers whose names differ only in case or punctuation stay apart.
- **Blocks from DWG and DXF keep their layers' colours.** Lines inside a block that sit on a
  layer of their own show that layer's colour, weight and line type, as in AutoCAD; they took
  the colour of the layer the copy was on.
- **DXF R12 opens in AutoCAD.** A drawing with an ellipse or a pen curve made a DXF that
  AutoCAD refused outright; those curves now go out as polylines within 0.01 mm of the curve.
  Accents and symbols in text (é, ½, m²) no longer turn into question marks.
- **Title block None** gives blank paper; the old None is now **Border only**.
- **Sheet views export cropped.** In PDF and SVG, each view on a sheet holds only what shows
  through its window; releasing the clipping mask in Illustrator no longer reveals the whole
  drawing.
- **Several sheet views** can be picked at once (Shift-click, Ctrl-click, a box, or Ctrl+A), and
  views have their own right-click menu with **Delete view…** and **Remove from sheet**.
- **Dimensions** start their extension lines past the geometry they run along, with grips to
  set a start by hand. Radius dimensions on arcs always point at the arc.

## Blender

- **Blender profiles:** blocks drawn in Drift, swept or lathed in Blender, with a live link
  while a profile block is open for editing.

## Safer files

- **Drawings from newer versions** open, and anything this version doesn't understand is kept
  when you save. If saving would lose something, Drift asks first.
- **A session that can't be restored** after a crash is kept as a file, and Drift says where.
- **Damaged or unusual files** to import are refused with a message instead of closing Drift.
- **Saves can't half-write a file.** Every save writes beside the file and swaps it in, and
  keeps the previous version as `<name>.drift.bak`. If a save fails, the file on disk is left as
  it was.
- **Each window keeps its own autosave.** After a crash, the next window offers what every other
  window left open: **Open them**, **Later** or **Delete them**.
- **An error in one command** no longer closes Drift: the edit is undone and Drift says so.
- **A drawing can't get a broken point.** Drift refuses a position that isn't a number and won't
  save one. While a file dialog is open, the drawing waits for it.
- Dialogs take the keyboard while open, and Esc closes them.
- **Smooth deep zoom:** zooming far in no longer slows drawing down.
- The AI server (drift-mcp) now ships with Drift; Preferences shows where it is and copies a
  Claude Desktop config for you.
- **Drift script** reads plain numbers in the drawing's unit, as typing into Drift does
  (inches in a feet-and-inches drawing), and every result says which unit that was.

<!--
PRs since v0.1.0-beta.1.5 (for the release notes' What's Changed):

User-facing
- #116 Radius dimensions on arcs always point at the arc (#115)
- #118 Dimension extension lines start past the geometry they run along; draggable starts
- #119 Model export at 1:1, block base points, blank-paper title block
- #124 Blender profiles: blocks drawn in Drift, swept or lathed in Blender
- #126 Ship drift-mcp with Drift's downloads
- #128 Fills follow their own outlines and the area around their seed (#120, #101)
- #132 F2 renames the picked block or group; fix renaming in the block menu (#130)
- #137 Fills behave like a drawing program's: stacked, drawn with shapes, kept with them
- #138 Shapes drawn as one are recorded as paths, and their fills follow them alone
- #140 Blender live link while a profile block is open for editing; add-on file filter fix
- #144 Simplify Preferences: drawing rules saved in the file, View toggles apart
- #145 One way in for drawings: Import… for every format, drop dialog
- #146 Drags solve from their start; free geometry skips the solver (Fixes #143, #103)
- #149 Solver: one "keep shape" preference ranked below the relations
- #152 Batch 1 hardening: dialogs own the keys, new-drawing rules, one import path, drag budget, fill fixes (Fixes #134, #148, #151)
- #156 Batch 2: print matches the screen, shapes as one object, smooth deep zoom (Fixes #150)
- #160 Batch 3: cheap document copies, design options, groups and blocks (Fixes #159)
- #163 Format fixtures and stability policy; importers never panic on bad input
- #164 Selection & move batch: hatch alignment, one move path, pick filters, layer Alt-click (Fixes #153, #154, #155, #158; drift-releases#9, #10)
- #166 Tolerant .drift reader: carry unknown data through, "reader" version (format 42) (Fixes #165)
- #167 Command registry: palette, menus, keys and shortcut docs from one table
- #169 Drift script: say which unit plain numbers were read in
- #172 PDF import: keep the file's layer order, read ligatures
- #173 Trim and Extend against picked curves; trim by a shape (script + MCP)
- #174 DXF export opens in AutoCAD
- #175 DXF/DWG import: blocks come in as AutoCAD shows them
- #176 Walls W1: wall runs, generated faces, joins from geometry
- #177 #178 DXF/DWG import: hatches come in as AutoCAD draws them
- #179 Tool rail: families with flyouts, a Build section, one order with the menus
- #180 Walls W2: relations on wall faces
- #181 Walls W3: doors and windows hosted in walls
- #189 Walls W1.5: Walls from lines
- #190 DWG and DXF R2018 export
- #196 One pick for the select tool; hover skips locked layers
- #197 Drag speed: index, fills, items and copy hover
- #199 CAD styles: block copies, R12 names, dashes and weights, block layers
- #209 Closing relations, partial Fix, snap markers (Fixes #204, #203, #200; format 43)
- #210 Fills: one rule for shapes, labels and Join corners; a trimmed ring keeps a cut ring (Fixes #201, #202)
- #211 Arc order, rail tooltips, view right-click menu (Fixes #206, #207, #208)
- #212 PDF underlays show their text; DXF/DWG/SVG underlay text too (Fixes #205)
- #220 Safer files: atomic saves, picker guard, no NaN, errors caught, a session per window, drift.log (Fixes #214–#219)
- #225 Box on one closed curve, trim wording, Edit fill (Fixes #221–#223)
- #229 Big drawings: faster frames and edits
- #233 Edit speed on big drawings
- #246 Snapping, group copies, offsets, sheet views, macOS opening (Fixes #232, #227, #235, #228)
- #252 Walls: faces follow a move; copies keep floors and mirror truly (Fixes #249, #250, #248)
- #254 Drag big drawings part by part
- #256 Keep imported line weights on reopen (Fixes #255)
- #268 Join imported ends onto curves, merge curves drawn twice (Fixes #184)
- #273 Walls: a room whose corner touches the outer loop stays a hole
- #274 Move to layer, Tab chains, groups, Zoom to selection, Views list (Fixes #266, #267, #261, #262, #263)
- #275 Fillet and chamfer keep what was measured to the corner (Fixes #238; format 44)
- #288 DWG import turns a crash in the reader into an error (Fixes #287)
- #309 Expressions: a bare number added to a length follows the drawing unit (Fixes #241)
- #310 Mirror mirrors block copies; Esc after Shift+D or Paste removes the copy; stacked copies overlap (Fixes #260)
- #315 Offsets as objects (Fixes #247)
- #316 Keep tools inside a block or group being edited (Fixes #265, #298, #299)
- #323 Block edits keep what they make, undo into edit mode, save and print finished (Fixes #318, #319, #322)
- #324 Fillet and Chamfer on several corners; typed distance in a mouse drag (Fixes #293, drift-releases#25)
- #325 Layer first in the Inspector, smooth sheet fills, Pattern takes block copies (Fixes #300, #301, #311, #320)
- #328 Import: block hatch edges, corners onto curves, overlapping strokes trimmed (Fixes #270, #271, #269)
- #329 Drag: an unfinished step isn't kept; a failing step is tried smaller (Fixes #281)
- #330 Export: each sheet view cropped to its window in PDF and SVG (Fixes #258)
- #331 Drag: a move carries the curve its dragged points are held on (Fixes #283)
- #332 Solver: fold steps let a stalled curve move (#282)
- #334 Relations: the active (last-picked) element stays, the others conform (Fixes #333)
- #335 Solver: a row that holds with no gradient left is left out of the step (#277)
- #339 Block name spaces, notice levels, Pattern takes texts and notes, centres only with their curve (Fixes #336, #312, #327, #259)
- #340 Drag: an arc crushed or closed by a step counts as turned (Refs #280)
- #341 Big drawings: Group, undo frames, area moves and the Inspector's offers stay quick (#317, #286, #321)
- #356 Big drawings: fill meshes, moved fills, sketch items and the Inspector keep up with a move; combs up to 50 Béziers (Refs #253)
- #360 Refuse an edit whose solve leaves geometry broken (Fixes #342)
- #361 A drag that can't land keeps the radii and lines it doesn't move (Fixes #278)

Internal / not for the notes
- #121 #122 packaging (Inno Setup 7, test build versions)
- #123 #125 #127 #141 #157 #162 website and licence pages
- #131 #161 dependency advisories
- #136 fill close-out tests; #139 #142 solver and region determinism tests
- #168 #230 #234 #236 design and plan documents; #170 guide pass; #171 smoke suite
- #213 cull and module split; #251 #257 #292 #302 #304 #308 core refactors R1–R3
- #226 GPU gate for UI tests; #276 green baseline and perf budgets
- #237 #272 CI and website workflow
- #355 guide refresh for Beta 1.6; #357 drift-solver rustdoc and drag pins re-traced (no user-visible change)
-->
