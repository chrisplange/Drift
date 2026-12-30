# Drift Rooms: interaction specification (merged)

## Principles
1. **No modes.** What is under the cursor decides what a click or drag does. There are no tools, inspectors, dialogs or settings.
2. **Every value lives on the drawing.** Each dimension is a button: click, type, Enter.
3. **One model, one camera, never a cut.** Elevation is the model seen square-on, not a second drawing.
4. **A click never does nothing and never creates anything.** Creating takes a drag or a drop.
5. **Keys only accelerate.** Everything is reachable by pointing; each key duplicates something visible.

## Screen layout
- **Canvas:** warm paper with a faint 1' grid.
- **Top centre:** `Plan · 3D · Sheet`. Elevation is not a tab; you reach it by clicking a wall.
- **Left edge:** finish strip, one chip per finish (swatch + code), ending in `+`.
- **Right edge:** object tray of elevation silhouettes: Door, Toilet, Lavatory, Grab bar, Mirror, Sconce, Accessory, Cabinet.
- **Bottom left:** key plan with the faced wall drawn bold. Click a wall in it to jump there.
- **Bottom centre:** one hint line, one sentence at a time.
- **Top right:** `Saved` and `PDF`.
- **At the cursor:** a dimension pill, shown while drawing, dragging or typing.

## Navigation and camera
States: **Plan** (orthographic, top), **3D** (perspective, 35° three-quarter), **Elevation** (orthographic, facing one wall), **Sheet**.

| Transition | Trigger | Motion |
|---|---|---|
| Plan to 3D | first room committed, `2`, or the tab | 700 ms tilt about the room centre |
| Walls rise | first room committed | 0 to 9'-0" in 600 ms, 60 ms stagger per wall |
| To Elevation | click a wall in Plan or 3D | 700 ms total: orbit to face, then a dolly-zoom flatten over the last 300 ms (FOV 45° to 2°, swap to true orthographic on the last frame) |
| Next wall | `←` `→` or the chevrons at the wall ends | 450 ms quarter turn, staying flat |
| Leave Elevation | `Esc`, `2`, or right-drag to orbit | the same move reversed |
| To Sheet | `3` or the tab | elevations lift onto the sheet, 800 ms, 80 ms stagger |

- All easing is `cubic-bezier(.2,.8,.2,1)`. Hover feedback is instant and never animated.
- During the flatten, the near wall and ceiling fade out, side walls collapse to thin cut profiles at each end, and overall dimensions fade in last (150 ms).
- Space-drag pans, the wheel zooms to the cursor, and `Cmd/Ctrl+0` fits. In 3D, right-drag orbits and near walls fade.
- Selection survives every transition and stays in frame.
- `Esc` steps back one level: gesture, selection, Elevation to 3D, 3D to Plan.

## Drawing rooms and walls
- The app opens straight onto paper, with no dialog. A faint ghost rectangle pulses at the centre.
- **Drag on empty paper** draws a rectangular room, snapping to 1". The pill shows `8'-0" x 10'-0"`.
- **Typing works at any moment** with no field to click: `8 Tab 10 Enter`, or `8 x 10 Enter`. With no drag in progress, the room lands at the view centre.
- **Lengths accepted:** `8`, `8 6`, `8'6`, `8.5`, `8'6 1/2`, `102"`. Input is never rejected; the pill echoes the parse (`8 6 → 8'-6"`) before Enter.
- **The one unit rule:** a bare number is feet for room and wall lengths and inches for everything else (objects, heights, zone lines). The rule follows the thing measured, not the view, and the echo always shows the result.
- Walls are 4 7/8" thick with a 9'-0" ceiling. Dimensions run finish face to finish face.
- **Reshape:** drag a wall to push or pull it, with a live dimension. Click any dimension to retype it. In Elevation, drag the top edge for ceiling height or an end to move the adjoining wall.
- **Snaps while drawing:** existing corners, wall faces, extensions, and equal-to-neighbour.
- A drag on empty paper again makes another room. The name reads "Room 1" until clicked and retyped.
- Cut from tonight: wall-by-wall polylines, added corners, angled walls.

