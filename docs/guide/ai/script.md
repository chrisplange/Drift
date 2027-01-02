# Drift scripts

A Drift script describes a drawing the way you would describe it to a colleague: rooms and
their sizes, walls and their thickness, a door centred in a wall, a grid of columns. Names
take the place of ids. Drift's solver makes the geometry exact, and the drawing stays
parametric: change a variable later and everything tied to it follows.

AI assistants write scripts through the `run_script` tool of Drift's MCP server (see
[Drawing with AI assistants](assistants.md)). A script is one undo step, and all or nothing: if any
line fails, nothing changes, and the error says which line it was and how Drift read it.

```
# A bedroom with a door and a window
scale 1:50
let W = 3.6 m
let D = 1.25 * W
room bed W x D at 0,0 walls 200 fixed
door d1 900 in bed.south centred
window w1 1200 in bed.north offset 600 from bed.nw
label bed "Bedroom"
hatch bed.walls ANSI31
```

Run it again with only `let W = 4 m` and the room widens; the door stays centred and the
window stays 600 from the corner.

## How it's written

- One statement per line. `#` starts a comment. End a line with `\` to carry on on the next.
- Statements start with a word (`room`, `door`, `dim`). Most then name what they make:
  `room bed …` makes `bed`.
- Add `on <layer>` to the end of a statement to put just that statement on a layer.

### Values

| Written | Means |
|---|---|
| `3600 mm`, `360 cm`, `3.6 m`, `3.6m` | 3600 mm |
| `12'6"`, `12' 6"`, `12'-6"`, `12 ft`, `150"`, `6 1/2"` | feet and inches |
| `3600`, `36` | a plain number: in the drawing's unit |
| `30°`, `30 deg` | an angle |
| `W`, `W/2 + 100`, `1.25 * W`, `(W - 2*T) / 3` | expressions of variables |
| `W^2`, `sqrt(A)`, `min(W, 4 m)`, `hypot(a, b)` | powers and functions: `sqrt`, `abs`, `min`, `max`, `hypot`, `round`, `floor`, `ceil`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2` |

A plain number is in the drawing's unit, as when you type it into Drift: millimetres in a
metric drawing, inches in a feet-and-inches drawing (`door d1 36 in bed.south` is a 36"
door there). The same goes for a plain number added to or taken from a length: `W/2 + 6`
adds 6 inches in a feet-and-inches drawing. So does a plain number beside a length in `min`, `max`, `hypot` and `atan2`. Multiply
and divide by plain numbers as usual.
Write the units whenever a script might run in a drawing with other units: a script written
for millimetres, run in a feet-and-inches drawing, comes out 25.4 times bigger. Every result
says which unit plain numbers were read in (`plain_numbers_in`).

A door, window or opening under 300 mm wide still runs, but the result warns about it, since it is
most likely a unit slip.

A size you write in a statement (`4200 x 3600`, `r 225`, `= 3.6 m`) becomes a driving
dimension. It keeps its text, so `W/2` stays tied to `W`. Positions (`at 0,0`,
`from 0,0 to 8 m,0`) are only rough: they show the solver where to start. A position can
also be a named point, like `bed.ne`, and then the shapes share that point.

## Statements

### Scale

```
scale 1:50                 # or scale 1/4" = 1'-0"
```

The scale the drawing is to be read at, written first, before anything is drawn. Dimensions, arrows and text are sized for
it, so they are readable on paper and beside each other; the drawing itself stays full size.

A new drawing is at 1:1, where a house plan's text is far too small to read. If a script with
text or sizes starts a new drawing and sets no scale, Drift takes the standard one at which the
drawing fits a letter or A4 page, and the result says which (`scale`). In a drawing that has
anything in it, it only warns.

### Variables and layers

```
let W = 3.6 m              # a length (from its units)
let N = 4 number           # `number` or `angle` for other kinds
layer Walls color #333333 weight 0.5
layer Grid color #c03030 line center    # continuous, dashed, hidden, center, phantom
on Walls                   # new geometry goes on Walls from here on
```

`let` of a variable that exists changes it.

A door or window goes on its wall's layer unless `on` says otherwise. The cut in the wall is
always on the wall's.

### A plan's layers

```
layers plan                # or layers plan aia
```

Makes the layers of a floor plan, and puts what follows on them by what it is. Nothing else changes, and
no `on` is needed.

