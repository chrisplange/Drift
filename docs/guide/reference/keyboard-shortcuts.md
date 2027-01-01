# Keyboard shortcuts

Press ? in Drift (or **Help → Keyboard shortcuts**) for this list, with a filter. On a Mac,
use Cmd for Ctrl and Option for Alt.

These are Drift's default keys. Change any of them in **Preferences → Input**: click a
key to change it, + to add one, and pick a preset:

- **Drift default**
- **AutoCAD-style**: F3 object snaps, F7 grid, F9 snap to grid, F11 smart guides, Ctrl+1 the
  Inspector, M move, E erase, T text.
- **Illustrator-style**: V or A select, \ line, M rectangle, L ellipse, T text, O mirror,
  S scale, C split, K fill, Ctrl+0 zoom to fit, Ctrl+1 life size, Ctrl+Shift+' snap to grid,
  Ctrl+U smart guides, Ctrl+K preferences (the command palette is
  Ctrl+Shift+P), F7 layers. Arc, point, polygon, offset and trim have no key in this one.

Your changes are kept as your own preset; the shortcuts list, menus, tooltips and the
command palette show your keys.

The command palette (Ctrl+K) finds every command by name, and takes AutoCAD's command names
and aliases too: MOVE or M, ROTATE or RO, SCALE or SC, TRIM or TR, EXTEND or EX, OFFSET or
O, MIRROR or MI, ARRAY or AR, FILLET or F, CHAMFER or CHA, LINE or L, CIRCLE or C,
RECTANGLE or REC, DIMENSION or DIM, HATCH or H. Where an alias is also one of Drift's own
keys, Drift's key comes first: M in the palette is **Mirror**, as the M key is; type MOVE
for **Move**.

With nothing in hand (the **Select** tool, nothing being moved or drawn), Enter or Space
does the last command or tool again, as in AutoCAD.

<!-- BEGIN commands: made from crates/drift-app/src/commands.rs -->

## File

| Key | Command | Does |
|---|---|---|
| Ctrl+N | **New sketch** | Start a new, empty drawing |
| Ctrl+O | **Open…** | Open a Drift sketch, or a drawing to import |
| Ctrl+W | **Close drawing** | Close the drawing in front; the others stay open |
| Ctrl+S | **Save** | Save the drawing |
| Ctrl+Shift+S | **Save as…** | Save the drawing under a new name |
| Ctrl+P | **Print…** | Print the sheets (as a PDF) |

## Edit

| Key | Command | Does |
|---|---|---|
| Ctrl+Z | **Undo** | Undo the last change |
| Ctrl+Shift+Z / Ctrl+Y | **Redo** | Redo what was undone |
| Ctrl+X | **Cut** | Copy the selection and delete it |
| Ctrl+C | **Copy** | Copy the selection; works between windows |
| Ctrl+Shift+C | **Copy as PNG** | The selection (or everything that prints) as a picture on the clipboard, cropped tight on a clear background at Export PNG's size: paste it into Canva, slides and the like |
| Ctrl+V | **Paste** | Under the pointer, or in the middle of the view |
| Ctrl+Shift+V | **Paste in place** | Where it was copied from |
| Del / Backspace | **Delete selection** | Delete the selection, or the picked relation or dimension |
| Alt+C | **Toggle construction** | Make the picked curves construction geometry, or geometry again (with a drawing tool: draw construction geometry) |
| Ctrl+G | **Group** | Group the picked curves (double-click a group to enter it), or on a sheet what is picked there, to pick and move together |
| Ctrl+Shift+G | **Ungroup** | Ungroup the picked groups |
| Shift+D | **Duplicate** | Copy the selection in place, then move the copy |
| F2 | **Rename block or group…** | Rename the picked group, or the block of the picked copies |
| Alt+T | **Change type…** | Pick another of the block's types for the picked copies |
| Shift+Alt+T | **Edit types…** | The types of the picked copies' block, as a table |
| Shift+B | **Set as coordinate base** | Moves and drawing follow the picked line or block copy until this is cleared: X goes along it, Y square to it. |
| Ctrl+A | **Select all** | Pick everything the Selection filter lets through |
| Shift+Alt+C | **Click picks whole chain** | A click takes all the curves joined end to end with the one under the pointer, not that curve alone. Tab takes the other for one click |
| Ctrl+F | **Find and replace…** | Find words in texts, notes and the text around dimensions' values, in the model and on every sheet, and replace them in one step. Also lists the dimensions whose value is replaced by text. |
| Q | **Relations pie** | Relate what is picked: hold the key and flick towards a relation, or tap it and click |
| Shift+Q | **Selection filter pie** | Choose what Select picks: hold the key and flick towards a kind to pick only it, or tap it and click kinds on and off |
| Shift+S | **Snap pie** | Turn kinds of snap on and off: hold the key and flick towards one, or tap it and click |
| S | **Select** | Pick, drag and box-select geometry; G moves the selection |
| Ctrl+, | **Preferences…** | Theme, pointer, drawing aids, keyboard shortcuts and updates |