## Selecting and editing (the same in Plan, 3D and Elevation)
- **Hover:** a 1.5 px accent outline. The cursor shows what a drag will do: a move cross on a body, a resize arrow on an edge (6 px band), an eye on a wall.
- **Click an object:** selects it with a bounding box and eight handles. Shift-click adds to the selection. Drag on empty wall or paper to marquee.
- **Click a wall in Plan or 3D:** faces it. Drag pushes or pulls it.
- **Click empty wall in Elevation:** selects the finish zone under the cursor. The zone tints, its tag shows (`PT-9 · field`), and its top line gets a handle.
- **Drag a body** to move it in the wall plane. **Drag a handle** to resize; the opposite edge holds, and `Alt` resizes about the centre.
- **Live dimensions on selection:** left gap, right gap, AFF, width, height. Click one and type, or just type to edit the focused one (the nearest gap by default). `Tab` walks through them. On Enter the object glides there in 180 ms.
- **Snaps:** magenta hairline guides, each named: `centre of wall`, `aligned with mirror`, `equal spacing`, `wainscot line`, `34" AFF`. The radius is 8 px, a snap releases after 12 px of travel, and holding `Cmd/Ctrl` suspends snapping.
- **Nudge:** arrows move 1", `Shift` 1', `Alt` 1/8".
- `Alt`-drag duplicates. `Delete` removes, and an opening heals.
- `Cmd/Ctrl+Z` undoes everything. Every change saves locally at once, and undo survives a reload.
- Overlaps are allowed but hatched red, with a hint.

## Openings and hosted objects
- **Place:** drag from the tray onto a wall in any view. A ghost follows at its standard height with live dimensions.
- **Associate path:** `P`, or a double-click on empty wall, opens a search list at the cursor (`toi`, `lav`, `gb`, `mir`, `sco`, `cab`). `Enter` picks, a click places and stays armed, `Esc` stops.

| Object | Lands at |
|---|---|
| Door | sill on the floor, head 80" |
| Toilet | floor |
| Lavatory | rim 34" |
| Grab bar | centreline 34" |
| Mirror | bottom 40" |
| Sconce | centreline 66" |
| Accessory | 48" |
| Base cabinet | on the floor, 34½" high, 24" deep |
| Wall cabinet | bottom 54" |

- **Mounting height** is the boldest number on a selection. Drag vertically or type. The small word beside it (`to centre`) cycles through `to top`, `to bottom` and `to rim`; cycling changes the number, never the object.
- **Floor-locked objects** (door, toilet, base cabinet) show a ↔ cursor only. A door's head still resizes.
- **Relational snaps:** a mirror centres over the lavatory, sconces pair about a mirror, and a grab bar centres behind the toilet.
- **Sizes:** cabinets step 3" unless `Alt` is held. Grab bars offer 18, 24, 36 and 42".
- **Doors:** `X` flips the hand, `Shift+X` flips the swing.
- **In Plan:** objects are symbols. Slide one along the wall, drag it to another wall to re-host it, or drag it off the wall face to change its depth.

## Finishes
- The strip starts with `PT-1`, `T-1` and `WC-1`. Every new wall is one field zone in `PT-1`, so nothing is ever unassigned.
- **Drag a chip over a wall:** three ghost bands appear, labelled `Base`, `Wainscot` and `Field`. The band under the cursor previews. Drop to apply. A new wainscot lands at 4'-0" and a new base at 4".
- **Shift-drop** applies to all walls of the room.
- **Zone line:** drag it or click its height and type. It snaps to 36", 42", 48", door head and tile modules. Drag it to the floor to remove the zone. `Shift`-drag moves the line on every wall of the room.
- **Associate path:** with a zone selected, type a code (`T-11 Enter`). `Z` splits a zone at the cursor.
- **`+`:** one text line. Type `T-11 porcelain 12x24` and Enter. The prefix sets the pattern: T is a tile grid at true module size centred on the wall, WC a light texture, PT flat, WD grain. Click a chip to rename or recolour it, and every tag updates.
- **Hover a chip:** every zone using it lights up.
- Each zone carries its code tag automatically, here and on the sheet. 3D shows flat colour and pattern with no shading.

