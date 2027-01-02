# Drawing with AI assistants

Drift comes with an MCP server, `drift-mcp`. With it, Claude (in Claude Desktop or Claude
Code) and other assistants that speak the Model Context Protocol can create and edit Drift
drawings. Turn on Drift's AI link and the assistant works on the drawing open in your
window: you watch each change as it is made, and can step in at any point. Without it, the
assistant works on `.drift` files of its own.

The server works the way Drift does. The assistant sketches rough geometry, then states what
it means: walls parallel, this side 3600, the door centred. Drift's solver then makes the
drawing exact. It stays parametric, so a dimension you change later still drives it. The
assistant also checks its own work. It can render the drawing to a picture and analyse it
for degrees of freedom, conflicts, open ends and room areas, then fix what's wrong.

## Where the server is

`drift-mcp` comes with Drift, next to the Drift program:

| Drift from | `drift-mcp` is at |
|---|---|
| The Windows installer, for you only (the default) | `C:\Users\you\AppData\Local\Programs\Drift\drift-mcp.exe` |
| The Windows installer, for all users | `C:\Program Files\Drift\drift-mcp.exe` |
| The Windows zip | `drift-mcp.exe`, in the `Drift` folder you unpacked |
| The macOS disk image | `/Applications/Drift.app/Contents/MacOS/drift-mcp` |

Replace `you` with your user name, and the folder with yours if you installed somewhere
else. Drift shows the path in **Edit → Preferences… → Updates & Labs**, under **Labs**,
and **Copy Claude Desktop config** there copies a ready-made config for Claude Desktop. The
config it copies lets the server use files in your Documents folder only. You don't run the server yourself: the assistant starts it. It needs no GPU (its
pictures are drawn on the CPU), and updating Drift updates it too. To check it's there,
run it from a terminal with `--version`.

Options:

| Option | Meaning |
|---|---|
| `--root <folder>` | Only read and write files inside this folder. Relative paths the assistant gives are taken from here. Recommended. |
| `--open <file.drift>` | Start with this drawing open. |
| `--no-link` | Never work on the drawing open in Drift, only on files. |

## Connecting Claude Desktop

