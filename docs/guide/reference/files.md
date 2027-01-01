# Files and compatibility

## The `.drift` file

A Drift sketch is a `.drift` file: plain UTF-8 JSON, one entity per line, in a stable
order. So:

- It diffs cleanly in git, and a merge conflict is readable.
- Numbers are written so that saving and opening gives back exactly the same values.
- Dimension expressions are kept as you typed them (`width / 2`), alongside their values.
- Solved positions are stored, so a file opens without re-solving.

Everything the drawing needs travels inside the file: layers, views, sheets, blocks, fills,
walls with their doors and windows, offsets, sweeps, imported hatch patterns, underlays (with their
text), title-block logos, and the fonts the drawing uses
(where the font's licence allows embedding, and under 12 MB). A font that can't be kept is
used from the computer it's on, and Drift says so. The drawing's options (see
[Options](../tutorials/03-parameters.md#4-save-options)) are saved in it too.

## Versions

The file records a format `version` (this build writes 44) and a `reader`: the oldest
version of Drift that can read it. Drift opens a file when its `reader` (in a file from
before version 42, its `version`) isn't above its own version. Otherwise it says the file is
newer than it supports and leaves it untouched.

From version 42 on, most new features don't raise `reader`, so a file from a newer Drift
usually opens. A new kind of relation does: versions 43 and 44 raised it, so a version 42
build can't open a 43 or 44 file. What this build doesn't know is kept, and written back when you save. If an edit
means some of it would be lost (you deleted the thing it belonged to, say), saving first
asks **Save NAME?** with **Cancel** or **Save anyway**. To keep the original as it was, use
**Save As**.

Version 44 added the relations a fillet or chamfer uses to keep what was measured to its
corner and along its sides, and version 43 a Fix on a point's x or y alone; both raised
`reader`. Version 42 added `reader`. Version 41 keeps the drawing's options, whole-sketch ones
included; version 40 added where lines and pictures stack among a layer's fills (see
[What draws over what](../tutorials/06-fills-and-hatches.md#what-draws-over-what)),
version 39 added the drawing's own rules for closed areas and fills (see
[Drawing settings](preferences.md#closed-areas-and-fills)), and version 38 shapes drawn as
one (paths). A file from before version 41 opens with its variants as options of values. A
file from before version 39 opens with the rules new drawings start with. A file from
before version 27, when views came to belong to the drawing and sheets to place them, opens
with each of its sheets' views made a view of its own.

- **Older files always open** in newer builds. They're upgraded as they load.
- **Newer files open** from version 42 on, unless the newer Drift made a breaking change
  (and raised `reader`), as 43 and 44 did: a 42 build refuses a 43 or 44 file, and a 43 build
  a 44 file. Builds before 42 refuse any file newer than their own version, so
  a version 42 file doesn't open in them.

Check your build in **Help → About Drift**.

## Session and autosave

Drift keeps your session (the open sketch, whether or not it's saved) and restores it on the
next start: every ten seconds when something changed, and when you quit. Each window keeps its
own, in the `sessions` folder of Drift's data folder. A new window takes over the most recent
session that a closed window left, and the status line says **Restored … from your last
session**. If a file has been saved since its session was kept (from another computer, say), it
comes back as it is now; changes left unsaved before that open as a drawing of their own,
marked **(recovered)**, and saving it asks where. If the file can't be reached (its drive is
away), the drawing comes back as you left it and the status line says so. It is compared with
the file again when you save it, and at the next start. A window opened for a file
(double-clicked) takes over only that file's session, if one was left with unsaved changes, so
you get those changes rather than the file as last saved; so does one opened from the file
manager while Drift runs. If the file has been saved since, the file opens, and what was left
is offered beside it. If other windows left drawings with unsaved changes (after a crash, say),
or sessions that can't be read, a **Drawings left open** window offers **Open them** (each in a
tab of its own), **Later** (asks again next time) or **Delete them** (asks once to be sure).
One whose file is open, or has been saved since, opens as **(recovered)** too. In a browser,
saving downloads the file, and the drawing is kept in the browser between visits.

To install an update, close your other Drift windows first: the installer can't close them,
so with another window open Drift says so instead of starting it.

Saving writes a new file next to the old one and then swaps it in, so a crash, full disk or
locked file can never leave a half-written drawing; the version it replaced is kept as
`<name>.drift.bak`. Drift won't save a drawing holding a position that isn't a number (it
couldn't be opened again): the status line names the point, to undo or delete.

If something else has changed the file since you opened or last saved it (another computer
through a synced folder, another program, another Drift), saving asks **Save over NAME?**.
**Save As…** keeps both, **Save over it** replaces the other version (kept as
`<name>.drift.bak` until the next save), and **Cancel** saves nothing. A file that was only
copied or touched, with the same contents, is saved as usual (but asked about once after a
restart, when only its time is known).

Drift's log, `drift.log`, is in its data folder beside `crash.log` (**Help → Show logs
folder**). It records opens, saves, imports and failures, with file names only, never what is
in a drawing, and is kept to 1 MB (the one before is `drift.log.1`).

This is a safety net. Save your work to a file as well.

If the last session can't be opened (it was kept by a newer Drift that this one can't read,
or it is damaged), Drift first keeps it as `recovered-<date>-<time>.drift` in its data
folder (`%LOCALAPPDATA%\Drift` on Windows, `~/Library/Application Support/Drift` on macOS)
and says so in a **Last session not restored** window, with **Show the file**. Open that
file with the Drift that saved it. A new drawing is started meanwhile.

When you close Drift, start a new sketch or open another with unsaved changes, Drift asks:
**Save**, **Don't save** or **Cancel**. **Don't save** when quitting also clears the stored
session, so the next start is fresh.

## Opening files

- **File → Open…** (Ctrl+O): a `.drift` file, or a DWG, DXF, SVG, PDF or `.ai` file, which
  opens as a new drawing through the import dialog.
- **File → Open recent**: the last ten.
- Pass a `.drift` file on the command line, or drop it on the window, to open it. Dropping
  a DWG, DXF, SVG, PDF or `.ai` file opens the import dialog, which asks what to bring it in
  as: a new drawing, geometry or an underlay in this one, or (a DWG or DXF) a block. A `.drift`
  file dropped on a drawing can also go in with **Insert as a block**. If several files
  are dropped, only the first is opened. A PNG or JPEG
  picture is placed on the drawing in front by two clicks. A file that can't be read leaves the drawing open
  now as it is.
  See [Dropping a file on the window](../tutorials/11-underlays-and-dxf.md#dropping-a-file-on-the-window).
- On Windows, the installer can make `.drift` files open in Drift. On macOS, Drift opens
  `.drift` files from Finder (double-click, **Open With**, or a drop on its Dock icon). With
  Drift running, the file opens there, in the window used last: in a tab of its own, or in
  place of a new drawing nothing has been done to. While Drift is asking something (whether
  to save, say), or a window to export or to save or insert a block is open, the file waits
  for that to end; on Windows it opens in a new window if that takes more than ten seconds.
- Opening a drawing (or starting a new one) forgets what was picked in the last one, and
  shows the model.

## Imports and exports

| | Format | Notes |
|---|---|---|
| Import | DXF (ASCII), DWG | As geometry or an underlay, at a drawing scale or calibrated: **File → Import…**. DWG files saved in the AutoCAD 2000 to 2018 formats are read, and come in the same way as DXF. A DWG the reader can't
handle gives an error and leaves the drawing as it was. See [Underlays and DXF import](../tutorials/11-underlays-and-dxf.md). Binary DXF isn't read. |
| Import | `.drift`, DWG, DXF as a block | The whole drawing as one block, or a block in it: **File → Insert block from file…**. See [Blocks as files](../tutorials/07-blocks.md#blocks-as-files). |
| Import | OBJ, STL, or a DWG or DXF with 3D faces, as a block | A 3D model has no drawing of its own, so its plan, front and side are drawn from it and offered as blocks (`Name (plan)`, `Name (front)`, `Name (side)`): **File → Insert block from file…**. For a DWG or DXF, **File → Import…** offers them too, to bring in as geometry, an underlay or a new drawing. A model in millimetres unless that makes it tiny, then metres or inches; the status line says its size. ACIS solids (3DSOLID) can't be read: export them as a mesh. |
| Import | OBJ, STL as views on a sheet (experimental) | Turn it on in **Preferences → Experimental**. **File → Import…** asks which views and sections to draw. When the model has changed, **File → Update 3D views…** changes those views in place: dimensions and notes stay on the lines that are still there, and what can't be kept is listed before anything changes. Lines are told by where they are, so check the dimensions that matter. |
| Import | `.drift`, DWG, DXF as a linked file (XREF) | A block that follows its file, and is drawn again when the file is saved again: **File → Link a file…**; **File → Linked files…** lists them. Desktop. See [Link a file](../tutorials/07-blocks.md#link-a-file-so-the-block-follows-it). |
| Import | A newer version of a file already in the drawing | In the place of the old one: **Replace file…** on an underlay in the **Layers** panel ([Underlays](../tutorials/11-underlays-and-dxf.md#when-a-revised-plan-arrives)), **Replace from file…** on a block ([Blocks](../tutorials/07-blocks.md#replace-a-block-with-a-newer-version)). |
| Import | SVG, PDF, Illustrator (`.ai`) | As geometry or an underlay, at a drawing scale (found from its dimensions where it can be) or calibrated: **File → Import…**. See [Part 3](../tutorials/11-underlays-and-dxf.md#part-3-import-svg-pdf-and-illustrator-artwork). A PDF's vector drawing comes in as curves; a scanned PDF, which has none, comes in as its picture (an underlay). An Illustrator file is read whether or not it was saved with **Create PDF Compatible File** on; without it, images (a placed EPS among them) and symbols are left out, and the dialog says so. |
| Import | `.pat` | Hatch patterns: **Parameters → Hatch patterns → Import .pat…**. |
| Import | `.ttf`, `.otf` | Fonts: **Add a font file…** in any font menu. |
| Import | SVG | A title-block logo: **Logo → Choose SVG…** in **File → Drawing settings… → Project**. |
| Export | PDF | The sheets you choose, true scale, in one file with a bookmark for each sheet, or in a file each. With no sheets, Drift asks how to place the drawing (Print asks the same): 1:1 (true scale) on a page sized to it with a 5 mm margin, its dimensions and notes at paper size (the choice shows the page size), or fitted to A3 (the choice shows the scale that gives). 1:1 is chosen to start with unless its page would be bigger than A0. Each view holds only what shows through its window. |
| Export | SVG | The sheets you choose, a file each, true scale: a named group per layer (Inkscape layers; Illustrator groups, which **Release to Layers** turns into layers) and joined paths. Each view holds only what shows through its window. |
| Export | Illustrator (`.ai`) | The sheets you choose, a file each (with no sheets, the drawing at 1 : 1), or the model or selection with **Model as Illustrator…**: a native Illustrator document with the drawing's layers as Illustrator layers, joined paths, a fill and its outline as one filled and stroked path, each layer's hatching on a layer of its own under it (`Walls - HATCH`), each hatch as one shape filled with a pattern swatch named after its pattern, copies of blocks and groups as groups with their names, views cut to their frames (a clipping mask only where text runs past one) and text as text, at true size. Bring the file back into Drift, saved again by Illustrator or not, and those shapes are hatches again; one whose swatch was redrawn, renamed, mirrored or stretched in Illustrator comes in as a flat grey, and the import says so. A few patterns with no regular repeat (CONCRETE, SAND, STONE, PLASTER, MULCH and three more) go out as lines. To have every hatch as lines, clear **File → Export → Hatches as Illustrator patterns**. A drawing over 10 ft (3.048 m) across needs Illustrator 2020 or later, whose large canvas it is drawn on; over 100 ft (30.48 m) it reaches past the artboard, and over 189 ft (57.7 m) Illustrator has no room for it: export a selection or a sheet. When it says the file has text from a previous version, choose **Update**: the text can then be edited. |
| Export | DWG, DXF (AutoCAD 2018) | The model at full size, and the sheets as layouts with viewports: true curves, layers in true colour with line types and weights, blocks, fills and hatches (with their patterns), dimensions that can be edited, text in any script. **File → Export → DWG / DXF…**. See [About DWG and DXF](../tutorials/10-sheets-and-output.md#about-dwg-and-dxf). |
| Export | DXF (R12) | The same dialog: the model at full size in R12's own entities (lines, circles, arcs and polylines; curves as fine polylines, fills as solid triangles, hatches as lines; text), with layers, line types and blocks but no line weights, for laser cutters, CNC and older software. |
| Export | SVG, PDF (model) | The model, or the selection, at 1 : 1 on a page fitted to it with a 5 mm margin: no sheet, title block or border. A named group per layer and joined paths (SVG). Points, construction and hidden or non-printing layers are left out; **Dimensions and notes** includes them. **File → Export → Model as SVG… / Model as PDF…**. |
| Export | PNG | The selection, or everything that prints, as a picture for slides, Canva and the like: cropped tight on a clear (transparent) background, drawn as it prints at the annotation scale. **File → Export → PNG…** asks how big: **Auto** (3000 to 6000 pixels on its longer side), a **PPI** (pixels per inch of paper), or an exact **Width** or **Height** in pixels (the other side follows); and **White background**. It shows the size in pixels it makes, and reduces anything over 64 megapixels. Click its preview to zoom in there (or scroll) and drag it about to check fine detail; another click goes back out: at 100% it shows the picture's own pixels, as the file will have them. The PNG records its PPI. **Copy** in the same dialog, or **Edit → Copy as PNG** (Ctrl+Shift+C), puts the picture on the clipboard instead, transparent, to paste straight in. **Dimensions and notes** works as for the model exports. |
| Export | One block | A `.drift` with all it has, or a DWG or DXF of its shape: **Object → Save block as…**. |
| Export | The built-in block library | A folder of `.drift` files: **File → Export → Export block library…** (desktop only). |
| Export | Blender profiles (`.drift-profiles.json`) | The blocks marked as **Blender profile**, for Drift's add-on for Blender: **File → Export → Blender profiles…**. They are kept beside the drawing too. See below. |
| Export | Blender link (`.drift-link.json`) | The whole drawing, kept up to date beside it for the same add-on: **File → Export → Link to Blender** (desktop only). **File → Export → Open in Blender** links the drawing and starts Blender with it. See below. |
| From Blender | Model of a plan (`.drift-model.obj`) | The plan as it stands in Blender with what was built round it, written beside the drawing by the add-on. See below. |
| From Blender | Model of a scene (`.drift-model.obj`) | Any Blender scene or one collection of it, written beside the .blend by **Send Scene to Drift**. Import it as any 3D model; the drawing keeps where it is, and Drift offers to update its views when it has changed. |
| From Blender | Which .blend follows (`.drift-blend.json`) | Written beside the drawing by the add-on when a .blend with its plan is saved: **Open in Blender** opens that .blend again, unless Blender still has it open. Delete it to start from a new Blender. |

Exports never replace the `.drift` file: Ctrl+S always saves the sketch. See
[Sheets and output](../tutorials/10-sheets-and-output.md#6-output).

## The Blender profiles file

When any block is marked as a **Blender profile**, Drift keeps `Trim.drift-profiles.json` beside
`Trim.drift`: written on saving, and as the drawing changes, up to ten times a second, without saving
the drawing. Blender uses this to follow your edits as you work. When no block is
marked, saving deletes the file.
Drift's add-on for Blender reads it; see
[Profiles in Blender](../tutorials/13-profiles-in-blender.md).

The file has its own format, versioned separately from `.drift`
(`"format": "drift-profiles"`, `"version": 1`). It holds:

- One profile per marked block: its name, and its id, which stays the same when the block
  is renamed.
- The block's solid curves, joined end to end into loops. Construction and centre lines,
  points, dimensions, text and fills are left out.
- Coordinates in metres, y up, with the block's base point as the origin.
- Each loop as cubic Bézier knots, each knot a point and its two handles. Arcs, circles and
  ellipses become Béziers.
- A `closed` flag on each loop. An open loop is half of a turned shape; a closed loop
  inside another is a hole.
- For a parametric block, its types under `types`: each type's id, name and loops.

Profiles are listed in block order, so the file changes only where the drawing did. Drift
writes the whole file under a temporary name and then renames it, so the add-on never reads
half a file. One that would say the same is left alone.

## The Blender link file

**File → Export → Link to Blender** starts keeping `Plan.drift-link.json` beside `Plan.drift`, for the
same add-on; see [Plans in Blender](../tutorials/16-plans-in-blender.md). It is written as the profiles
file is. The link is on for as long as the file is there: choosing the command again deletes it. Closing a
drawing without saving puts both files back to the saved drawing.

Its format is its own too (`"format": "drift-link"`, `"version": 1`), in meters with y up, in the
drawing's coordinates. It holds:

- `layers`: id, name, color and whether each is shown.
- `curves`: each layer's solid curves, as loops like the profiles file's. Walls' faces are left out.
- `blocks`: for each block with copies, its curves in each way a copy shows it (as drawn, a type, or a
  copy's own values, with the type they change).
- `copies`: each copy's block, place, angle, scale, mirroring and layer.
- `walls`: each run of joined walls, as outlines with the openings cut through, and each opening's
  kind, mark, width, height and the two stretches of wall face it took out, with the rooms on either side
  of it. A door or a window also has a `symbol`: its family, type and layer, its leaf and jamb sizes, its
  hand and the face it swings to, and where it stands: the hinge jamb on that face, the angle of the wall
  there (a curved wall's chord), whether it is mirrored, and the opening's width and depth.
  `faces` says which faces are inside (`i`) and which outside (`o`), a letter for each piece of each
  outline and one for each of an opening's two stretches: a face is inside where it bounds a room or an
  area the walls close round. Where the drawing says how high things are, an opening has its `sill`, and a
  run with walls that have a height of their own has those in `heights`, with the `walls` round each
  outline and `of`, whose face each piece of it is. `fill` is the color of a solid wall fill that has a
  color of its own.
- `rooms`: each room's id, name, number and outline to the wall faces (or to drawn lines, where they bound
  it), with a hole for each column in it. Two rooms in one area have one outline, the first's.
- `marks`: each section and elevation mark's id and points (a section's cutting line with its jogs, or
  where an elevation mark stands), and each way it looks: the angle in degrees, the number and sheet it
  reads, and the id of the view it points at. Marks have no depth in Drift. The add-on reads these but
  makes nothing of them yet. (Drift draws the model at them when it
  [comes back](../tutorials/16-plans-in-blender.md#back-in-drift-sections-and-elevations).)
- `wall_height`: how high the drawing says its walls are.
- `held`: walls that can't be made as they are just now, and rooms with no closed area just now, which
  Blender leaves as they were.

Texts, dimensions, fills, underlays, sheets and other annotations are left out, and so are the sections and
elevations drawn from the model that comes back.

## The model file from Blender

After its first lines the file may have more that are comments to any other program: a `# camera:` line
for each orthographic camera sent as a view (where it stands, its axes, its frame and how far it sees),
and, in a plan's model, an `# own:` line naming the objects that are the plan's own. See
[Cameras as views](../tutorials/16-plans-in-blender.md#cameras-as-views).

With **Send Model to Drift** on for a plan in Blender (ticked, or by itself for a plan opened from a Drift
that draws views from models, once the drawing has a section or an elevation mark), the add-on writes `Plan.drift-model.obj` beside the
link file on each save of the .blend; see
[Send the model from Blender](../tutorials/16-plans-in-blender.md#send-the-model-from-blender). It is an
ordinary OBJ file that any program can read. Its first lines say what an OBJ file usually can't, so
Drift never asks its unit or which way is up, also when you import it by hand:

```
# Drift model 1
# source: Plan.drift
# unit: m
# up: Z
```

- Coordinates are the drawing's own, x and y as in the drawing and z up, in meters whatever the scene's units
  are, to a thousandth of a millimeter.
- Each object has an `o` line with a name no other has, which is the same from save to save while the
  object keeps its name in Blender. Block copies, doors and windows are written out as what they show.
- `usemtl` names the material of the faces after it. One without a name means that those after it have none.
- There are only vertices (`v`) and faces (`f`, of three corners or more), and no `.mtl` file. Faces go
  counterclockwise seen from outside.

It is written under a temporary name in the same folder and then renamed. One that would say the same is
left alone.

## The clipboard

Ctrl+C copies the selection as a small Drift document on the system clipboard (curves with
their relations and dimensions, fills, notes, block copies with their blocks, text, groups
copied whole, walls, and offsets whose source is copied too), so you can
paste between Drift windows. Layers and blocks are matched by name. Dimensions paste as
their values; formulas on walls, openings and offsets stay only where this drawing's
variables give the same size (see [Editing](../tutorials/04-editing.md)). Plain text pasted into
Drift becomes sketch text.
