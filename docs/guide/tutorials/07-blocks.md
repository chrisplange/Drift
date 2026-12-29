# Blocks

**What you'll make:** a 12' × 10' bedroom furnished from Drift's block library, and a block
of your own. You'll place copies, turn them as you place them, and edit a block so that
every copy updates.

![A bedroom with a door, a window, a queen bed with nightstands, a desk, a desk chair and a dresser placed from the Blocks panel's library](../images/blocks.png)

Time: about 10 minutes.

## What a block is

A block is geometry drawn once and placed many times, like an AutoCAD block or a Revit
family. Each copy has its own position, angle, scale, mirror and layer. Edit the block and
every copy changes.

Copies are rigid: they aren't solved, so a drawing can hold thousands without slowing the
sketch down.

A group is one thing; a block is a thing you reuse. Group what belongs together in one
place (a desk and its chair); make a block of what you'll place again and again (every desk
in the office). One turns into the other, see [Groups and blocks](#groups-and-blocks).

## 1. Draw the room

1. Start a new sketch (Ctrl+N), and set the units to **ft-in** at the bottom right.
2. Press R, click a first corner, type `12'`, Tab, `10'`, and press Enter.
3. Press Shift+F to fit it in the window.

## 2. The block library

Open the **Blocks** panel (the cube icon, at the end of the panel tabs). In the
menu under the search field, pick a category: **Doors**, **Windows**, **Kitchen**, **Bath**,
**Furniture**, **Lighting**, or **Laundry and utility**. Each block (**Door – Single Swing**,
**Bed – Two Pillows**…) has one tile, with the standard size it places. Click the size to
pick another. A **Base Cabinet**, **Wall Cabinet**, **Tall Cabinet** or **Sink Base** is a **Single Door** or a
**Double Door** instead, and takes any size. So do a **Dishwasher**, a **Range** (4 or 6
burners) and a **Refrigerator** (one door, or French doors). The search field at the top searches every category: try `queen` or
`36 door`.

Nothing is added to the drawing until you use it. **Add all**, in the **⋯** menu beside
the search field, adds every block shown without placing them. **Thumbnails**, in the same
menu, makes the tiles larger.

The blocks are drawn to real sizes and clearances in plan, legible at 1/4" = 1'-0".
Swings, glass and bedding are thin lines; wall cabinets and door heads are hidden lines;
countertops and vanity tops have a light fill.

A cabinet or appliance has its own values in the **Inspector**, under **Values**:

| Value | What it does |
|---|---|
| **Width**, **Depth** | The cabinet's size: up to 48" wide with one door, 72" with two |
| **Swing** | How far the doors open, 0° to 170° (a dishwasher's and a range's drop down instead) |
| **Open** | Ticked, the doors stand open; unticked, they are shut |
| **Knob** | Ticked, the doors have knobs |
| **Handle** | The same, for a refrigerator, dishwasher or range |
| **TwoBowls** | A sink base only: ticked, two bowls; unticked, one |

## 3. Place copies

1. Pick **Furniture**, click the size on the **Bed – Two Pillows with Nightstands** tile, and
   pick **Queen**. It's added to the drawing, and the **Place block** tool (I) starts: a copy follows the
   pointer, snapping by its base point.
2. Click the middle of the top wall to place it. The tool keeps going, so you can place
   more.
3. Search `desk 48`, and click the **Desk – 48" × 24"** tile. Before you click to place it against the right wall, press R to turn it 90°.
   Press R again for each further quarter turn, and X to mirror it.
4. Place a **Chair – Desk** at the desk, a **Dresser**, a **Door – Single Swing – 32"** and a
   **Window – Double Hung – 36"** the same way.
5. Press Esc, or right-click, to finish.

### Base points

Each block is named "Family – Type", and every type of a family has the same base point,
so replacing a copy with another size (**Size** in the **Inspector**) keeps it in place:

| Blocks | Base point |
|---|---|
| Doors, openings, windows | The hinge side (or left end) of the opening, on the room-side face of the wall. The wall lies behind the base point, and doors swing into the room. Mirror a door for the other hand. |
| Cabinets, appliances, counters, tubs, showers, washers, dryers, furnaces | The back-left corner, on the wall. |
| Toilets, vanities, water heaters | The middle of the back, on the wall, so they stay on the plumbing line. |
| Beds, sofas, chairs, desks, dressers | The middle of the back (a bed's head wall). |
| Tables, islands, stools, free-standing tub | The centre. |

Dimensions on the copy stay too, and measure the new size, unless it is drawn with other
lines (a wide bifold door has two pairs of panels, a narrow one one).

Blocks face down in the block (the wall at the top), so turn them with R to face the
room.

## 4. Change a copy

Pick a copy with the **Select** tool: click its lines or anywhere inside its outline. It
moves, turns, mirrors and copies like anything else (drag, G, R, M, Shift+D, Delete), and
**Array** makes copies of it in a row or round a centre. Esc while moving a copy just made
with Shift+D or Paste removes it. Copies stacked exactly on another copy of the same block
count as overlapping: the status bar's **N overlapping** chip picks the extras, to delete.

The **Inspector** shows the copy, laid out as it shows a group:

- **Layer**, straight under the title.
- **Name:** the block's name, which every copy shares.
- **Size:** on a door, a window or another library block whose sizes are blocks of their
  own, the library's other sizes. The one you pick takes its place. (A bed or a table has
  its sizes under **Values**, as **Type**.)
- **Definition:** pick another block to replace this one with it; it says how many copies
  the block has.
- **Edit in place**, **Explode** (turn the copy back into ordinary, connected geometry) and
  **Explode to group** (the same, as a group named after the block).
- **Blender profile** (see [Profiles in Blender](13-profiles-in-blender.md)).
- **Placement:** **X**, **Y**, **Angle** (with 0, 90, 180 and 270 buttons), **Scale** and
  **Mirror**.
- **Array:** linear or circular copies of the copy, previewed until applied (see
  [Arrays](04-editing.md#arrays)).
- **Set base point**, **Select all copies**, **Save block as…** and **Replace from file…** (see
  [Blocks as files](#blocks-as-files)), **Delete** (the picked copies; the block stays
  for placing again) and **Delete block…** (the block and every copy of it, after asking).

![A block copy picked: its Layer, Name, Definition, Placement and Array in the Inspector](../images/block-copy.png)

A click picks a copy while **Blocks & groups** is on in the top bar's **Selection filter** (see
[Selection filter](04-editing.md#selection-filter)). Turn it off and clicks pass over copies, to the
lines or fills beneath them.

Tools snap to copies: to the corners, side middles and centre of each copy's box, its
insertion point, and the ends, middles and centres of its own curves.

### Your drawing's own blocks

The **Blocks** panel's search also finds the blocks in your drawing, by name or type, under
**This drawing** above the library. Each tile's tooltip says how many copies it has, even
none: a block stays in the file when its last copy is deleted. Click a tile to place copies.
Right-click it to place one of its types, open **Edit types…**, **Select all copies**,
**Save block as…**, **Replace from file…** or **Delete block**.

**Object → Purge unused blocks** (or `PURGE` in the command palette) deletes every block with
no copies, such as the ones **Add all** brought in. Undo brings them back.

## 5. Make your own block

1. Draw something: a 600 × 600 rectangle with a circle inside, for a table and a lamp.
2. Pick it all (drag a box round it).
3. Under **New block** at the top of the **Blocks** panel, type a name (or keep the
   suggested one) and click **Make**. You can also use **Object → Make block**, or **Make
   block** in the top bar's **Actions** menu or the right-click menu.
4. Drift asks for the block's **base point**, the point a copy is placed by. Click a snap
   point: the table's back-left corner, say. Press Enter to use the middle of what you
   picked instead. Esc gives up, and nothing is made.

A copy takes the geometry's place. Fills inside the outline go into the block too: each
copy fills its area, the hatch turning, mirroring and (for model patterns) scaling with the
copy.

### Set base point

To change a block's base point later, pick a copy and click **Set base point** in the
**Inspector**. The copy's current base
point shows as a small cross. Click the new one, on any snap point of the copy: an end, a
corner, a middle or a centre. Enter puts it in the middle of the block.

The block's geometry moves relative to its base point, and every copy's insertion point
moves with it, so nothing moves on the drawing. It's one undo step.

Choose the point that matters: the back corner that sits against a wall, a door's hinge,
or the axis a profile turns about. Exporting a block uses its base point as its origin.

## 6. Edit a block in place

1. Double-click a copy (or pick it and click **Edit in place**).
2. The copy becomes ordinary geometry, framed as the block being edited. Its base point
   shows as a small cross. Change it, add to it, delete from it; anything you draw joins
   the block. **Set base point** at the top of the **Inspector** moves the base point, as
   above.
3. Press Esc, or click **Finish editing** at the top of the **Inspector**.

While you edit, tools keep to the block: clicks, boxes, Select all, snaps, Fill and Trim reach
only its curves, and a click outside doesn't end the edit. Make block, Group and Ungroup
wait until you finish.

Every copy updates. A block holds curves and fills: offsets, walls, openings and block
copies you make while editing go in as plain curves, and a text stays in the drawing.
Relations, dimensions and notes don't go into a block; Drift says how many were left out.
Undo and Redo step back into the edit. Saving (and autosave), printing and export while you
edit treat the block as finished, and you keep editing.

To rename a block, pick a copy and press F2 (or type in the **Inspector**'s **Name**
field). **Select all copies** in the **Inspector** picks every copy of it.

## Groups and blocks

A group is one thing; a block is a thing you reuse. The **Inspector** shows both the same
way: a name, what it holds (a group's members, a copy's block), **Edit in place**, and
**Ungroup** or **Explode**.

- **Make block from group:** pick a group and click **Make block** in the **Inspector**
  (also on the right-click menu, **Object → Make block from group** and the command
  palette). The block is named after the group (with a number if a block already has the
  name), its base point is the middle of the group, and it keeps the group's fills. A copy
  takes the group's place.
- **Explode to group:** pick block copies and click **Explode to group**. Each copy becomes
  ordinary geometry in a group named after its block, with its fills; shapes drawn filled
  are shapes again.

Each is one undo step. Groups don't hold other groups, so a group to make a block of is one
whole group, picked or being edited.

## Blocks as files

Any drawing can be a block, and any block a drawing, so your blocks live in ordinary files
and folders you can copy, share and back up.

### Save a block

Pick a copy and click **Save block as…** in the **Inspector** (also on the right-click menu
and **Object → Save block as…**), and choose what to save:

- **Drift drawing:** everything the block has: its curves, fills, relations, dimensions,
  variables, types and limits. It opens as an ordinary drawing, with the block's base point
  at the origin.
- **DWG** or **DXF:** its plain shape, for other programs.

### Insert a block from a file

Click **Insert from file…** in the **Blocks** panel's **⋯** menu, or use **Object → Insert block from
file…** (`INSERT` in the command palette), and pick a `.drift`, DWG or DXF file. Dropping
the file on the window and choosing **Insert as a block** (for a DWG or DXF, **Block to
place**) does the same. The block is added
and you are placing it, as from the library.

If the file has blocks of its own, Drift asks which you want: the **Whole drawing** as one
block, or one of them. A DWG or DXF asks in
[the import dialog](11-underlays-and-dxf.md#the-import-dialog), which also says what won't come
across; it is placed at once if it holds one thing and nothing is left out. A block the drawing already has isn't added twice; a different one
with the same name gets a number, as `Chair (2)`.

The block is a copy: changing the file later doesn't change your drawing until you replace
the block from it. To have it follow the file, link it instead (below).

### Link a file, so the block follows it

A site plan, a structural grid or a detail that someone else keeps drawing belongs in a file
of its own. **File → Link a file…** (`XATTACH` in the command palette; in the desktop app)
places a `.drift`, DWG or DXF as a block, like **Insert block from file…**, but the block
keeps the file's place and follows it. This is what other CAD programs call an external
reference, or XREF.

- **When the file is saved again**, the block is drawn again from it, every copy where it
  is, at its angle, scale and layer, in one undo step. Drift looks every couple of seconds
  while the drawing is open, and at once when you come back to its window. The status bar
  says what was updated. Undo puts the older version back, and it stays back until you ask
  for the update.
- **If the update would lose something** of your drawing's, such as a dimension on a curve
  that is gone, Drift doesn't make it. It says the file needs looking at and waits for you
  to ask.
- **File → Linked files…** (`XREF`) lists every linked block with its file and how they
  stand: **Up to date**, **Changed** or **Not found**. **Update** reads the file now,
  **Relink…** follows another file (or the same one where it now is), **Open** opens the
  file in a tab to change it, **Pick copies** picks its copies, and **Unlink** stops
  following: the block keeps what it has and is then a block like any other.
- **A linked block is changed in its file.** Edit in place, Set base point and Replace from
  file… aren't offered on it. **Make unique** gives the picked copies a block of their own,
  which follows nothing.
- **The drawing still opens without the file.** It holds the block as it was last read.
  The file is looked for from the drawing's own folder first, so a project folder you move,
  copy or send keeps to its own files.

A linked drawing comes in as its plain shape: its curves, fills and text, and its dimensions
and notes as the lines and text they are drawn with. Its relations stay in its own file.

- **Layers.** In **Linked files…**, each linked drawing lists the layers it was drawn on,
  with its dimensions and notes on one of their own. Untick a layer to leave it out of the
  block's copies. Your choice is kept when the file is saved again.
- **Links inside links.** If the linked drawing links files of its own, a change to one of
  those shows here too.
- **From AutoCAD.** When you import a DWG or DXF that has external references, Drift links
  each one whose file it finds from the drawing's folder, placed where the drawing has it. A drawing can't follow itself, or a
drawing that follows it.

### Replace a block with a newer version

Pick a copy and click **Replace from file…** in the **Inspector** (also on the right-click menu
and **Object → Replace block from file…**), and pick the new `.drift`, DWG or DXF. The new
version takes the block's place under the block's name, in one undo step, and every copy
follows: each stays where it is, at its angle, scale and layer.

- **Types and values** go by name. A copy keeps its type, and the values you gave it, where
  the new version still has them. A copy of a type that is gone keeps that type's values as its
  own.
- **Dimensions on copies** stay on the curves the new version still has.
- **The base point** can have been moved since, in the drawing or in the file. If that is all
  that changed, the copies, and the block's symbols on sheets, stay where they are. If the
  shape changed too and Drift can't tell for sure where the old version lies in the new one,
  it asks you to put it **At the file's base point** or **On the old shape**, and says how many
  curves lie on the old ones either way. A block nothing shows takes the file's base point.
- If something would be lost, Drift lists it and asks first. It also asks which block you want
  when the file holds several; it starts on the one with your block's name.
- If the file can't be read, nothing changes.

It works on any block, whether it came from a file or not.

### Library folders

Keep your blocks in a folder and the **Blocks** panel lists them beside the built-in library:

1. Click **Library folders…** in the **Blocks** panel's **⋯** menu. It opens **Edit → Preferences… →
   Blocks**.
2. Click **Add folder…** and pick the folder.

Every `.drift`, DWG and DXF file in it is a tile; a block's types are on the tile's own menu.
The folders inside it are its categories: pick the folder or one of them on the menu under the
search field to see only that. The search field looks through them all. Click a
tile to place the block. After changing the files in another program, click **Refresh**. A
file that can't be read is left out, and a note says how many; hover over it to see why.

To change the built-in blocks, click **Export library…** on the same page and pick a folder.
Drift writes the library there as drawings, in a folder called **Drift library**. Edit
them, add the folder as a library folder, and turn off **Show it in the Blocks panel** to
see only yours. Exporting again never writes over a file you changed.

Library folders are in the desktop app only.

## Blocks and other programs

DWG and DXF export write blocks and their copies as BLOCK and INSERT entities, and DWG and
DXF import read them back as blocks. See [Underlays and DXF import](11-underlays-and-dxf.md).

## What you learned

- The **Library** holds doors, windows, kitchen, bath, furniture and utility blocks in
  standard US sizes; a click adds one and places it. **Make** turns a selection into a
  block.
- Clicking a block starts placing it; R turns and X mirrors the next copy.
- **Make** asks for the base point; **Set base point** moves it later without moving any
  copy.
- Double-click a copy to edit the block; every copy follows.
- **Save block as…** and **Insert from file…** take blocks between drawings as files, and
  **Replace from file…** brings in a newer version; a library folder keeps yours in the
  **Blocks** panel.
- A group is one thing; a block is a thing you reuse. **Make block** and **Explode to
  group** turn one into the other.

## Next

[Construction geometry](08-construction-geometry.md).