Open Claude Desktop's settings, then **Developer → Edit Config**. This opens
`claude_desktop_config.json`: on Windows it is in `%APPDATA%\Claude\`, on macOS in
`~/Library/Application Support/Claude/`. Paste what Drift's **Copy Claude Desktop config**
copied: if the file already has servers under `mcpServers`, add Drift's entry next to them.
Or write it yourself. On Windows:

```json
{
  "mcpServers": {
    "drift": {
      "command": "C:/Users/you/AppData/Local/Programs/Drift/drift-mcp.exe",
      "args": ["--root", "C:/Users/you/Documents/Drawings"]
    }
  }
}
```

In JSON, write Windows paths with forward slashes, as here, or double each backslash
(`C:\\Program Files\\Drift\\drift-mcp.exe`). On macOS:

```json
{
  "mcpServers": {
    "drift": {
      "command": "/Applications/Drift.app/Contents/MacOS/drift-mcp",
      "args": ["--root", "/Users/you/Documents/Drawings"]
    }
  }
}
```

Restart Claude Desktop. Drift's tools then appear in the tools menu of a new chat.

## Connecting Claude Code

From a terminal, in the project where you want to use it. On Windows:

```bash
claude mcp add drift -- C:/Users/you/AppData/Local/Programs/Drift/drift-mcp.exe --root C:/Users/you/Documents/Drawings
```

On macOS:

```bash
claude mcp add drift -- /Applications/Drift.app/Contents/MacOS/drift-mcp --root ~/Documents/Drawings
```

Add `--scope project` to share it with everyone working on the project. That writes it to
`.mcp.json` at the project's root, in the same format as Claude Desktop's config:

```json
{
  "mcpServers": {
    "drift": {
      "command": "/Applications/Drift.app/Contents/MacOS/drift-mcp",
      "args": ["--root", "."]
    }
  }
}
```

Everyone who shares it needs Drift installed in the same place. `claude mcp list` shows
whether it connected.

## Working live in Drift

1. In Drift, open **Edit → Preferences… → Updates & Labs** and tick **Let AI assistants edit the
   open drawing**. The status bar shows **AI link on**.
2. Ask the assistant to work on your drawing. When it connects, the status bar shows
   **Assistant connected**.

What happens then:

- **AI Assist** in the Simplify and Reduce to outline panels hands a clean-up you aren't happy
  with to the assistant. Drift keeps what was tried and gives it to the assistant with its next
  call; you paste the few words Drift copies into the assistant's chat and say what you want
  different. Nothing reaches the assistant until you do.
- Each change appears in the window as it is made. What the assistant just drew is
  selected, so you can see it.
- Every change is one undo step, listed as "Assistant: add dimensions" and so on, mixed in
  with your own. Undo one and carry on drawing.
- You can keep working while it works. A call that arrives while you're in the middle of
  an edit (dragging, say) waits until you finish.
- The assistant can see what you have picked, the part of the drawing on your screen (or the
  sheet), and the tool in your hand. So pick two lines and say "make these equal", or zoom to a
  corner and ask what's wrong here. It sees them when it asks, which it does when you speak to
  it; it isn't watching in between. What it draws next takes the place of your picks.
- It can also see what you changed since it last asked: your steps, what they added, changed and
  deleted, and anything you undid, its own steps included.
- It can propose a change instead of making it: ask it to show you first. What it would draw
  shows over the drawing in green, what it would take away dashed in red, and a panel counts what it adds,
  changes and deletes. Fills, dimensions, notes and settings are counted but not drawn there, and the
  panel names any file it would write.
  **Accept** makes it, as one undo step; **Reject** leaves the drawing as it was. Nothing is
  changed before that. If you edit the drawing meanwhile, **Update preview** shows what the change
  would do now. The assistant hears your answer with its next call, so tell it to go on. To have
  it always ask, tick **Show me changes before they are made** under the AI link's preference.
- The assistant works on the drawing in front. If you switch to another tab while it is
  working, its next call is refused and changes nothing: it is told which drawing is in front
  now, and carries on there only by calling again. (`user_context` only looks, so it is answered,
  and says that you switched.) Every answer it gets names the drawing it
  is about.
- A drawing the assistant starts or opens gets a tab of its own. Yours stays open as it was,
  unsaved changes included. It saves only when asked, with Drift's own save.
- Click **Assistant connected** to disconnect it, or untick the preference to turn the
  link off.

With several Drift windows open, the assistant works on the one you used last. If that
window closes while the assistant is working, its next call fails. It then reconnects or
goes back to files, rather than carrying on somewhere else. The assistant can check which
drawing it is on with the `drift_link` tool, and switch between the window and its own
files.

The link is for Drift on Windows and macOS, not the web version. To keep the server
away from your open drawings altogether, start it with `--no-link`. If it's started with
`--open <file>`, it begins on that file instead of the window.

## What the assistant can do

| Tools | For |
|---|---|
| `new_drawing`, `open_drawing`, `save_drawing`, `drawing_info` | Files and an overview: units, scale, layers, variables, how many notes there are and where, degrees of freedom. |
| `propose` | Showing you a change over the open drawing, to accept or reject, instead of making it. |
| `user_context` | Working live in Drift: what you have picked, what is on your screen, the tool in hand, and what you changed or undid since it last asked. |
| `set_scale` | The scale dimensions and new text are sized for, such as `"1:50"` or `"1/4\" = 1'-0\""`. |
| `list_entities`, `list_constraints`, `measure` | Reading the drawing: ids, coordinates, lengths, relations, dimensions, and where each block copy is. |
| `add_geometry` | Points, lines, polylines, rectangles, regular polygons, circles, arcs, ellipses and Bézier curves. Shapes that share a point are joined. |
| `add_relations` | Horizontal, vertical, parallel, perpendicular, equal, tangent, concentric, coradial, collinear, coincident, symmetric, midpoint, point on curve and fix. |
| `add_dimensions`, `set_dimension`, `set_variables`, `remove_constraints` | Driving (or reference) dimensions, with values such as `3600`, `"3.6 m"`, `"12'6\""` or expressions of variables like `"W/2"`. An angle is between two lines, or about a point. `hidden` keeps one from being drawn; it still drives. One that every view cuts off at its crop says which views, and the region each would need. |
| `add_walls`, `set_walls`, `add_openings` | [Walls](../tutorials/14-walls.md) with their joins, fills and heights, and the doors, windows and openings in them. Drift scripts use these for `room`, `wall`, `door` and `window`. |
| `edit_array` | Changes an array made by `transform`, a script or in Drift: its count, spacing, length, direction, rows, center, angle or path; leaves copies out or puts them back; detaches it. |
| `move_point`, `transform`, `offset`, `trim_extend_split`, `fillet_chamfer`, `delete`, `set_construction` | Editing: move, rotate, scale, mirror; arrays that follow their original, in rows, grids, rings and along a path (or `plain` copies); offsets that follow their source; trim (also one shape by another), extend, split; fillets and chamfers, on several corners at once. |
| `layers`, `add_fill` | Layers and what is on them: curves, texts, fills, block copies and walls go onto a layer by id, and `reorder` puts a layer above or below another in the draw order. Solid fills and hatches. |
| `add_text`, `edit_text`, `list_texts` | Text: its words, font (`sans`, `mono` or a family in the drawing or on the computer; one that isn't there is refused), bold, italic, height, angle, alignment, line spacing and layer. `edit_text` changes only what it is given, on several texts at once. `list_texts` gives each text's place and the box its letters take up. `transform` moves, turns, scales and mirrors texts by their ids. |
| `notes` | Notes with leaders, sized on paper: in the model, where a leader to a point or curve follows it, or on a sheet, through a view or to the paper. They are listed with the box their text takes up, those you added yourself too, by sheet or by view. `align` puts several in one column, evenly spaced, and a note whose text changes keeps the edge it is lined up by. |
| `annotations` | The other drafting annotations: centre marks and centre lines, hole and chamfer callouts, ordinate dimensions, section and elevation marks (one linked to a view says what its flag reads, such as `2 / A-103`), grid lines, and level, coordinate and slope markers. |
| `views`, `sheets`, `sheet_dimensions` | Views of the model and the sheets that print: make a named view of a region at a scale and put it on a sheet in the same step, beside another with their floor lines and titles both in line; say what it shows, and leave single dimensions, texts or curves out of that view alone; place views on a sheet, move them and line them up by their frames or by a point of the model; add a sheet's own dimensions and move their lines. `render` with `sheet` returns a picture of the sheet as it prints. |
| `blocks` | [Blocks](../tutorials/07-blocks.md): make one from curves, place copies, explode a copy, and turn a group into a block or a copy into a group. See [Blocks](#blocks) below. |
| `library` | What the built-in block library has, with sizes, to furnish a plan. `blocks` and Drift scripts place its pieces by name, and warn about one that overlaps another, goes into a wall or blocks a door. |
| `import_file` | DWG, DXF, SVG, PDF or Illustrator, as geometry or as an underlay to trace, at a scale such as `"1:50"`. A DWG or DXF that says no unit is read in `unit` if given, or in inches if the file is set up for imperial drawing; the result says which and how big it came in. |
| `simplify` | Mending a drawing or block from another program: segmented curves become arcs and smooth curves, duplicates, overlaps and stray points go, gaps close, and symmetric halves come out the same. `import_file` does it as the file comes in with `simplify`: true, and `blocks` `insert_file` with `simplify`: true turns a faulty DWG or DXF into one clean block in a single call (`flatten`: true also puts it on one layer and drops the file's text labels). A block that was meant to be symmetric and was drawn a little differently on each side comes in exactly symmetric: one half is kept and mirrored (`keep` says which, `symmetric`: false leaves it as drawn). The closed areas come back numbered, with the numbers in the picture, so the assistant can tell which is which part; `blocks` `fill` then fills them by number (`fill`: `"silhouette"` makes the block hide what it is placed over), and an area's mirror twin gets the same fill. Each returns a picture of what changed. |
| `render`, `analyze` | Checking: a picture of the drawing, and its degrees of freedom, conflicts, open ends and closed areas. |
| `export` | PDF or SVG of the sheets, DWG or DXF (AutoCAD 2018, or R12 for laser cutters) of model space, with the sheets as layouts if asked (not R12), or a PNG. |
| `run_script` | A [Drift script](script.md): rooms, walls, doors, grids, arrays, relations and dimensions written by name, in one call. |
| `undo`, `redo`, `batch` | Every change the assistant makes is one undo step, and all or nothing: a call that fails changes nothing. `batch` makes several calls one step, a Drift script among them if need be. |
| `drift_link` | Which drawing the tools work on: the one in front in Drift, or the server's own. |

The renders mark up the drawing for the assistant. Curves are coloured by how well they are
defined: black when fully defined, blue when they can still move, red when constraints
conflict. Relations show as small green tags (H, V, //, L for perpendicular, =, CNR for a fillet's or
chamfer's corner, G1 for smooth and so on), and every curve is labelled with its id (`e12`). The assistant can then match what it sees to
what it lists.

Coordinates are millimetres with y up, whatever the drawing's display units. Angles are in
degrees, counter-clockwise. The exception is a value written as text, and Drift script (below): a
plain number there is in the drawing's display unit, as when you type it into Drift, also
when it's added to a length (`"W/2 + 100"` adds 100 inches in a feet-and-inches drawing). A
value given as a plain JSON number is always millimetres.

## Blocks

For a part that repeats (a desk, a door leaf, a fixture), the assistant draws it once and
makes it a block, as you would with **Make block**. The `blocks` tool does these, among others:

| `op` | What it does |
|---|---|
| `make` | Turns the curves it names into a block, with a name and a base point (the middle of the curves unless it gives one). One copy takes the curves' place. Fills the curves enclose go into the block. |
| `place` | Puts a copy of a block, named by id or by name, with its base point at a position. The copy can be turned by an angle, mirrored and scaled, and put on a layer. |
| `explode` | Turns copies back into ordinary curves. With `to_group` each copy becomes a group named after its block, as **Explode to group** does. |
| `from_group` | Turns a group into a block named after it, with one copy in its place, as **Make block from group** does. |
| `save_file` | Saves a block as a `.drift`, DWG or DXF file, as **Save block as…** does. Over a file that is there, a `.drift` keeps the old one as `.bak`. |
| `insert_file` | Brings in a `.drift`, DWG or DXF file as a block: the whole drawing, the block in it that `name` gives, or (with `simplify`) the one of its views that `view` gives, where a sheet holds a front, a side and a plan apart from each other; they are listed as `views`. With `outline` too, the drawing is reduced to its silhouette and the lines between its large parts, for a thing drawn in more detail than a block wants. It then places copies with `place`. With `link`, the block follows the file (a linked file). |
| `update_link` | Draws a block that follows a file again from the file as it is now, every copy in place. Refused, saying why, when something of the drawing's would be lost, unless `force` is given. |
| `unlink` | The block stops following its file and keeps what it has. |

`drawing_info` lists the drawing's blocks (with how many copies each has) and its groups.
`list_entities` lists the copies: each one's block, position, angle, scale, mirror, layer
and extent. A block has an id like `b1`, a copy `i5` and a group `g2`. `delete` removes a
copy by its id.

Each of these is one undo step, like every other change. Copies aren't solved: a copy sits
where it was placed and takes no relations or dimensions, and the curves that go into a
block lose theirs. While you are editing a block in place, the assistant's `blocks` calls
are refused until you finish.

Not through the assistant yet: moving or turning a copy that is already placed (it deletes
the copy and places it again), editing a block's curves in place (it explodes a copy,
changes the curves and makes a new block), and renaming or deleting a block. Drift
script has its own [words for blocks](script.md#blocks).

## Drift scripts

Rather than many separate tool calls, the assistant usually writes a short
[Drift script](script.md) and runs it with `run_script`:

```
let W = 3.6 m
room bed W x 1.25*W at 0,0 walls 200 fixed
door d1 900 in bed.south centred
```

The whole script is one undo step, and all or nothing. The geometry has names (`bed.south`,
`d1.start`) instead of ids, so the assistant makes fewer mistakes. If a line is wrong, the
error says which line, how Drift read it, and how to fix it, and nothing changes. You can
write scripts yourself too: ask the assistant to run one, or to show you the script it used.

Script walls are drawn as face lines with dimensions, and doors as gaps with jambs, not the
walls and doors of the Wall and Opening tools. To make them Drift walls, pick them and
choose **Build → Walls from lines** ([Walls](../tutorials/14-walls.md)).

## Example prompts

- "Start a new drawing at 1:50. Draw a 4200 × 3600 room with 200 mm walls. Make it fully
  defined, with the inside lower-left corner at the origin, and render it."
- "Open `flat.drift`. What's the area of each room? Is anything under-defined?"
- "Add a 900 mm door opening centred in the north wall of the bedroom, and dimension it
  from the corner."
- "Make the room width a variable W = 3600 and the length 1.25 × W. Then try W = 4000 and
  show me."
- "Import `site-plan.pdf` at 1:200 as an underlay on a layer called Site. Trace the
  boundary as a closed polyline and tell me its area."
- "Hatch the walls with ANSI31 and put the room names in the middle of each room."
- "Draw a 1600 × 800 desk, make it a block called Desk with its base point at the back left
  corner, and place six of them in two rows."
- "Export the drawing as a PDF on an A3 sheet."

For good results, ask for intent and let the assistant constrain it: "the walls are
parallel", "the window is centred", "these two rooms are the same width". This works better
than giving coordinates. Ask it to render and analyse before it finishes.

## Safety

- With `--root`, the server can't read or write files outside that folder, even when it
  works through the live link. Without it, it can use any file your account can.
- The live link is off until you turn it on. Drift then listens only on your own computer
  (localhost). It writes a random key to a file in your user data folder, and a program
  must show that key to connect, so only programs running as you can edit your drawing.
- The server only edits the drawing it has open, and every change can be undone. Nothing is
  written to disk until the assistant saves or exports, and it only writes the files it is
  asked to (and, on saving, the drawing's Blender profiles file when it has profile
  blocks, and its Blender link file when it is linked).
- A drawing from a newer Drift may hold things this version doesn't know. If saving would
  lose some of them, `save_drawing` saves nothing and says so; the assistant should ask you
  before it saves again with `anyway`. The same goes for a file that something else has
  changed since it was opened or last saved.