| What | `layers plan` | `layers plan aia` | Line weight |
|---|---|---|---|
| Walls | Walls | A-WALL | 0.50 mm |
| Doors | Doors | A-DOOR | 0.25 mm |
| Windows | Windows | A-GLAZ | 0.25 mm |
| Kitchen cabinets | Fixtures | A-FLOR-CASE | 0.18 mm |
| Appliances, water heaters, furnaces | Fixtures | A-FLOR-APPL | 0.18 mm |
| Plumbing fixtures | Fixtures | P-FIXT | 0.18 mm |
| Furniture | Furniture | A-FURN | 0.18 mm |
| Lights | Lighting | E-LITE | 0.18 mm |
| Labels | Text | A-FLOR-IDEN | 0.25 mm |
| Text | Text | A-ANNO-NOTE | 0.25 mm |
| Grids (made with the first) | Grid | S-GRID | 0.18 mm |

- The `aia` names follow the AIA's CAD Layer Guidelines. Editions differ, so check them against your office's own.
- A layer the drawing already has by that name is used as it is.
- It sorts what follows in that script only. Write it in each script that adds to the plan.
- `on` still wins: at the end of a line for that line, or as a line of its own from there on, until
  `layers plan` is said again (what isn't sorted then goes on the layer that was current before).
- A wall that joins one already in the drawing goes on that one's layer, since walls on two layers have a line
  between them. The result notes it, and any wall it is still parted from. Nothing new goes on a locked layer.
- Lines, shapes, fills and blocks of your own stay on the current layer, which in a new drawing is beneath
  the plan's. So a fill for a floor is under the furniture, and one to be seen on a table needs `on Furniture`: the result
  warns about a fill that is hidden under a piece.
  Dimensions have no layer in Drift.

### Rooms

```
room bed W x D at 0,0 walls 200 fixed
room bath 2400 x D right of bed walls 200
```

`W x D` is the size of the room's outline, which is its inside size with the default `walls T`
(or `walls T outside`): walls of thickness `T` outside the outline. `at` is where the
outline's lower-left corner goes, and `fixed` pins it there. Write `walls T inside` for walls
inside the outline (the room inside is then `W − 2T` by `D − 2T`), or `walls T centre`
for walls centred on it (the outline is then drawn as a centre line).

`right of`, `left of`, `above` and `below` place a room against another one, lined up with
that room's bottom (or left) side. The rooms share the wall between them: no second wall is
drawn. The new room also shares any other wall it lies against, so a bathroom to the right of
one bedroom and above the living room uses both their walls. Where a shared wall stops short of
the new room's corner, it is carried on.

A size that already follows from the shared walls isn't set again. The result lists it under
`skipped`.

### Walls and openings

```
wall w1 from 0,0 to 8 m,0 thick 200            # centred on the line (the default)
wall w2 from 0,0 to 0,6 m thick 200 left       # left or right of the line, as drawn
wall w3 from 8 m,0 to 8 m,6 m thick 200 length 6 m fixed   # length as a dimension; pinned
door d1 900 in bed.south centred
window w1 1200 in bed.north offset 600 from bed.nw
opening o1 W/3 in w1.left offset 1 m from grid.B
door d2 800 in bed.west centred hinge left swing out
```

Walls from `wall` and `room … walls` are the Wall tool's walls ([Walls](../tutorials/14-walls.md)).
They join where they meet, take a thickness that can follow a variable, and come filled. A
wall that starts or ends on another wall, at its face or in it, joins it (it runs on to that
wall's centreline); so does one that starts at another's end (`from w1.end`).

`door` and `window` put in the library's symbols ([Openings](../tutorials/15-openings.md)).
`opening` is a plain cut. The width is the door or window itself: the cut in the wall is wider
by its frame, as the sizes in the library are. A door too wide to be a single one is double.

A door swings into the room you name and hinges on the side nearer a corner. To choose, add
`hinge left` or `hinge right` (as seen from that room, facing the wall) and `swing in` or
`swing out`.

`centred` keeps an opening in the middle of the wall however the wall changes. `offset X from P`
sets its nearer jamb `X` from a corner or a line. From a corner of its own wall, it follows
that corner.

#### What walls follow

Walls and openings relate only to other walls and openings. So:

- A door set out from a grid line, or from a corner along a shared wall, goes in the right place but doesn't follow it. The
  same goes for a room or wall placed at a point that isn't a wall's. The result lists these
  under `notes`.
- A relation or a driving dimension between a wall and a grid line, a point or a drawn line
  fails, and the error says why. `dim … ref` still measures between them.
- `centred` in a wall shared with a longer one is centred on this room's part of it, as it is
  now.

### Grids and arrays

```
grid cols A..E every 6 m length 30 m at 0,0 fixed
grid rows 1..4 spacing 6 m, 7.5 m, 6 m length 24 m at 0,0
circle col r 200 at 0,0 fixed
array cols of col 5 x 6 m, 4 x 6 m        # 5 along x, 4 rows up
array studs of col 4 x 1 m up             # 4 up the y axis
array posts of col 4 by 1 m,0             # 4 in all, each moved by (1 m, 0)
array ring of col 8 around 0,0 angle 180  # 8 spread over 180°
line road from 0,-10 m to 100 m,-10 m
circle lamp r 150 at 0,-9 m
array lamps of lamp 6 along road          # 6 in all, evenly along a curve
rect sign 600 x 100 at 0,-12 m
array signs of sign 50 x 25 m along road level   # every 25 m, as many as fit, not turned
```

Grid lines are centre lines. They print dash-dot, but they don't split rooms into separate
areas. Each one is labelled at its end. Write `every S` with a variable `S` to change the
spacing in one place later.

An array follows its original: change that and every copy changes. A variable used in a count, a
spacing or an angle goes on driving it (a count's must be a `number`: `let N = 4 number`); the two
numbers of `by` are placed as they come to. In an array written as `count x spacing`, the spacings of a
single circle are shown as dimensions. `along` takes a curve and those that share its end points.
The result's `arrays` lists each array's id; `edit_array` changes one later, and it is an array like
any other in Drift (pick a copy to see its settings).

Copies of an array can't be related, dimensioned or cut one by one. So where a later line of the
script uses one (`dim d cols[3] = 450`, `line l from cols[2].center to 0,0`), or uses up the original
(`block`, `trim`, `explode`), the copies are plain geometry instead, and `notes` says which line.
`cols[1]` is the original, and can be used either way. The copies of points, walls and what else
can't be arrayed that way, and more than 2000 copies, are plain too, as are those of an array that ends in `plain`
(`array holes of hole 5 x 45 plain`). Then only copies of a single circle or point written as
`count x spacing` are held in line and at that spacing; the others are placed once.

### Plain geometry

```
point p at 0,0 fixed
line l from p to 4200,0 length 4.2 m
polyline site (0,0) (30 m,0) (30 m,20 m) (0,20 m) closed
rect r 4200 x 3600 at 0,0            # `centred at` for the centre; `about` for no dimensions
circle c r 225 at 1 m,1 m            # or `d 450`
arc a centre 0,0 from 1000,0 to 0,1000     # counter-clockwise
construction line axis from 0,0 to 0,10 m  # `construction` before any of these
```

### Relations

```
parallel a b
perpendicular a b
equal a b c
collinear a b
tangent a c
concentric c1 c2
coincident p q
horizontal l
vertical l
horizontal p q          # two points level
symmetric p q about axis
midpoint p of l
on p c
fix p at 0,0
```

A relation that's already true is skipped, and the result says so.

### Dimensions

```
dim bed.south = 3.6 m
dim bed.sw to hall.se = 8 m horizontal     # or vertical; aligned without either
dim p to grid.A = 1200                     # a point to a line
dim r col = 225
dim d col = 450
dim angle w1.left w2.left = 90°
dim angle p to q at o = 60°                # about o, counterclockwise from p to q, 0 to 360°
dim bed.north ref                          # shows the size; doesn't drive it
```

### Dimensioning a plan

```
dim plan                   # rows on every side; or `dim plan south west`
dim bed                    # bed's clear width and depth, inside it
```

`dim plan` puts up to three rows outside the building on each side: its doors, windows and openings, then
its walls, then the whole. A row that would say what another does is left out.

- Openings are measured from jamb to jamb. That is the cut in the wall, which is wider than the door by its frame.
- Walls inside are measured to their faces. Their thickness, and a step where a thin wall goes on from a thick
  one, are given only where there is room.
- The rows go beyond doors that open out and window sills. They only measure, and follow the walls.
- The sizes this script's `room` and `wall` lines were given are hidden where there are rows that way. They still
  drive. Sizes from before stay, and the result lists them. For a room the rows don't reach, use `dim`.
- Grid lines aren't measured, and rows don't keep clear of them, nor of another building close by.
- It dimensions the buildings the script's walls are part of, or all of them in a script that draws no walls.
- Outside walls that are curved or at an angle aren't measured along, and the result says so. A side that ends in a
  curve has no overall size.
- Said again, it adds nothing. If the plan has changed since, the old rows stay and the result lists their ids:
  delete those first.

`dim bed` takes a room of the same script. Its two dimensions go where they cross as little as they can. Where the room was drawn
with that size, it is that dimension that shows, so typing into it changes the room.
A room too small for a number at the drawing's scale goes without it, and the result says so.

A script with `dim plan` that starts a new drawing has it drawn by architectural practice: ticks, smaller
text and no brackets. A drawing with anything in it keeps its own style, and the result says so if that puts
the numbers in brackets.

Both go in after the rest of the script, before the labels, which keep clear of `dim bed`'s.

### Text, fills and hatches

```
label bed "BEDROOM 1"              # near the middle of the room, clear of what is in it
label hall "HALL" centred          # in the middle, whatever is there
text "N" at 0,12 m align centre angle 90
text "PLAN" at 0,-2 m height 400   # a size of its own, full size
hatch bed.walls ANSI31 scale 2 angle 45   # what the room's own walls are filled with
fill bed #f0f0f0 opacity 0.5
```

A room's label goes as near the middle of the room as it can without covering furniture, door swings,
walls, lines, closed shapes or other text. Labels go in after the rest of the script, so a `label` line can be
anywhere in it. In a room that walls divide, it goes in the largest part. If nowhere is clear, it goes
where it covers least, and the result warns. A name too long for one line is set on two, or a word to a line. Of dimensions, only those of `dim bed` are kept clear of. The label stays where
it is if the room or its furniture changes later. A `label` on any other shape is in its middle.

### Trimming one shape by another

```
trim slab inside bay      # remove the pieces of slab that lie inside bay
trim bay outside slab     # remove the pieces of bay that lie outside slab
```

`inside` and `outside` say **what goes**. The second shape must be closed. Only its curves
cut the first, so a line drawn across both doesn't add pieces. It works as the Trim tool
does, piece by piece, so the pieces left keep their ids and relations. Two shapes trimmed
into one outline keep one fill, the top one's.

Two lines give the usual combinations:

| Want | Lines |
|---|---|
| Union | `trim A inside B`, then `trim B inside A` |
| Notch (A minus B) | `trim A inside B`, then `trim B outside A` |
| Overlap only | `trim A outside B`, then `trim B outside A` |
| A hole | nothing to trim: draw B inside A (a shape inside another is a hole in its fill) |

The second line works even though the first left A open: "inside A" means inside A as it
was before this script first trimmed it. After a trim, a name stands for what is left of
it, including the pieces trims cut off its sides.

- A piece held by a dimension that would no longer hold isn't trimmed. You get a warning,
  and the rest goes ahead. A `rect`'s sizes are measured between its corners, so they don't
  stop a trim.
- If nothing lies on that side, that's a warning, not an error.

```
rect slab about 6 m x 4 m at 0,0
circle bay r 1.2 m at 6 m,2 m
trim slab inside bay
trim bay inside slab
fill slab #f0f0f0
```

### Loops and conditions

```
let N = 5 number
let S = 1.2 m
for i in 1..N
  rect post{i} 90 mm x 90 mm at (i-1)*S,0
  if i = 1
    fix post1.sw
  else
    dim post{i-1}.sw to post{i}.sw = S horizontal
    horizontal post{i-1}.sw post{i}.sw
  end
end
```

`for` runs the lines up to its `end` once for each number of a range, both ends included. `by` sets
the step: `0..2.4 by 0.6`, or `10..1 by -1`. In a value, the loop's variable is that number. In a name,
or in quotes, put it in braces (in quotes, other variables beside it can go in braces too): `post{i}`, `post{i-1}`, `"ROOM {i}"`. Each turn has to give what it
makes a name of its own.

`if`, with any number of `else if` and an `else`, runs the lines of the first condition that holds.
Conditions compare with `=`, `!=`, `<`, `<=`, `>` and `>=`, and join with `and` and `or`. A yes/no
variable is a condition by itself. A plain number compared with a length is in the drawing's unit.

Loops and conditions are worked out once, when the script runs, from the drawing's variables and the
`let` lines before them. Dimensions made in a loop follow their variables as always, but changing `N`
later doesn't add a post: for copies that follow a count, use an `array`.

A script can come to 2,000 lines with its loops written out, and one with loops is given up after 10
seconds, as Drift waits while it runs. (In a new drawing, a `scale` line first saves it being tried once
to find a scale.) That is some hundred shapes with dimensions. Either way nothing
is changed.

### What you have picked

`selection` is what you have picked in Drift when the script runs, so you can pick some lines and ask
for a script that works on them:

```
equal selection
for l in selection
  horizontal l
end
```

| Written | Means |
|---|---|
| `selection` | the curves picked, or the points if no curve is |
| `selection.curves`, `selection.points`, `selection.copies` | only those; `copies` are copies of blocks |
| `selection[2]` | one of them |
| `selection[1].start` | its `.start` or `.end`, or the `.center` of a circle or arc |
| `selection.count` | how many there are |

They come in the order they were drawn, not the order you picked them. If nothing is picked, the
script fails and says so. It needs the drawing open in Drift, with the AI link on.

### Existing geometry

```
use e12 as north_wall
use e40, e41 as stair       # stair[1], stair[2]
```

Raw ids such as `e12` also work wherever a name does.

### Blocks

```
line seat from 0,0 to 500,0
line back from 0,0 to 0,800
block chair of seat, back base seat.start   # Make block
place c1 chair at 2 m,0 angle 90            # a copy, turned 90°
place c2 chair at 4 m,0 mirror scale 0.5    # mirrored left to right, half size
explode c1                                  # c1 is curves again: c1[1], c1[2]
dim c1[1] ref                               # later lines can use them
```

`block` makes a block of the shapes, as **Make block** does: they become the block, and a
copy of it takes their place (`chair.copy`). Their names are gone after that line, and their
relations and dimensions go with them: a block's curves are rigid. `base` is the point a copy
is placed by; without it, it's the middle of the shapes. The block is named after the
statement, so `chair` must not already be a block in the drawing.

`place` puts a copy with the block's base point `at` a position or a named point, turned
`angle` counter-clockwise, mirrored left to right (before turning) and `scale` times its
size. The block can be one made earlier in the script, or one in the drawing, by its name
or id (`place c3 Door at 0,0`, `place c3 b2 at 0,0`).

A copy isn't solved and takes no relations or dimensions. Its name is for `explode`:
`explode c1` turns it back into ordinary curves, and from then on `c1[1]`, `c1[2]`, … name
those curves, so later lines can tie them in. `explode c1 to group` makes them a group
named after the block. `explode chair.copy` explodes the copy `block` left in place, and an
id from an earlier script (`explode i5`) works too. The block stays, for other copies.

### Furniture and fixtures

```
place queen "Bed Queen" against bed.north
place n1 "Nightstand" right of queen
place wc "Toilet" against bath.east offset 450 from bath.se
place sink "Sink base double door" against kitchen.south centred
place dw "Dishwasher" right of sink
place base "Base cabinet single door" right of dw with Width = 18 in, Swing = 45
place t1 "Dining table 6 seats" in dining
place sofa "Sofa" at 2 m,3 m angle 90
```

A name in quotes is a piece of the built-in library ([Blocks](../tutorials/07-blocks.md)):
kitchen, bath, furniture, lighting, laundry and utility, each to its real size. Loose names work:
`"Bed Queen"`, `"queen bed"`. Where a family comes in metric and US sizes, you get the
drawing's. A name without a size gives the family's first. Kitchen cabinets and appliances have no list of
sizes: `with` says a `Width`, a `Depth`, and how far the doors `Swing` (`Open = no` shuts them,
`Knob = no` hides the knobs; for a sink base, `TwoBowls = yes`; appliances
have a `Handle` in place of a `Knob`, and a dishwasher's and a range's door drops down, with no `Swing`). Their open doors don't count as their size, so a run of them touches. The result says what each name
got (`from_library`). If a name could be several things (`"Table"`), the error lists them. If the drawing has a block
of its own with that piece's name, the error says so: place yours by its id, or rename it. Doors and windows aren't
among them: use `door` and `window`.

| Written | Puts it |
|---|---|
| `against bed.north` | with its back to that side of the room, facing in, in the middle (`centred`) |
| `against bed.north offset 600 from bed.nw` | with its nearer edge 600 from the corner or line, toward the middle of the wall. From another wall's face it goes to the side that face looks to; from a jamb (`d1.start`), away from the opening |
| `right of queen`, `left of queen` | beside another piece, backs in line; right and left are as you face the wall. `gap 50` leaves a space |
| `in kitchen` | in the middle of the room |
| `at 2 m,3 m` | with its base point there |

`against` also takes the face of a wall (`w1.left`) or one piece of a side (`bed.south[1]`), and works for blocks of your own. Only `at`
and `in` take an `angle`.

The result warns about a piece that overlaps another, goes into a wall, or stands in a doorway or a
door's swing. The piece is placed all the same. Chairs may go under tables and desks, and lights and
wall cabinets above anything.

Pieces stay where they are put if a room changes size later.

### Blocks and files

Blocks go to files and come from them:

```
save chair to "chair.drift"                 # or .dwg, .dxf: its plain shape
save bed to "queen.dxf" type "Queen"        # as one of its types
insert sofa from "sofa.drift"               # the whole drawing, or its one block
insert stool from "bar.drift" block "Stool" # a block the file has
insert site from "site.drift" linked        # a block that follows its file
place s1 sofa at 0,0
```

`insert` names a block, not a copy: `place` it. The files are written once every line has
worked, so a script that fails, or is only checked, writes none.

## Names and parts

| Made by | Parts |
|---|---|
| `line` | `.start`, `.end` |
| `polyline` | `[1]` … (its segments), `.start`, `.end`, `.inside` |
| `rect`, `room` | sides `.south .east .north .west` (or `.bottom .right .top .left`), corners `.sw .se .ne .nw`, `.width` (the south side), `.depth` (the west side), `.inside` |
| `room` with walls | also `.outer.south` … `.outer.nw` (the outside face), and `.walls` |
| `wall` | faces `.left` and `.right`, the points it starts and ends at `.start` and `.end`, and `.axis` when centred |
| `door`, `window`, `opening` | jambs `.start` and `.end` |
| `grid` | one per axis: `grid.A`, `grid.3` |
| `circle` | `.center` |
| `arc` | `.center`, `.start`, `.end` |
| `array` | `[1]` (the original) … `[n]`; a circle's copies have `.center`: `cols[3].center` |
| `block` | `.copy` (the copy that took the shapes' place), for `explode` only |
| `place` | none: the copy's name is for `right of`, `left of` and `explode`; once exploded, `[1]` … `[n]` are its curves |

North is up (+y). A side runs from corner to corner counter-clockwise: south from `sw` to
`se`, north from `ne` to `nw`. A side that is another room's wall runs as that wall does. Once an opening cuts a side, or another wall meets it, the pieces are `bed.south[1]`,
`bed.south[2]` and so on. `bed.south` itself still means the whole side.

Names last for one script. The result lists every name with its id (`"bed.south": "e5"`), so
a later script can pick them up with `use e5 as bed_south`, or put a door in that wall with
`door d3 900 in e5`. Walls have ids like `w1` and openings like `o3`.

## Errors

Errors give the line, a marker under the mistake, how Drift read the statement, and a way to
fix it. Nothing is changed.

```
line 2, column 19: room bed has no part `sout` (did you mean `south`?). Its parts: south, east, …
  2 | window w1 1200 in bed.sout offset 600 from bed.nw
    |                   ^^^^^^^^
Nothing was changed.
```

```
line 3: dimensions[0]: already implied by existing constraints: …
  2 | room bed W x 4 m at 0,0 walls 200 fixed
  3 | dim bed.south = 4 m
  meant: make the length of bed.south 4 m
  something earlier already sets this size: change that dimension or its variable instead, or add `ref` to show this one only
Nothing was changed.
```

## The `run_script` tool

| Argument | Meaning |
|---|---|
| `script` | The script. |
| `check` | Run it and report the result, then keep nothing: a dry run. |
| `explain` | Also return the tool calls it made, as `batch` takes them. |
| `render` | Attach a picture of the result. |

The result lists every name's id, the drawing's scale, how each line was read, any relations skipped as already
true, warnings (such as a door only millimetres wide, or a bed in a door's swing), notes on what is placed but not held,
each room's area, and the sketch's
degrees of freedom.