## View

| Key | Command | Does |
|---|---|---|
| Ctrl+K / Ctrl+Shift+P | **Command palette…** | Any tool, setting, panel or command, by name |
| Shift+F | **Zoom to fit** | Fit the view to the drawing (or double middle-click) |
| Shift+Z | **Zoom to selection** | Fit the view to what is picked |
| Ctrl+' | **Grid** | Show or hide the grid |
| Shift+G | **Snap to grid** | Snap to the grid |
| Shift+Alt+W | **Thin lines** | Thin lines: every line one pixel wide |
| Shift+C | **Sketch status colors** | Color curves by sketch status, or by their own and their layer's colors |
| Shift+Alt+V | **Always show end points** | Show every end point, or only those of hovered and picked curves |
| Alt+D | **Dimensions and notes** | Show or hide dimensions and notes (shown again at each start) |
| Alt+H | **Hidden things (faded)** | Show what is hidden, faded, to pick and show it again |
| Alt+R | **Relations** | Relation symbols: off, for what is picked only, or all (each press steps on) |
| Shift+Alt+B | **View crops** | Show or hide views' crops and names on the canvas |
| Shift+Alt+R | **Automatic relations** | Add relations automatically while drawing, or not |
| Shift+Alt+M | **Auto merge** | Join a point dropped on another point, and lines or arcs drawn on another shape's point, or only place them there |
| Ctrl+\ | **Hide all panels** | Hide every panel for a clear view, and bring them back |

## Draw

| Key | Command | Does |
|---|---|---|
| L | **Line** | Draw connected lines; type a length, X / Y lock an axis |
| P | **Pen** | Curves: click for corners, drag for smooth points (Alt breaks the handle) |
| R | **Rectangle** | Two opposite corners, or type the width and height |
| K | **Polygon** | Regular polygon: centre, then a corner. Tab types sides; X: inscribed / circumscribed |
| U | **Slot** | Straight, centre or arc slot (press U again to switch), then width |
| C | **Circle** | Centre, then a point on the circle (or type the diameter). C again switches through: circle, ellipse, partial ellipse |
| A | **3-point arc** | Start, end, then a point on the arc. Press A again for other arc types |
| V | **Point** | A sketch point, for reference or construction |
| Shift+T | **Text** | A line of text drawn as outlines, convertible to curves |
| H | **Fill / hatch** | Fill or hatch a closed area: click inside it |

With no key (use the Draw menu or the command palette): **Sheet index**, **Revision list**, **View list**, **Opening schedule**, **Block schedule**, **Area schedule**, **Keynote legend**, **Pattern legend**, **Line type legend**, **Layer legend**, **Block type legend**, **Typed table**.

## Build

| Key | Command | Does |
|---|---|---|
| W | **Wall** | Walls along a centreline: they join the walls they meet. W again: arcs; Space: orientation |
| Shift+W | **Sweep** | Trim along a path: casing, baseboard, chair rail, crown, with its miters. Shift+W again: arcs, or pick a path |
| Shift+O | **Opening** | Doors, windows and openings in walls: hover a wall, click to place. Space: the way it opens; type the offset, Tab: width |
| I | **Place block** | Place copies of a block from the Blocks tab; R turns, X mirrors |

