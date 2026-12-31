# Preferences

Open **Edit → Preferences…** (Ctrl+,). Preferences are how Drift works on this computer:
they are remembered between sessions and are the same for every drawing.

Two other kinds of setting live elsewhere:

- **What the canvas shows** (grid, origin axes, dimensions, relations, thin lines, status
  colours and so on) is switched in the **View** menu and the status bar; see
  [View switches](#view-switches) below.
- **What a drawing is** (its units, how its closed areas and fills behave, its drafting
  style) is saved with it, in **File → Drawing settings…**; see
  [Drawing settings](#drawing-settings) below. So the same file fills, picks and prints the
  same on every computer.

The window's pages are listed down its left side:

| Page | Holds |
|---|---|
| **General** | [Appearance](#appearance), [Crosshair](#crosshair), [Blocks panel](#blocks-panel) and [Mouse and trackpad](#mouse-and-trackpad). |
| **Drawing aids** | [While drawing](#while-drawing) and [Picked geometry](#picked-geometry). |
| **Layers** | [When I select an object](#when-i-select-an-object). |
| **Blocks** | [Library folders](#library-folders) and the built-in library (desktop only). |
| **Experimental** | [3D models](#3d-models): still taking shape. |
| **Updates & Labs** | [Updates](#updates) and [Labs](#labs) (desktop only). |

## Appearance

The light or dark theme, or follow the system. (Also **View → Appearance**.)

**Sheet paper** is **White**, as sheets print, or **Match theme**, which shows them on dark paper
while the app is dark. It changes only what you see: prints and exports are the same.

## Crosshair

While a drawing or editing tool is over the canvas, Drift draws its own crosshair in place
of the system cursor (whose size and weight can't be set).

| Setting | What it does |
|---|---|
| **Size** | How far each arm reaches from the centre, from 6 to 200 pt. |
| **Full screen** | Lines across the whole canvas, as in AutoCAD (**Size** is then unused). |
| **Weight** | The lines' thickness, from 0.5 to 3 pt. |

## Blocks panel

**Thumbnails** are **Small** (a list, as they start), **Medium** or **Large**. Also in the
**Blocks** panel's **⋯** menu.

## Mouse and trackpad

**Scrolling**: **Automatic** (a mouse wheel zooms, two fingers on a trackpad pan, a pinch
zooms), **Zoom** (scrolling always zooms) or **Pan** (scrolling always pans; Ctrl+scroll
zooms). The middle mouse button drags the view either way.

**Shift+right-click sets the coordinate base** (on): with the Select tool, it makes X and Y
follow the straight line, wall or block copy there, and on empty canvas goes back to global coordinates.
Off, it opens the menu, as a right-click does. Shift+B sets it to what is picked either way.

## While drawing

| Setting | What it does |
|---|---|
| **Add relations automatically while drawing** | Horizontal, vertical, coincident, tangent and so on, as you snap. Also the **Auto relations** switch in the status bar (Shift+Alt+R). |
| **Angle snap** | Off, 1°, 5°, 15° or 45°: lines are drawn at those steps (Alt places freely). Also the status bar. |
| **Snap kinds** | Not here: which kinds of snap target are on (Points, Midpoint, Grid and so on) is set with the snap pie (Shift+S) or the status bar's **Snap kinds** button, which is lit while a kind is off (Grid has its own switch, **Snap to grid**); its tooltip names the kinds turned off. Its menu turns each kind on and off and has **Snap to every kind**. Kept for every drawing and across restarts. |
| **Round sizes when scaling with dimensions (Alt)** | With a transform handle and Alt, the width and height step through round sizes. Off: any size. |

## Picked geometry

| Setting | What it does |
|---|---|
| **Click picks** | **Single curve** (as it starts): a click takes the curve under the pointer. **Whole chain**: it takes that curve and all it is joined to end to end, and so do the highlight, a drag and a right-click; Tab or a double-click takes the one curve (to stretch a shape by a side, to add a relation to that side only, or for its temporary dimensions). Walls pick by segment either way. The **Curve \| Chain** switch on the top bar and Shift+Alt+C set the same thing. See [Chains with Tab](../tutorials/04-editing.md#chains-with-tab). |
| **Show temporary dimensions on the picked geometry** | Revit-style temporary dimensions when one line, circle, arc, wall or opening is picked. See [Temporary dimensions](../tutorials/05-temporary-dimensions.md). |
| **Temporary dimensions measure walls from** | **Faces** (the clear distance, as they start) or **Centerlines**; and openings from **Their middle** (as they start) or **Their jambs**. A click on the square at an end steps that one. |

## When I select an object

What picking an object does in the **Layers** panel:

| Choice | What it does |
|---|---|
| **Do nothing** | The panel only marks the layers the selection is on (a small square on each row). |
| **Show its layer in the Layers panel** (the default) | The panel scrolls to the picked object's layer and outlines its row. The current layer stays. |
| **Make its layer current** | The picked object's layer becomes the current layer, so what you draw next goes on it, and the panel shows it. This isn't an undo step and doesn't count as a change to save. A locked or hidden layer is shown but never made current. |

With several objects picked, the one picked last decides; after a box pick on several
layers, nothing changes. **Make its layer current**, in the canvas's right-click menu and
the command palette, does it for one pick whatever is chosen here (as an undo step, as a
click on the layer's row is).

## Library folders

Desktop only. The **Blocks** panel lists every `.drift`, DWG and DXF drawing in these folders
as a block to place; the folders inside them are its categories. **Add folder…** adds one,
and **Remove** takes it off the list (its files stay). See
[Library folders](../tutorials/07-blocks.md#library-folders).

**Show it in the Blocks panel** (on) shows Drift's built-in library there too. **Export
library…** writes that library into a folder as drawings you can edit. It never writes over a
file that has changed.

## Blender

Desktop only, on the **General** page. The Blender that **File → Export → Open in Blender** starts: the
newest one Drift finds (5.0 or later), or one you choose with **Browse…** (on a Mac, the Blender app).
One whose files don't say which version it is, as a snap's don't, is started only if there is no other.
**Clear** goes back to the one found. If that Blender hasn't Drift's add-on, it asks whether to install
it, from Drift itself; an older one installed so is updated. See
[Plans in Blender](../tutorials/16-plans-in-blender.md#in-one-click).

## Updates

**Check for updates when Drift starts**, **Check now**, and a skipped version to offer
again. See [Getting started](../getting-started.md).

## 3D models

On the **Experimental** page. **Draw views from 3D models** lets **File → Import…** draw the views of an OBJ
or STL file, and Drift draw the sections and elevations of
[the model that comes back from Blender](../tutorials/16-plans-in-blender.md#back-in-drift-sections-and-elevations).
With it on:

| Setting | What it does |
|---|---|
| **Update the views from Blender by itself** | Off (the default): when that model or a section or elevation mark changes, a notice offers to draw the views again. On: they are drawn without asking, unless a dimension or a note on them would be lost, or you have just undone something (desktop only). |
| **Layout** | Whether imported views are set out in third angle or in first. |

## Labs

Features still taking shape, which may change between versions.

**Let AI assistants edit the open drawing** turns on the live link (desktop only). Claude,
or another assistant connected through `drift-mcp`, then works on the drawing in front in this
window, and you see each change as it is made. It is off until you turn it on. See
[Drawing with AI assistants](../ai/assistants.md).

**Image tracing** sets what **Trace…** on a placed picture does. *On this computer* (the
default): Drift traces it, and nothing leaves the computer unless you press **Ask the
assistant** in the Trace panel. *Through the AI link*: Drift traces it and asks a connected
assistant to tidy the trace, or to draw a photo's lines; the picture leaves your computer.
*Ask each time*: you choose when you press Trace….

**Server** shows where the installed `drift-mcp` is. **Copy Claude Desktop config** copies
the entry to paste into Claude Desktop's `claude_desktop_config.json`, with `--root` set to
your Documents folder.

## View switches

These are in the **View** menu (and most in the status bar), not in Preferences. Each one
says in the status bar what it just did.

| Switch | Keys | Kept for the next start? |
|---|---|---|
| **Grid** | Ctrl+' | Yes |
| **Origin axes** | | Yes |
| **Snap to grid** | Shift+G | Yes |
| **Thin lines** (every line one pixel wide; never changes the output) | Shift+Alt+W | Yes |
| **Sketch status colors** (off: each curve's own or its layer's color) | Shift+C | Yes |
| **Always show end points** (off: only on hovered or picked curves; an arc's or circle's centre shows only while it is hovered or picked, and while the pointer moves in from it to the centre) | Shift+Alt+V | Yes |
| **Dimensions and notes** | Alt+D | No: shown again at each start |
| **Hidden things (faded)** | Alt+H | Yes |
| **Relations** (**Off**, **Picked only**: the relations of what is picked, on everything each one holds, or **All**) | Alt+R steps through them | Yes |
| **Curvature combs** (on picked pen curves and ellipses, and arcs and circles picked with them, while 50 or fewer are picked, with a tag, G0 to G3, where two curves meet; the switch and **Comb scale** are also in the Inspector with such a curve picked, and on the Pen tool's bar) | | Yes, with Comb scale |
| **View crops** | Shift+Alt+B | Yes |
| **Sheet guides** (the guide lines of title block masters, on sheets) | | Yes |
| **Wall centrelines** (every wall's centreline, not only a picked or hovered wall's; command palette) | | Yes |
| **Free directions** (Parameters) | | No: hidden again at each start |
| **Option ghosts** (each option's eye, Parameters) | | No: hidden again at each start |

While dimensions or relations are hidden, the status bar shows **Dims & notes off · Show**
or **Relations off · Show**; click it to show them again. While some dimensions or notes
are hidden one by one, it shows **3 hidden annotations** (or **Showing 3 hidden** while
they are shown faded); click it to switch.

Also in the menus:

- **View → Panels → Reset panel layout** puts every panel back in the right dock.
- **File → Show the start panel** brings the start panel back over an empty, unsaved
  sketch.
- **Help → About Drift** shows how much memory Drift is using. Drift warns at 3 GB and
  closes itself at 8 GB, so a fault can't exhaust the computer; the sketch is restored
  next time.

## Drawing settings

**File → Drawing settings…** (also in the command palette) holds what is saved in the open
drawing rather than as a preference. Its pages are down the left: **Project** and **Sheets**
(title block masters, revisions, keynotes); **Units**, **Drafting**, **Areas and fills** and **Walls**;
and **Styles** (named styles and view templates). Point at a section's heading (the **ⓘ** at
its right) for what it is.

- **Title block masters:** the title blocks sheets share, each with its **Style** or template and
  its **Vertical** and **Horizontal guides** (places from the paper's left and bottom edges, with
  commas between). See
  [Share a title block between sheets](../tutorials/10-sheets-and-output.md#share-a-title-block-between-sheets).
- **Project:** the **Name**, **Number**, **Client**, **Address** and **Company** every
  sheet's title block shares, its **Logo**, and the **Title block fields** (**Mechanical** or
  **Architectural**). See [The project](../tutorials/10-sheets-and-output.md#the-project).
- **Units:** **Metric** or **Imperial**, the **Format**, **Decimals** or the fraction to
  **Round to**, and **Angles** decimals. See [Units and length formats](units.md).
- **Closed areas and fills:** see [below](#closed-areas-and-fills).
- **Walls and openings:** the **Wall height** of walls without a height of their own (a length or an
  expression of variables; empty when it isn't said), and the **Size set** doors and windows come
  from. See [How high walls are](../tutorials/14-walls.md#how-high-walls-are).
- **Drafting:** **ISO 129**, **ASME Y14.5** or **Architectural** (ticks and smaller text,
  2.5 mm or 3/32" by the drawing's units; a new drawing in feet and inches starts on it),
  then **Annotation scale** (the scale the
  model's dimensions and notes are laid out for, from the shared scale menu or typed), text height, **Arrows**, **Arrow size**, **Marks** (section
  and elevation marks: **Teardrop ring**, **Solid teardrop** or **Ring with caption**),
  **Ext. gap**, **Ext. past**, **Ext. lines**, **Ext. length**, **Dim. lines**, **Value**,
  **Fill background**, **Reference** (dimensions that only measure in brackets or not), **Zeros**, **Dual units**, **Colour** and the
  drawing's **Font**. A picked dimension or annotation can override these (all but the
  scale and the marks) for itself; see [The drafting style](../tutorials/09-annotation.md#the-drafting-style).

### Closed areas and fills

| Setting | What it does |
|---|---|
| **Find closed areas on each layer separately** | An area is closed only by curves on one layer, so furniture or notes on other layers don't cut it up. An outline must then be all on one layer. |
| **Pick an area only where it is filled or hatched** | On (the default): clicking inside an empty outline picks nothing, so a box selection can start there. Off: it picks the area, to measure it. |
| **Fills cover what is beneath them** | On (the default): each solid fill or hatch is drawn over everything below it, with its outline on top, as a drawing program stacks shapes; fills higher in the order (**Arrange**, higher layers) cover lower ones and their outlines. Printing, PDF and SVG follow the same order. Off: every fill is drawn under every curve, on screen and on paper. |
| **When an edit divides a filled area** | What happens when an edit cuts a filled area's outline so that it bounds several areas (a side split where a line crosses it, a fillet that makes a junction). **Keep whole and flag** (the default): the fill or hatch keeps covering the whole area and is marked *Covers 2 areas*; pick it to fit it to one area, split it into one per area, or keep it whole. **Follow where it was first clicked**: it takes the area where it was first clicked, and a notice says so. A curve merely drawn across a fill never changes it: the fill keeps its whole area, marked *Covers 2 areas*, whichever is chosen. |

On **Areas and fills**, **Gaps up to**: Check sketch takes ends closer than this to be meant
to meet. It is the same setting as in the **Check sketch** window.

Changing one is an undo step (dragging or typing a value is one step).
**Use these rules for new drawings** (there when they differ) makes the open drawing's rules and gap
tolerance the ones new drawings start with on this computer: File → New, a file opened as
a new drawing, and a new drawing an assistant starts. A drawing saved before these were kept
in the file (file version 38 or older) opens with the ones new drawings start with, which
at first are the values you had set in Preferences. The status bar says so as it opens;
save it to keep them in the file.

The tool bars' **Fill** switch (fill closed shapes as they are drawn), the **Wall** tool's
thickness, justification and fill, and **Walls from lines**' **Lines used** are remembered as
you last left them.
