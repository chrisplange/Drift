# Panels

Drift has five panels. They start docked on the right of the window: the **Inspector**
on top, and the other four as tabs under it, so a list and what is picked in it are both
in sight. A window too short for both shows the Inspector as a tab like the rest.

- Click a tab's icon to bring that panel to the front.
- Drag the line between the Inspector and the tabs to share the height differently;
  double-click it to reset. Click the Inspector's header to fold it away and give the tabs
  the height; click it again, or choose it in **View → Panels**, to open it.
- **Keep above the tabs**, in a docked panel's **⋯** menu, keeps that panel over its dock's
  tabs in place of the one kept there; untick it and the dock is tabs only.
- Drag a tab along its tab bar to reorder the tabs: the tab follows the pointer and the
  others make room.
- Drag a tab out of its bar and it follows the pointer:
  - onto another dock's tabs to dock it there (a bar shows where it will go);
  - onto the top or bottom of a floating panel to stack it there, in the same window
    (a bar along that edge shows which);
  - onto the canvas to float it on its own.
- A floating panel on its own moves by its header. Dragged over a dock, the dock lights up
  to take it; over the top or bottom of another floating panel, it stacks there.
- In a stack, drag a panel's header to pull it out, the dotted strip along the top to move
  the whole stack, and the line between two panels to share the height differently.
- Right-click a tab, or use the **⋯** menu, to dock, float or close it.
- **»** collapses the dock to a strip of icons. A narrow window collapses both docks.
- **View → Panels** shows or hides each panel, **Hide all panels** (Ctrl+\) clears them all
  away, and **Reset panel layout** puts them back.

The layout is remembered between sessions.

## Inspector

What's picked, and what you can do with it. Its contents depend on the selection. For
anything on a layer (curves, shapes, fills and hatches, block copies, walls, offsets and
texts) the first row, under its name, is **Layer**: pick another layer to move all of it
there in one step. Picked things on different layers show **Mixed**. Dimensions and notes
have no layer, and an opening follows its wall.