With no key (use the Build menu or the command palette): **Walls from curves**, **Walls from lines**, **Detach sweep**, **Room**, **Join walls**, **Unjoin walls**, **Explode walls**.

## Modify

| Key | Command | Does |
|---|---|---|
| G | **Move** | Move the selection: X / Y lock an axis (again: along a line rested on), type dX Tab dY, B picks the base point |
| R (with a selection) | **Rotate** | Turn the selection: type an angle, B picks the pivot, R again rotates by reference |
| S (with a selection) | **Scale** | Scale the selection: point or type a factor, B picks the base point, R scales by reference to a length; Alt scales the dimensions too |
| M | **Mirror** | Mirror the selection about a line (kept symmetric) or two clicked points |
| Shift+A | **Align** | Click an edge that stays, then edges to put flush with it or parallel: nothing is left relating them |
| O | **Offset** | A parallel copy of a curve and the curves connected to it |
| T | **Trim** | Remove a piece up to the curves that cut it; drag to trim several |
| E | **Extend** | Lengthen a line or arc to the next curve |
| F | **Fillet** | Round the corner where two lines meet. F again switches through: fillet, chamfer |
| 1 | **Weld to active point** | Make the picked points one point, where the point picked last is: the curves ending at the others now end there |
| Shift+1 | **Weld at centre** | Make the picked points one point, at the middle of where they are |

With no key (use the Modify menu or the command palette): **Pin picture**, **Unpin picture**, **Linear array**, **Circular array**, **Path array**, **Detach offset**, **Split**, **Add shapes**, **Subtract shapes**, **Intersect shapes**, **Divide shapes**, **Join corners**, **Even curvature**.

## Annotate

| Key | Command | Does |
|---|---|---|
| D | **Dimension** | Click geometry, then place the label: the type follows |
| N | **Note** | Text, with a leader if you start on geometry |
| Ctrl+D | **Measure** | Distance, angle and area between picks, shown and copied: nothing is added |

With no key (use the Annotate menu or the command palette): **Angle by three points**, **Level or spot**, **Keynote**, **Section mark**, **Elevation mark**, **Grid line**, **Center mark**, **North arrow**, **Scale bar**, **Break line**, **View**, **Make grid lines**, **Grid system**, **Align picked dimensions**, **Space picked dimensions evenly**, **Select the dimension's chain**, **Add a point to the dimension chain**, **Remove a point from the dimension chain**, **Revision cloud**, **Tag all doors**, **Tag all windows**, **Tag all openings**, **Tag all blocks**, **Tag all walls**, **Tag all fills**, **Tag all rooms**, **Dimension the other angle**, **Mark the dimension chain equal (EQ)**, **Hide picked dimensions and notes on the canvas**, **Leave picked dimensions and notes off sheets**.

## Arrange