## Sheets
- `Sheet` lays out a 24 x 36 sheet: the room's four elevations in plan order, each titled (`1 NORTH ELEVATION · 1/2" = 1'-0"`), finish-tagged and dimensioned (overall strings plus one string per object), with a key plan, the finish schedule at the right and a title block. Scale is the largest standard one that fits.
- **Live:** double-click a view to edit the model in it. `Esc` returns.
- **Adjust:** drag a view and floor lines snap into line. Drag a dimension to offset it, or click it and press `Delete` to hide it. Click a scale for 1/4", 3/8", 1/2", 3/4" or 1". Click any text to retype it.
- Hand adjustments survive every model change, and deleted dimensions stay deleted.
- **`PDF`:** vector, selectable text, line weights of 0.5 mm cut, 0.25 object and 0.1 hatch. It downloads at once.
- Cut from tonight: hand-added dimensions and tags, a paper-size picker.

## Keyboard map

| Key | Action |
|---|---|
| `1` `2` `3` | Plan, 3D, Sheet |
| `E` | Face the hovered or selected object's wall |
| `←` `→` | Next wall (Elevation, nothing selected) |
| Arrows | Nudge selection 1"; `Shift` 1'; `Alt` 1/8" |
| Digits | Start typing the focused dimension |
| `Tab` / `Enter` / `Esc` | Next dimension / commit / step back |
| `P` | Place by search |
| `Z` | Split zone at cursor |
| `X` / `Shift+X` | Door hand / swing |
| `Alt`-drag | Duplicate |
| `Cmd/Ctrl` held | Suspend snaps |
| `Delete` | Remove |
| Space-drag, `Cmd/Ctrl+0` | Pan, fit |
| `Cmd/Ctrl+Z`, `Shift+Cmd/Ctrl+Z` | Undo, redo |
| `Cmd/Ctrl+D` | Duplicate with last offset |
| `Cmd/Ctrl+P` | PDF |

## Words on screen
- Empty canvas: **"Drag out a room. Or just type its size: 8 x 10"**
- After the first room: **"Click a wall to face it."**
- Wall hover: **"North wall · 8'-0" · click to face"**
- Elevation: **"Drag anything. Type a number to be exact. ← → next wall · Esc steps back"**
- First selection: **"Click any dimension to type it."**
- Tray hover: **"Drag anything onto the wall. It lands at its usual height."**
- Strip hover: **"Drag a finish onto a wall."**
- Floor-locked drag: **"Sits on the floor."**
- Wall end: **"Stops at the corner."**
- Overlap: **"Overlaps the vanity by 2"."**
- Empty sheet: **"Draw a room and the sheet makes itself."**
- After export: **"Saved Room 1 – Elevations.pdf"**
- Tabs and buttons: `Plan`, `3D`, `Sheet`, `PDF`, `Saved`. Bands: `Base`, `Wainscot`, `Field`. References: `to centre`, `to top`, `to bottom`, `to rim`.

## Build order
1. **Model, length parser, undo and autosave.** The parser with its echo comes first; everything else types through it.
2. **Draw a room in Plan** by drag and by typing, and the walls rise.
3. **The single camera:** Plan, 3D and the swing-and-flatten into Elevation with its reverse, plus the key plan. If this move is not right, stop and fix it.
4. **Select, move and resize in Elevation** with live clickable dimensions, and the plan follows. One object type (door) proves the loop.
5. **Tray and standard heights,** then named snaps.
6. **Finish strip,** drop bands, zone lines and tags.
7. **Drawing-quality rendering:** flat fills, crisp line weights, no grey shading.
8. **Sheet layout,** then PDF.
9. **Associate accelerators** (`P`, `Z`, typed codes) and the relational snaps.

Note for the coordinator: this specification is stack-neutral. The brief names TypeScript + three.js + React, but the coordinator's background also records "I want this in rust"; that conflict is unresolved here and needs a decision before engineering starts.