| Picked | The Inspector shows |
|---|---|
| Nothing | A summary: the numbers of curves, relations and layers. |
| One curve or point | Its **Geometry** as fields: a line's **Length**, **Angle**, **Start** and **End**; a circle's or arc's **Radius**, **Diameter** and **Center**; a point's **Position**, and where two curves meet at it, the **Joint** ([how smoothly they do](tools.md#how-smoothly-curves-meet)). Typing a size sets the dimension that drives it, or adds one (shown as **dim**). Typing a position or angle moves the geometry as far as its relations allow. Fields apply when you press Enter or Tab, or click elsewhere; Esc puts the old value back. |
| Curves | **Appearance** (**Geometry** / **Construction** / **Centre line**, **Colour**, **Weight**, **Line type**, each "By layer" unless set; **Line type → None** for no stroke), a **Fill** section when whole filled shapes are among them, **Arrange**, **Add relation** and **Add dimension** buttons for what fits, **Pin measurement**, **Array** (block copies picked with them are arrayed too), the **Relations & dimensions** on the selection (each with **×**; **Clear relations** and **Clear dimensions**), and **Delete selection**. |
| Circles | **Add centre mark** (or **Add N centre marks**). |
| A dimension | **Driven (reference)**, its **Text** (**Prefix**, **Suffix**, chips, **Over line**, **Under line**, **Show instead**, **Tolerance**), and **Show** (**On the canvas**, **On sheets, in print and export**, and **In views** once the drawing has views), and **Drafting style** (its own settings over the drawing's). **Reset extension lines** appears once they've been dragged. |
| A note or mark | Its text or label, leader, sheet and direction, and **Show**. |
| A filled shape (its fill, or its whole outline) | One object: **Stroke** (**Line** or **None**; **Colour**, **Weight**, **Line type**), **Fill** (**None**, **Solid** or **Hatch**, and the style; a hatch's **Pattern alignment**: origin, angle, **Align to edge…**, **Reset**), **Arrange**, **Area** and **Perimeter**, and **Delete**. See [Fills and hatches](../tutorials/06-fills-and-hatches.md#4-edit-a-fill). |
| An area fill or hatch | Under its title, why it isn't a shape ("Not a shape: …"), with **Join corners** when touching corners are the reason. Its **Style** (a hatch's with **Pattern alignment**), **Arrange**, **Area**, **Perimeter** and **Centroid**, and **Delete**. A fill left covering several areas offers **Fit to its seed's area**, **Split into N** and **Keep whole**. |
| A text | Its words, **Height**, **Angle**, **Font**, **Align**, **Spacing** and **Wrap**, and **Convert to curves**. |
| Several things, with text or annotations among them | How many of each ("4 lines · 1 dimension · 1 note · 1 text"), and **Show** for the dimensions and annotations, and **Array**. Delete, Move, Rotate, Mirror, Array and Copy act on all of it. |
| A block copy | Laid out as a group: the block's **Name**, its **Definition** (another block to put in its place, and how many copies), **Edit in place**, **Explode** and **Explode to group**; for a dining table with chairs along its sides, **End chairs** (a box for each end); then **Blender profile**, **Placement**, **Array**, **Set base point**, **Select all copies**, **Save block as…**, **Replace from file…** and **Delete**. **Blender profile** writes the block to the drawing's profiles file on save (see [Profiles in Blender](../tutorials/13-profiles-in-blender.md)). |
| A group | Its **Name**, **Members**, **Edit in place**, **Ungroup** and **Make block** (a block named after it, with its fills). A group is one thing; a block is a thing you reuse (see [Groups and blocks](../tutorials/07-blocks.md#groups-and-blocks)). |
| A wall | **Wall**: **Thickness** (a value or expression, with presets), **Height** (its own; empty for the drawing's), **Justify**, **Fill** (with its style). **Joins**: **Joins walls it crosses**, **Joins at its start** and **Joins at its end**, **Join** (two walls) and **Unjoin**. For one wall, **Segments** with each length and **Split after**, then **Show thickness** and **Explode**. See [Walls](../tutorials/14-walls.md). |
| A door or window | Titled by its family and type, in its wall. **Opening**: **Offset** and **Width** (typed), **Leaf**, **Height**, **Sill** (typed), **Head**, **Opens**; **Flip hinge**, **Flip side**, **Centre** and **Delete** (the wall closes up). Then **Size set**. See [Doors and windows](../tutorials/15-openings.md). |
| An offset | **Offset**: **Distance** (a value or expression) and **Follows** (how many curves and pieces). **Show distance**, and **Detach** (plain curves that no longer follow the source). |
| A sweep (trim) | **Sweep**: **Profile**, its **Type**, the **Width** and **Thickness** of square stock, **Edit profile**, **Reveal** (a value or expression), **Miters**, **Cap at its start** and **Cap at its end**. **Other side**, **Flip profile**, and **Detach** (plain curves that no longer follow the path or the profile). See [Trim](../tutorials/17-trim.md). |
| A closed area (with area picking on) | **Area**, **Perimeter**, **Centroid** and **Holes**, and **Fill** / **Hatch** buttons. |

With the **Fill / hatch** tool active, the **Inspector** shows the style for **New fills**
instead.

While a block is being edited, **Editing block**, **Finish editing** and **Set base point** sit
at the top. While a group is being edited, its section reads **Editing group**, with
**Finish editing**.

After **Walls from lines**, the top of the **Inspector** reports what it did ("Made N walls
from M lines"), lists the lines it skipped or kept with a **Pick** button for each, and
sets **Lines used** (removed, kept, or moved to a hidden layer).

## Parameters

What drives the sketch. (The drawing's units and drafting style are in **File → Drawing
settings…**.)

- **Variables:** name, expression, kind and slider for each; a row to add one. See
  [Parameters](../tutorials/03-parameters.md).
- **Options:** saved states of the drawing, kept in the file: **Values only** or **Whole
  sketch**. The dot applies one, the eye shows it as a ghost, **Update** stores the drawing
  as it is now, double-click renames, **×** deletes. **Save current** adds one.
- **Pinned measurements:** live values, with **Unpin**.
- **Hatch patterns:** patterns imported into the drawing, and **Import .pat…**.

## Layers

Ctrl+L shows or hides it.

![The Layers panel: Walls is current (filled dot); the Survey layer's magnet is off, so it isn't snapped to](../images/layers.png)

- Each layer is a row: a dot, its **stroke** and **fill** swatches, its name, its line
  (weight and type), and print, snap, show and lock switches. In a narrow panel the names
  keep their room: the line cell drops its weight figure, then the print switch, then the
  snap switch go while every layer has them on (a layer with one off brings it back on
  every row), and a row's right-click menu always has **Printed and exported** and **Snap
  to this layer**. The filled dot and
  highlighted row mark the **current layer**, where new geometry goes. Click anywhere on a
  row to make that layer current; double-click the name to rename it. Hover the name for
  how many curves are on the layer.
- Click a swatch to pick its colour: **Ink** (white on the dark canvas, black on the light
  one, and black on paper and in print), the drawing's colours, recent ones, a palette, a
  hex value, or **More…** for any colour. Each colour is offered once (a palette colour
  stays in the palette). A fill swatch with a small link follows the
  stroke (**Match stroke**) until you give it a colour of its own; it colours the fills and
  hatches on the layer.
- Click the line cell (a sample of the line, and its weight when there is room) to pick a **weight** or **line
  type**. The printer switch sets whether the layer is printed and exported.
- **Ctrl-click** rows to pick several (Shift-click picks a run of them); a colour, weight,
  line type or print setting picked on one of them goes to all of them, in one undo step,
  even when that row already had it. A plain click lets them go, and so does filtering
  them out of sight.
- The **Filter layers** field narrows the list ("3 of 40"; × or Esc clears it). A small
  square on a row means some of the selection (curves, block
  copies, texts or fills) is on that layer. When you pick an object, the panel scrolls to
  its layer and outlines that row; **Edit → Preferences… → Layers** can instead make the
  picked object's layer current, or do nothing (see
  [Preferences](preferences.md#when-i-select-an-object)). **Make its layer current**, in
  the canvas's right-click menu and the command palette, makes it current once.
- The list reads top down as the layers stack: the top layer draws over the ones below it,
  on the canvas and in output. Drag a row up or down to change the order; a line shows
  where it will go. New layers start at the top, and layer **0** starts at the bottom.
- The magnet switch turns snapping to a layer's geometry off or on. With it off, the
  pointer doesn't snap to that layer (or to block copies on it), but you can still pick
  and edit its geometry. Use it for busy reference layers you're drawing over.
- **Alt-click** a switch to set every other layer, as in Illustrator, and Alt-click it
  again to put them back as they were. Each Alt-click is one undo step:
  - the eye shows this layer alone (and makes it current); **End isolate** also puts the
    others back;
  - the lock locks every other layer and leaves this one unlocked (and current), so you
    can draw on it without touching the rest;
  - the magnet makes this the only layer the pointer snaps to.
- Right-click a row to make it current, rename it, isolate it, select its curves, move the
  selection there, show all layers, or delete it (its geometry moves to the drawing's first
  layer).
- **New layer** adds a layer, makes it current and lets you type its name.
- A new drawing starts with one layer, **Layer 1**. The drawing's first layer can't be
  deleted. Layer **0** is something DWG and DXF files need: a drawing has one only when an
  imported file drew on it or the drawing was made before Drift stopped adding it (there
  it is the first layer, and keeps its name), and every DWG and DXF export has one, empty
  when the drawing has none.

Hidden layers aren't drawn, picked or snapped to, but their geometry still solves. That
goes for the end and centre points of their curves too, even when the points themselves
are on a shown layer (as imported drawings often leave them); a point a curve on a shown
layer also uses stays. A
closed area is picked only when its whole outline can be seen: one outlined (even in part)
by curves on a hidden layer isn't, though fills keep their areas. Locked
layers are drawn and can be snapped to and dimensioned against, but not picked; the solver
holds their geometry still. A hatch or area whose outline is on a locked layer can't be
moved, turned or scaled either: Drift says the layer is locked.

The **Underlays** section, below the layers, lists the drawing's underlays. See
[Underlays and DXF import](../tutorials/11-underlays-and-dxf.md).

Geometry takes its colour, weight and line type from its layer unless you set them on the
geometry itself (in the **Inspector**, or the top bar's **Stroke** menus).

## Sheets

Click the **Sheets** or **Views** heading to fold that list and leave the height to the other.

- **Sheets:** the drawing's sheets, by number and name, in print order (click one to show
  it, drag one to reorder, right-click to duplicate, move, group, export, print or delete it), and **New sheet**.
  **Shift**- or **Ctrl**-click picks several, to set up, renumber or group together from their
  right-click menu, and the filter narrows the list. Sheets in a group are under its name: click the name to fold them, and drag a sheet under
  another name to put it there.
  The views on a sheet are listed under it, with their scale: click one to pick it on the
  sheet, and the chevron at the sheet's left to show or hide them. To move a view to
  another sheet, drag it onto that sheet's row, or right-click it for **Move to sheet**; it
  keeps its spot on the paper, and the sheet dimensions placed on it go along, with the
  notes that point only into it (a note that also points elsewhere stays). Dragging a view
  from the **Views** list onto a sheet's row places it there.
- **Views:** every view in the drawing and the sheets it's on, and **Add view** (drag its crop in
  the model; it joins this list, to drag onto a sheet). Drag one onto the sheet, or use **Place on** (it names the open sheet),
  **Zoom to view** or **Delete view** on its right-click menu; double-click one to zoom to
  it. A view on no sheet yet has
  **Name** and **Scale** here; once it's placed, its settings are in the **Inspector** (pick
  it on the sheet), and in the top bar when its crop is picked in the model.

Exporting and printing are in the **File** menu (**File → Export**, **File → Print…**). To
export or print one sheet, right-click it (in the list or on its tab) for **Export PDF…**,
**Export SVG…** or **Print…**: just that sheet, still numbered as in the set.

Clicking in the Sheets panel (a sheet in the list, **New sheet**) keeps the panel in front;
a view or the paper picked on the sheet brings the **Inspector** forward.

A view has one list of actions, in the same order wherever you open it (under its sheet,
in the Views list, in the Inspector's **⋯** menu, or right-clicking it on a sheet or in the
model), less what doesn't apply there: **Place on** the open sheet, **Fit scale to frame**,
**Fit frame to drawing**, **Fill drawing area**, **Turn 90°** either way, **Zoom to view**, **Duplicate view** (with
or without its notes and dimensions), **Duplicate with contents**, **Move to sheet**, then
**Remove from sheet** and **Delete view**. The Views list has a filter and a **Not placed**
switch; several views picked there (Shift/Ctrl-click) are dragged onto a sheet together, or
placed from their menu (**Place N views on**, **New sheet for each view**, **Delete views**).
An item ending in **…** asks first: deleting a view that's on a sheet, or
a sheet with views on it, opens one small dialog (Esc or **Cancel** keeps it). Undo brings
either back.

With bare paper picked on the sheet, the **Inspector** has a line on how the sheet is set up
("A3 landscape · Color"), **Sheet setup…** and **Delete sheet**. **Sheet setup…** (also when
you right-click the sheet, its tab or its bare paper) opens its number, name, status, paper,
plot style, title block (or the **Master** it shares with other sheets) and revisions, and
**In sheet index**: whether the drawing's sheet
indexes, revision lists and view lists include it. Pick a view there and the
**Inspector** shows its settings in two parts: **View** (its name, scale, what it shows, its
layers and crop, shared by every sheet it's on) and **On this sheet** (which view it
shows, a crop and scale of its own, title, border, position, alignment). Its actions (**Fit scale to frame**, **Fit frame
to drawing**, **Fill drawing area**, **Move to sheet**,
**Remove from sheet**, **Delete view…**) are in the **⋯** menu by its name. See
[Sheets and output](../tutorials/10-sheets-and-output.md).

## Blocks

The search field and the library's category stay at the top while the blocks scroll:

- A search field, over the whole library, your library folders and the drawing's own blocks.
- **⋯** beside it:
  - **Insert from file…**: a `.drift`, DWG or DXF file as a block.
  - **Library folders…** opens **Preferences → Blocks** (desktop only).
  - **Add all** adds every library block shown, in every size, without placing them.
  - **Thumbnails**: **Small** (a list), **Medium** or **Large**.
- The library's category (**Doors**, **Windows**, **Kitchen**, **Bath**, **Furniture**,
  **Lighting**, **Laundry and utility**, or all of them). Your library folders and their
  categories are on the same menu: pick one to see only that.

Under them:

- **New block** (a name and **Make**), when something is picked. **Make** then asks for
  the base point: click a snap point, or press Enter for the middle.
- The library's blocks, a tile for each. Click a tile to add the block (once) and place
  copies; a block already in the drawing is outlined. A block that comes in several sizes
  says which it places: click the size for the others. The tile keeps the size you pick.
- Each **library folder** (desktop only): its files as tiles, by category (the folders inside it), with
  **Refresh** and a note of any file left out. Click a tile to place the block.

A block's name, base point, **Blender profile** mark, **Select all copies**, **Save block as…** and **Replace from file…** are in the
**Inspector**, with a copy of it picked.

See [Blocks](../tutorials/07-blocks.md).