| Key | Command | Does |
|---|---|---|
| Ctrl+Shift+] | **Bring to front** | Bring the picked fills and shapes to the front of their layer |
| Ctrl+] | **Bring forward** | Bring the picked fills and shapes forward one step on their layer |
| Ctrl+[ | **Send backward** | Send the picked fills and shapes backward one step on their layer |
| Ctrl+Shift+[ | **Send to back** | Send the picked fills and shapes to the back of their layer |

## Layers

| Key | Command | Does |
|---|---|---|
| Ctrl+L | **Layers panel** | Layers and underlays |

## Help

| Key | Command | Does |
|---|---|---|
| ? | **Keyboard shortcuts** | This list, with a filter |

## While drawing

| Key | Does |
|---|---|
| X / Y | Lock the segment to the X or Y axis, or along or square to the coordinate base (press again to unlock) |
| 0–9 . - ( | Start typing a value |
| = | Start typing with a variable name or expression, such as `=width/2` |
| Tab | Next field (length → angle, width → height…) |
| Enter | Apply the typed values; with nothing typed, finish a polyline |
| Right-click | Finish a polyline |
| A / L | In a polyline: switch to a tangent arc, or back to lines, from the last point; drawing walls: an arc or a straight segment next |
| W | Drawing walls: straight or arc segments |
| Space | Drawing walls: the orientation (Left → Right → Centre) |
| Backspace | Drawing walls: take back the last segment |
| Alt (hold) | Place without snapping (also no perpendicular or tangent snaps) |
| Esc | Stop typing, cancel the step, or (pressed again) go back to Select |

## Selection

| Key | Does |
|---|---|
| Click / drag | Select, or box-select (right: window, left: crossing); Shift adds (the last picked is active), Ctrl toggles (a whole box too) |
| Tab | Highlight the chain under the pointer (click to pick it), or with clicks picking the whole chain, the one curve; with nothing under the pointer, widen the selection to whole chains |
| Double-click a curve | With clicks picking the whole chain: pick that curve alone |
| Click near a line's middle | Pick its midpoint |
| Arrow keys | Nudge one grid step; Shift+arrow, ten |
| Double-click text | Type into it in place |
| Double-click an array's copy | Pick copies of the array one by one (Esc: the whole array again) |
| Enter or Space | With nothing in hand: the last command or tool again |
| Esc | Cancel the operation (a copy just made with Shift+D or Paste is removed), finish editing a block or group, or clear the selection; with a dialog or window open, close it (and nothing else) |
| Right-click | In a drawing tool, finish (as Enter does); while placing a block, end the placement; in Select, the canvas menu; in a move or rotate, cancel |
| Shift+right-click | In Select, set the coordinate base to the straight line, wall or block copy there (on it again, or on nothing: clear it); Preferences → Input turns this off |

## Dimensions

| Key | Does |
|---|---|
| Chain mode: click entities in a row | Each click dimensions from the one before, all on one line; Esc, Enter or right-click ends; Ctrl+Z takes back the last |
| Along wall mode: click a wall, then beside it | A row of dimensions along that side of the wall, through every jamb |
| Along wall mode: Shift+click more walls in line | Dimension them together, in rows: every jamb, the walls, the overall |
| Angle (3 points) mode: click the corner, then a point on each side | The angle about the corner, up to 360°; click inside it to place it, or outside for the other way round |
| Shift+click (after a horizontal or vertical dimension) | Chain dimensions along the row; B switches to baseline |
| Double-click a dimension | Edit its value |
| Drag a dimension | Move its label |

## Mouse

| Key | Does |
|---|---|
| Double middle-click | Zoom to fit |
| Middle drag | Pan |
| Scroll / pinch | Zoom at the pointer (two fingers on a trackpad pan) |
| Drag a panel's tab | Onto the canvas to float it, or onto either side to dock it |

## Sheet preview

| Key | Does |
|---|---|
| V | Add a view, by its region in the model |
| Shift+F | Fit the sheet |
| Shift/Ctrl+click, drag a box | Pick several views |
| Ctrl+A | Pick every view on the sheet |
| Arrow keys | Nudge the picked views 1 mm of paper; Shift+arrow, 10 |
| Delete or Backspace | Take the picked views off the sheet (they stay in the drawing) |
| Esc | Cancel the Note or Dimension tool, then let go of a picked annotation or several picked views (it never leaves the sheet) |
| Ctrl+PgDn / Ctrl+PgUp | The next or previous canvas tab (the model, then each sheet) |

<!-- END commands -->

Units work in typed values: `25mm`, `2in`, `3"`, `1'-6 1/2"`, `30deg`. Bare numbers use the
display unit.

In a move or rotate (G, R): click or Enter places, Esc or right-click cancels. While a
dialog or window is open (Preferences, Drawing settings, Check sketch, an import…), the
canvas takes no keys: Delete, Ctrl+Z and the tool keys wait until it is closed. Beside
**Sheet setup**, undo and redo still work (in one of its text fields, they undo the typing).

The view settings (Shift+G, Shift+C, Shift+Alt+W, Alt+D…) each say in the status bar what they just
did.

On the canvas, with a view's crop picked: Delete deletes the view (asking first if it's on a
sheet), Esc lets it go.
