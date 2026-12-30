# Reference: small-room interior elevation sheet

Study of one sheet from a real hospitality interiors set: 20 interior elevations of a
toilet-room group (4 corridor views + 4 single-occupant rooms x 4 views each). This is the
target look for the generated elevation sheet. Measured from the PDF vectors (PyMuPDF);
"pt" is PDF points on the printed sheet, inches (") are real-world.

Client-identifying content (names, address, initials, sign text, product names) is left out
on purpose. Finish codes are shown as drawn because the prefixes are industry convention.

## 1. Sheet facts

| Item | Value |
|---|---|
| Sheet | 36 x 24 in landscape (2592 x 1728 pt) |
| Scale | 1/2" = 1'-0" (1:24). **1 real inch = 3 pt.** Verified: 3x6 tile = 9 x 18 pt, 36" door = 108 pt |
| Scale notation | One sheet-wide scale in the title block ("SCALE: 1/2" : 1'"). No per-view scale text |
| Border | Single rectangle inset 18 pt (1/4") from trim, 0.283 pt, 24% grey |
| Drawing area | x 72 to ~2345 pt (1" left margin). Title block is a ~3" column on the right (x > 2380) |
| Views | 20, numbered 1-20 in reading order (left to right, top to bottom) |
| Rows | 4 rows. Every view in a row shares one floor line. Floor lines at y = 409, 809, 1212, 1626 pt from top, i.e. row pitch ~400-414 pt for 321 pt tall views |
| Gap between views in a room | 41-54 pt (about 5/8"), not uniform; hand-placed |
| Gap between rooms in a row | ~110 pt (1.5") |
| Extras on sheet | A boxed "hardware quantities" list (code, description, count) top right; red revision clouds with red notes; one bold cross-reference to a wall-section detail on another sheet |

Dimensions that sit outside a view frame (EQ strings above, junction-box heights at the
side) occupy the gaps, so the gap must be at least ~45 pt where a side dimension exists.

## 2. How the four views of one room are laid out

- Title pattern: `<Group> - <Room name> -  View N`, N = 1..4. Corridor: `<Group> - Hall Elevations - View N`.
- The four views sit side by side in one row in order View 1, 2, 3, 4 (one room wraps to the next row; hand layout, not a rule).
- **Order is clockwise as seen in plan**, standing inside the room: the wall drawn in View N+1 is the wall on the right-hand edge of View N. Checked from profiles: an object on the next wall shows in side profile at the right edge of the current view, and an object on the previous wall shows in profile at the left edge.
- Typical room (45" x 70 3/8"): View 1 = long side wall (toilet seen from the side, coat hook), View 2 = door wall (45" wide), View 3 = other long wall (lavatory, mirror, light bar), View 4 = back wall (toilet seen from the front).
- Accessible rooms start the sequence on a different wall (e.g. View 1 = the lavatory wall). So "View 1" is a per-room choice: the model needs a start-wall setting; default = wall to the left of the door wall.
- View widths seen: 45", 58", 63.9", 70.4", 105.1", 117.3", 126.1" (rooms); 60", 108", 335" (corridor). All views are 107" high (floor to ceiling); one corridor view is 103".
- Each view is a plain rectangle: wall width x ceiling height. **No cut poche, no floor slab, no ceiling thickness, no adjacent wall thickness.** The frame itself is the heaviest line.
- Wall jogs and returns show as extra full-height vertical lines inside the frame, with their own finish rectangles (e.g. a 25.5" wide pier tiled full height; an 18.8" return; a 2.75" strip at a corner drawn with stacked small tile).

## 3. What is drawn: object inventory

Heights are above finished floor (AFF). "c/l" = centreline.

### Finish zones (every room wall)

| Zone | Code drawn | Real size | Graphic |
|---|---|---|---|
| Base course | T-8 | 0 to 12" AFF, full wall width | Blank white band. Top edge is the bottom of the wainscot rectangle (0.709 pt) |
| Wainscot tile | T-11 | 12" to 45" AFF (33" = 11 courses of 3x6 tile) | Running-bond 6" x 3" tile, half-tile (3") offset, grey joints |
| Wainscot variants | T-11 | top at 36" on the wet/grab-bar wall of accessible rooms; steps up to 54" around a wall-mounted hand dryer (stepped polygon, 8 vertices) | same |
| Full-height tile | T-11 | 0-107" on a projecting pier | same pattern |
| Field above | WC-4 (wallcovering) | wainscot top to ceiling (62" typ) | Sparse random stipple, see style |
| Mirror field | GL-3 (glass/mirror) | whole wall above wainscot on the lavatory wall, 45" to 107" | Diagonal dotted hatch |
| Tile edge trim | TR-2 | at exposed tile edges and around the dryer step | No geometry; tag with leader only |
| Corridor base | PT-9 (paint) | 4" high baseboard, broken at doors | Plain rectangle 0.5 pt |
| Corridor field | WC-4 | above base | Left blank (no stipple) with boxed tag |
| Door, casing, arch infill | PT-10 (paint) | - | Blank, one tag per door |

Zone boundaries stop at door casings; the door and casing mask tile and stipple.

### Doors

| Element | Typical room | Accessible room / corridor side |
|---|---|---|
| Opening width (inside casing) | 32" | 36" |
| Casing | 2" wide, drawn as two concentric outlines | same |
| Casing outer size | 36" W x 98" to crown | 40" W x 98" to crown |
| Head | Semicircular arch: springline 80" AFF, inner radius = half opening (16" / 18"), crown 96" inside, 98" outside | same |
| Transom line | Horizontal at 80"; arch above is a fixed drywall infill | same |
| Leaf | 31" x 79.5" (1/2" gaps), plain slab | 35" x 79.5" |
| Lever | 3" dia rose + 6" x 1" lever, c/l 39" AFF, rose c/l 3.75" from leaf edge | same |
| Occupancy indicator | 3" dia circle with inner arc, c/l 43" AFF, directly above lever | same |
| Sign glyph on leaf | ~6.4" x 7.2" outline, centred on leaf, c/l ~65" AFF | same |
| Swing indication | None drawn | - |

Other doors on the corridor views: a flush concealed door (36" x 83", plain rectangle,
note "wallcovering on hidden door"); a pair of flush doors in a square-head frame with two
levers at the meeting stile; a 36" x 83" panel door with a hatched glazed upper light
(24" x 36.7"), a louvred lower panel (24" x 23.4", vertical slats at 3") and a pull.

### Plumbing fixtures

| Object | Size / position | Drawn as |
|---|---|---|
| Floor toilet with flush valve, side | ~28" projection, seat top 17.6" AFF, flush valve to 34" | Detailed manufacturer-style outline, white filled so it masks tile |
| Same, front | ~14.6" wide, bowl rim ~16.6", flush valve c/l on axis with 3.25" dia button to one side | same, with centreline |
| Wall lavatory, front | 20" W x 5" H rectangle, top (rim) 34" AFF | Plain white-filled rectangle |
| Same, profile on adjacent wall | 14.6" projection x 5" H, at the view edge | rectangle touching frame |
| Wall faucet + control | two concentric-circle pairs (2.4" and 1.9" dia), c/l 41.5" AFF = 7.5" above rim | circles |
| Faucet profile | 8" projection x 1.75" at 40.6-42.4" | rectangle |

### Accessories and hardware (HW- / ACC- codes)

| Object | Size | Mounting | Drawn as |
|---|---|---|---|
| Grab bar, side wall | 42" long, 1" bar, 2" dia end flanges | c/l 34.5" AFF; starts 12" from back wall | Two circles + bar, 0.5 pt |
| Grab bar, rear wall | 36" long | c/l 34.5" AFF; 12" to one side of toilet c/l | same |
| Grab bar, vertical | 18" long | bottom 40" AFF; 39.75"-40" from back wall | same, vertical |
| Grab bar seen end-on / in profile | 2" square at view edge + 2.9" stub | at 34.5" | small rect + stub |
| Toilet paper holder with shelf | 11" W x ~3.8" H | 18" AFF to underside; 8"-10" in front of bowl | detailed outline |
| Coat hook | ~1.3" dia | 48" AFF (accessible), 60" AFF (typical); 15" from door casing | small circle |
| Soap holder | 3" W x 5" H | 39"-44" AFF, beside faucet | rounded rect |
| Wall hand dryer | ~9.5" W x 15.5" H shield shape | underside 36" AFF; tile surround top 54" | outline with mitred tile frame |
| Baby changing station | ~22" W body, 30.5"-58.4" AFF; open bed ~16" x 12" | underside 28" AFF; 15.25"-19" from corner | rectangles, centreline |
| Vanity light bar | 48" x 4.25" (8 globes of 3.25" at 5.9" c/c) or 36" (6 globes) | junction box c/l 90" AFF, centred on lavatory (EQ/EQ) | rectangle + circles, 0.5 pt |
| Corridor sconce | 7" W x 8.4" H box with 4.5" x 4.75" shade below | junction box 74" AFF, EQ spaced | two rectangles, 0.709 pt |
| Corridor linear sconce | 1" x 57" | 18.25" to 75.25" AFF, junction box 46"; flanking mirror | thin rectangle |
| Corridor full-length mirror | 30" x 60", rounded corners, 1.7" frame | bottom 16.75" AFF; centred EQ/EQ between casing and corner | double outline + diagonal hatch |

## 4. Tags

All tags are rectangles with **square corners**, white fill (they mask hatch and tile), thin
black outline, one line of text centred. Box size follows the text: width = text width +
6.5 pt (3.25 pt each side), height = font size + 5.6 pt.

| Tag kind | Says | Text | Box (pt) | Leader |
|---|---|---|---|---|
| Finish tag, room views | T-8, T-11, WC-4, GL-3 | 8 pt regular | 17.0 / 21.4 / 27.8 wide x 13.6 high | **None**: floats inside the zone it names, one per zone per view |
| Finish tag, corridor views | PT-9, PT-10, WC-4 | 10 pt regular | 25.5 / 31.1 / 33.1 x 16.0 | Base tag: straight vertical leader down into the baseboard with arrowhead. Door paint tag: two-segment leaders from both box sides, one to the arch crown and one to the door foot, each ending in a 2 pt dot |
| Hardware / trim tag | HW-4, HW-5, HW-6, HW-9, HW-13, HW-19, TR-2 | 7 pt regular | 19.9 / 24.2 / 28.1 x 12.5 | Always: single straight leader (any angle) from box edge to the object, filled arrowhead |
| Fixture / light tag | D-15, D-16 | 8 or 10 pt | 24.0 x 13.6; 32.6 x 18.9 | Short horizontal leader with arrowhead, or box overlaps the fixture |
| Accessory tag | ACC-1 | 8 pt | 30.3 x 13.6, drawn once as a pill (full-radius ends, 0.5 pt) and once as a rectangle | None; sits on the object |
| Note box | 2-5 lines of capitals | 7, 8 or 10 pt, right- or centre-aligned | text + ~4 pt padding | Optional leader with arrowhead |
| Dimension text box | see section 5 | 8 pt (rooms), 10 pt (corridor, junction boxes) | 18.5 x 12.9 for a 2-digit value; 30.5 x 14.5 with fraction; 24.4 x 22.5 two-line with (VIF) | - |
| Quantity list | title + one line per code: `CODE, DESCRIPTION: count` + blocking note | 12 pt bold, 14.4 pt leading | 325 x 218 box, 0.5 pt | - |
| Detail cross-reference | "N ON <sheet> FOR TYPICAL ... WALL SECTION" | 12 pt bold | no box | attached to a long-dash/short-dash vertical cut line through the view |

Rules observed:
- One finish tag per zone per view, repeated on each side of a door or pier that splits the zone.
- Tag text is the bare code. Descriptions live in the schedule, never on the elevation.
- The same hardware code is re-tagged in every view where the item is seen in elevation, not where it is seen in profile.
- Tags avoid objects but freely overlap tile and hatch (white fill masks them).

## 5. Dimensions

Style: thin dimension line with **closed filled arrowheads at both ends**, pointing outward
to the witness lines; the value sits **in a white outlined box centred on the dimension
line**, breaking it; text is always horizontal (never rotated on vertical dimensions).
Units are inches only with a double-prime, no feet (`34 1/2"`, `90"`, `107"` would be the
style; one stray `28 in`). Fractions are stacked-diagonal: whole number 8 pt, numerator and
denominator 5.6 pt, slash 8 pt.

| Kind | From -> to | Examples | Notes |
|---|---|---|---|
| Mounting height | floor line -> object reference (c/l of bar, rim of lavatory, underside of holder/dryer/station, c/l of hook) | 34 1/2", 34", 18", 36", 28", 48", 60", 40" | Vertical, drawn inside the view next to the object; short horizontal witness line at the object; lower arrow lands on the floor line |
| Stacked height | object -> object | 7 1/2" (lavatory rim to faucet c/l), 18" (vertical bar length) | Continues the same vertical string |
| Finish height | floor -> top of tile | 45", 36", 54" | Only where it differs or first appears; sometimes outside the frame |
| Junction box height | floor -> fixture c/l | `90"` + `J. BOX O.C.` / `JUNCTION BOX O.C. TYP`; `74"` + `J. BOX HEIGHT O.C.` | Outside the frame (left or right), full-height dimension line with long witness line to the fixture; 10 pt two- or three-line box |
| Horizontal offset | wall corner or door casing -> object | 12", 15", 19", 15 1/4", 39 3/4", 40" | Inside the view above the object |
| Object length | end -> end | 42", 36", 8", 10" | Under or over the object |
| Equal spacing | wall/casing -> fixture c/l -> wall | `EQ` `EQ` | Two-segment string 12-25 pt above the frame (or inside the corridor view), centre witness line drops to the fixture |
| Field-verify | any of the above | `15"` / `(VIF)`, `EQ (VIF)` | Second line "(VIF)" inside the same box |
| Alignment note | - | "CENTER ON FAUCET / DRYER (VIF)" | Boxed note sitting on a dimension line instead of a number |

Not dimensioned: overall wall width, ceiling height, door size, tile coursing. The
elevations carry mounting and setting-out information only.

## 6. View titles

- Circle (bubble) 27 pt diameter (3/8"), 0.709 pt, 88% black, no fill. View number centred inside, 13.5 pt bold.
- Underline: 0.709 pt, same grey, starts at the bubble's right edge at the bubble's mid-height, length 170-325 pt (roughly to the end of the title text or the view width; commonly 252.6 pt = 3.5").
- Title text: 13.5 pt bold, mixed case, sits on the underline (baseline ~4 pt above it), starts 13 pt right of the bubble edge.
- Position: bubble's left edge aligned with the view frame's left edge (some sit 5-35 pt further left); underline 24 pt below the floor line; bubble spans 10.5 to 37.5 pt below the floor line.
- No scale, no sheet reference, no "elevation" marker text under the title.

## 7. Graphic style (measured)

### Fonts

| PDF font name | Use | Open-licensed substitute |
|---|---|---|
| `CenturyGothic` | All tags, dimensions, notes | **Questrial** (single weight, very close) or **Jost** 400 / **League Spartan** 400. "Didact Gothic" also works |
| `CenturyGothic-Bold` | View titles, bubble numbers, quantity list, title block, sheet number | **Jost** 700 or **League Spartan** 700 |
| `Helvetica` | Red revision comments only | Arimo / Liberation Sans |

Pick one family with both weights for the app: Jost 400/700 is the safest single choice.

### Text sizes on the sheet (pt)

| Role | Size | Weight | Case |
|---|---|---|---|
| Hardware / trim tags, small notes | 7 | regular | caps |
| Finish tags and dimensions in room views; notes | 8 | regular | caps |
| Fraction numerator / denominator | 5.6 | regular | - |
| 54" finish-height dimension (outlier) | 9 | regular | - |
| Corridor tags, EQ, junction-box notes, general notes | 10 | regular | caps |
| Quantity list, detail cross-reference | 12 | bold | caps |
| View title and bubble number | 13.5 | bold | Title Case |
| Sheet title in title block | 24.6 | bold | caps |
| Sheet number | 65.7 | bold | - |
| Revision comment | 12 | regular (Helvetica), red | caps |

Line spacing in multi-line boxes: 1.2 x size (8 pt -> 9.6, 10 pt -> 12, 12 pt bold -> 14.4).

### Stroke widths (pt) by role

| Role | Width | Colour |
|---|---|---|
| View frame (wall outline: floor, ceiling, both corners) | 0.992 (0.35 mm) | black |
| Finish-zone boundary (wainscot rectangle, pier, stepped tile edge) | 0.709 (0.25 mm) | black |
| Title bubble and title underline | 0.709 | #1E1E1E |
| Corridor sconces | 0.709 | black |
| Field-above rectangle (wallcovering / mirror zone outline) | 0.5 | black |
| Doors, casings, door hardware, grab bars, light bar, baseboard, mirror | 0.5 | black |
| Section-cut reference line | 0.5, dashes 36 / 9 / 9 with 4.5 gaps | black |
| Plumbing fixtures, lavatory, soap holder, hook, dryer, changing station, misc. | 0.283 (0.1 mm) | black |
| Hand-dryer tile surround | 0.283 | 48% grey (#7A7A7A) |
| Tile joints | 0.177 | 50% grey (#7F7F7F), tile filled white |
| Dimension lines, witness lines, leaders | 0.25 | black |
| Tag and dimension boxes | 0.25 (corridor base tags and some notes 0.283) | black, white fill |
| Quantity-list box | 0.5 | black |
| Sheet border | 0.283 | #3E3E3E |
| Revision cloud | 1.0 | pure red #FF0000 |

Caps and joins: mix of butt/miter and round/round; nothing depends on it at these weights.
Use butt caps + miter joins for frames and boxes, round for fixtures.

So the hierarchy is only four steps: 1.0 frame / 0.7 zone edge / 0.5 built-in objects /
0.28 and below for fixtures, annotation and pattern. There is no heavy cut line.

### Fills and hatches

| Pattern | Spec |
|---|---|
| Tile | 18 x 9 pt (6" x 3") cells, running bond with 9 pt offset on alternate courses, 0.177 pt 50% grey joints, white face. Courses start at the top of the base course |
| Wallcovering stipple | Random dots 0.5 pt diameter, colour #231F20, nearest-neighbour spacing ~2.5-3.6 pt (about 1 dot per 10 sq pt), tiling cell ~71 pt. Reads as a very light tone |
| Mirror / glass | Dotted diagonal lines at 45 degrees: dots 0.6 pt diameter, 50% grey, 1.7 pt pitch along the line, lines ~4 pt apart |
| Base course, paint, doors | No pattern (white) |
| Objects | White fill so they mask the patterns behind |

### Annotation geometry

| Item | Measure |
|---|---|
| Arrowhead | Closed, filled black triangle 4.43 pt long x 1.56 pt wide (about 20 degree tip). Same on dimensions and leaders |
| Leader end, door paint tags | Filled dot 2.0-2.1 pt diameter |
| Leader | Single straight segment from box edge; two-segment (horizontal then diagonal) only on the door paint tags |
| Witness lines | 0.25 pt, 6-30 pt long, start at the object with no gap, pass ~3 pt beyond the dimension line |
| Tag box corners | Square (plain rectangle). Pill shape only on one accessory tag |
| Tag padding | 3.25 pt left/right; box height = font size + 5.6 pt (7 -> 12.5, 8 -> 13.6, 10 -> 16.0) |
| Dimension box | 8 pt: 12.9 high, width = text + ~7 pt. Two-line: 22.5 high |
| Title bubble | 27 pt diameter |

### Colours

| Colour | Use |
|---|---|
| #000000 | Everything drawn and all text |
| #1E1E1E | Title bubble and underline |
| #231F20 | Stipple dots |
| #7F7F7F / #7A7A7A | Tile joints, mirror hatch dots, dryer surround |
| #FFFFFF | Tile faces, object fills, tag fills |
| #3E3E3E, #404040, #ADADAD | Title block text and labels only |
| #FF0000 | Revision clouds and revision comments only |

The drawing is black on white with one grey. No colour, no shadows, no gradients, no
material rendering.

## 8. Model implied

### Entities

- **Project**: units (inches, fractional to 1/8"), finish schedule, hardware/accessory schedule, sheet settings (size, scale, title block).
- **Finish** (schedule row): `code` (prefix + number: T, PT, WC, GL, TR, WD, CT, MW, SS, D, HW, ACC), `category` (tile, paint, wallcovering, glass, trim, ...), `description`, and a **pattern spec**: `none` | `tile {w, h, bond: running|stack, offset, jointGrey}` | `stipple {density}` | `diagHatch {angle, spacing}`.
- **Room**: name, group name (for the title prefix), ordered closed loop of **Walls**, ceiling height (default 107" here; one number per room), `startWall` and direction (clockwise) for view numbering.
- **Wall**: start/end in plan, height, optional **segments** for jogs, piers and returns (each segment has its own width and its own zone stack).
- **Finish zone stack** per wall or segment, bottom to top: `base {finish, height}` (12" tile base, or 4" painted base), `wainscot {finish, topHeight}` (45" default; 36" and 54" overrides), `field {finish}` to ceiling. Needs:
  - room-level defaults with per-wall override,
  - **local steps**: a zone top that rises around a hosted object (tile to 54" around the hand dryer, for object width + margin),
  - full-height override (pier tiled floor to ceiling),
  - optional edge **trim** finish (TR-) at exposed ends and steps.
- **Opening / Door** hosted on a wall: position along wall, opening width (32" / 36"), leaf height (79.5"), head type `square | arch {springHeight: 80", rise = width/2}`, casing width (2"), transom infill above springline, hand, hardware set (lever at 39", indicator at 43"), leaf/casing finish (PT-), leaf style `flush | glazed+louvre | pair | concealed`. A door belongs to two rooms and appears in both elevations.
- **Hosted object** (wall-hosted catalog item): `catalogId`, `code` (HW-/ACC-/D-/fixture), host wall, `x` along wall, `mountHeight` + **which reference point the height means** (`centerline | top | bottom | rim`), size (w, h, projection d), three 2D symbols (**front, side profile, plan**), `masksFinish: true`.
  - Catalog needed for this sheet: floor toilet with flush valve; wall lavatory; wall faucet + control; grab bars 18/36/42; paper holder with shelf; coat hook; soap holder; wall hand dryer; baby changing station; vanity light bar (36/48); wall sconce; linear sconce; framed mirror; full-wall mirror (behaves as a finish zone, GL-); door lever; occupancy indicator; door sign.
  - Lights carry `junctionBoxHeight` distinct from the fixture outline.
- **Relations / constraints** worth modelling (they are what the dimensions express):
  - height above floor to a reference point (driving),
  - offset from a wall corner or from a door casing edge,
  - `centred between` two references (EQ/EQ),
  - `centred on` another object (light bar on lavatory; note "centre on faucet / dryer"),
  - stacked offset from another object (faucet 7.5" above rim),
  - `verifyInField` flag on any dimension (prints "(VIF)"),
  - object triggers a finish step (dryer raises the tile).
- **Schedule quantities**: count of each HW-/ACC- code across a room group (the sheet prints this list with a blocking note).

### Elevation view generation

1. One view per wall: rectangle = wall length x ceiling height, viewed from inside, walls ordered clockwise from `startWall`.
2. Draw zone stack rectangles with patterns, then segments/jogs, then openings (masking), then hosted objects front-on (masking).
3. For the two adjacent walls, draw their hosted objects within ~30" of the shared corner **in side profile**, clipped to this view, touching the left/right frame edge. (Toilets, lavatories, grab bars, faucets, paper holders all appear this way on the sheet.)
4. No wall thickness, slab or ceiling drawn.
5. Auto-annotate:
   - one finish tag per visible zone region (re-tag when a door or pier splits it), placed in clear space, no leader;
   - one code tag with leader per front-on hosted object;
   - one paint tag per door with two dotted leaders (crown and foot);
   - vertical mounting-height dimension per hosted object from the floor to its reference point, sharing a string when objects stack;
   - horizontal locating dimension per object from the nearest corner or casing, or EQ/EQ when centred;
   - junction-box height outside the frame for each light;
   - wainscot height once per room where it is not the default.
6. Title: bubble number (sheet-sequential) + `<Group> - <Room> - View N` + underline.

### Sheet layout

- Place a room's four views left to right on a common floor line with ~45-55 pt gaps (more where an outside dimension needs room), ~110 pt between rooms, rows ~400-415 pt apart at this scale and ceiling height.
- Title 24 pt below the floor line, left-aligned to each view.
- Number views in reading order across the whole sheet.
- Reserve the right-hand column for the title block; put the scale there once.
- Optional blocks: hardware quantity list, general notes, finish schedule.

### Defaults worth shipping (from this sheet)

| Parameter | Default |
|---|---|
| Ceiling height | 107" (8'-11") |
| Tile base height | 12" |
| Wainscot top | 45" (36" option; 54" at dryer) |
| Painted base | 4" |
| Door, typical / accessible | 32" / 36" clear opening, 79.5" leaf, arch crown 96", casing 2" |
| Lever / indicator height | 39" / 43" |
| Lavatory rim | 34" |
| Faucet c/l | 41.5" |
| Grab bar c/l | 34.5"; side bar 42" starting 12" from rear wall; rear bar 36"; vertical bar 18" with bottom at 40" |
| Paper holder underside | 18" |
| Coat hook | 48" (accessible) / 60" |
| Hand dryer underside | 36" |
| Changing station underside | 28" |
| Soap holder | 39" to 44" |
| Vanity light junction box | 90" |
| Corridor sconce junction box | 74" |
| Full-length mirror | 30" x 60", bottom 16.75" |
