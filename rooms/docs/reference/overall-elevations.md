# Reference: overall elevations (long elevations through several spaces)

Source: three 36 x 24 in sheets (2592 x 1728 pt) of a hospitality interiors set, six elevations in total,
all at 3/8" = 1'-0". Measured from the vector PDF with PyMuPDF plus 200 dpi crops.
Project, firm, people, signage and product names are deliberately left out.

Scale constants at 3/8" = 1'-0": **1 ft = 27 pt, 1 in = 2.25 pt** on the sheet.

How the numbers were obtained: text and stroke values are read from the PDF vectors (exact).
Tile and hatch pitches on two of the sheets are PDF pattern fills, so those are measured from an
8x raster (good to about 0.1 pt). Anything marked "approx" is read by eye from a crop.

---

## 1. What a sheet is

| Item | Measured |
|---|---|
| Sheet | 2592 x 1728 pt (36 x 24 in), landscape |
| Border | one rectangle inset 18 pt (1/4 in) all round, 0.283 pt, dark grey (0.24) |
| Title block | vertical strip on the right, about 180 pt wide (x 2400 to 2560), no box around it, only short 0.28 pt rules between groups |
| Drawing area | everything left of x = 2400; elevations run 1700 to 2400 pt long (63 to 89 ft of building) |
| Elevations per sheet | 2, stacked, each on its own full-width band; left edges roughly aligned, not strictly |
| Title | under each elevation, at its left end, 75 to 85 pt below the floor line |
| Gap between the two bands | 200 to 300 pt of white |

An overall elevation is a **section-elevation**: a cut through the building looking at one side of a run
of rooms. It is not one wall of one room. It shows several rooms side by side, the cut walls between
them, the cut ceiling and soffits above, and everything on the far wall beyond.

Overall heights seen: floor to top of cut is 402 pt = 14'-10 1/2" on one, about 13 ft on others.
Ceilings step: 8 to 9 ft in low rooms, full height in the main room.

---

## 2. Inventory: what appears beyond a simple room

Counts are across the six elevations. "Tagged" says how the office identifies it.

### 2.1 Building shell in section

| Feature | How it is drawn | Count |
|---|---|---|
| Elevation outline (floor line, end walls, top of cut) | heaviest line on the sheet, 2.13 pt (one sheet uses 0.85 pt) | every elevation |
| Cut partition between rooms | narrow vertical band 12 to 14 pt wide (5 to 6 in), 1.42 pt edges, dense grey cross-hatch fill | 1 to 3 per elevation |
| Cut ceiling / slab / bulkhead | band or stepped block along the top, 45 degree line hatch, 1.0 pt edge | 5 of 6 |
| Dropped soffit over a booth or bar | hatched block hanging below the ceiling line; the underside is the soffit height | 4 |
| Exposed beams seen end-on | small hatched squares, about 22 x 22 pt (10 x 10 in), on a regular spacing along the ceiling; wood-grain wavy hatch; each tagged MW-nnn | 7 to 10 per elevation on 3 elevations |
| Raking wood post or brace | a slanted band 6 to 8 degrees off vertical, wood-grain hatch, tagged WD-n | 4 |
| Break line | zig-zag in the outline where the drawing is cut short | 2 |
| Opening seen through (no wall beyond) | rectangle with a thin grey X corner to corner | 6 |
| Step in floor level (platform) | floor line jogs; a note says heights are "from platform floor" | 1 |

### 2.2 Openings

| Feature | How it is drawn | Count |
|---|---|---|
| Arched niche or arched opening | semicircular head on straight jambs; width 165 to 171 pt (73 to 76 in); springing about 212 pt (7'-10") above the floor, crown about 294 pt (10'-11"), approx from a crop; pale grey fill inside when it is wallcovering; pier about 18 pt (8 in) between arches | 5 arches in 2 runs |
| Cased opening | rectangle with thin X, casing lines each side, a note box "cased opening", a clear-width dimension with "hold clear" | 2 |
| Door | leaf rectangle with frame lines; glazed door has diagonal glass strokes; swing shown as a dashed blue diagonal on one | 4 |
| Storefront / window wall | grid of mullions: double line 4.5 to 5.5 pt apart (2 to 2 1/2 in), transom rail at about 8 ft, bays 85 in wide typical; no glass tone; bay widths dimensioned in a string above the transom | 3 elevations, 18 to 22 bays each |
| Framed wall panels (applied moulding) | rectangle within rectangle with mitre lines at the corners; tagged with paint code inside and a wood code on the moulding | 5 to 6 bays, 2 elevations |

### 2.3 Wall finish zones

| Zone | How it is drawn | Tag |
|---|---|---|
| Base | a strip 4 to 6 in high along the floor, no fill; tagged from **below the floor line** with a box and an upward arrow | PT-n |
| Wainscot tile, running bond | brick pattern, course 7.94 pt (3 1/2 in) x 16.3 pt (7 1/4 in), half-bond; a second tile is 6.75 pt (3 in) course | T-n |
| Wainscot tile, stacked vertical | vertical joints every 5.1 to 5.25 pt (2 1/4 in), horizontal joints every 21.4 pt (9 1/2 in) | T-n |
| Tile trim / cap at the top or end of tile | one or two extra lines at the tile edge; tagged TR-n with an arrow onto the edge; "TR-n TYP" used | TR-n |
| Wainscot height | dimension from the floor: 42", 42 1/2", 32 3/16", 40", 50", 62" seen | - |
| Field above wainscot | blank (paint) or pale grey fill (wallcovering) | PT-n / WC-n |
| Wallcovering band at high level | pale grey band between two moulding lines, runs the whole length | WC-n, with PT-n on the mouldings |
| Crown / picture rail / chair rail | 3 to 5 parallel lines 1 to 2 pt apart; tagged WD-n or "WD-n / PT-n" (substrate / finish) | WD-n, PT-n |
| Mirror or glass panel grid | grid of panels 41.5 pt (18 1/2 in) wide x 45.6 pt (20 1/4 in) high, double joint line 0.56 pt apart, light grey fill | MT-n & GL-n |
| Fluted / beadboard panelling | vertical lines about 4 pt apart, full height of the panel | WD-n |
| Inset in tile ("void" for an art tile) | small rectangle with inner rectangle, grey fill, own tag inside, located by 3 dimensions | PT-n |

Zone boundaries stop at: partitions, piers, arches (the zone is clipped to the arch outline),
millwork and booths (the tile dies into the millwork with a dimension "to millwork").

### 2.4 Hosted and free-standing objects

| Object | How it is drawn | How it is located |
|---|---|---|
| Pendant (globe, lantern, dome, shade) | detailed symbol 30 to 55 pt wide, hung on a stem (single 0.25 pt line) or a drawn chain from the ceiling; light grey fill on some | height dimension from floor to **bottom of fixture**: 66" is the standard everywhere; horizontally "centre over table" or EQ / EQ in the bay |
| Multi-arm chandelier | symbol about 60 pt wide on a stem | tag only |
| Wall sconce (single, double arm) | symbol 20 to 35 pt | junction box height on centre: 72", 76", 83 1/2", 86", 96" with the text "J. BOX O.C."; side offset 14" from a panel edge; EQ / EQ in a panel |
| Picture light / linear light over shelves | short bar with a stem | EQ / EQ over the shelf bay, tag D-nn |
| Track heads and ceiling fixtures at the bar | repeated small symbols along a canopy | not dimensioned |
| Booth / banquette | outline only: seat, back, end profile, about 42 to 50 in high; curved-back sofa has more linework | not dimensioned; note "refer to millwork drawings" |
| Loose table and chairs | outline | none |
| Base cabinets / bar front | row of framed panels with posts; counter line on top | tagged MW-nnn and PT-n; counter tagged SS-n; one overall length (206") |
| Back bar with canopy, columns, brackets | dense linework | "refer to millwork shop drawings for details" |
| Wall shelves | pairs of thin rectangles | spacing 10", setback 8 1/4", tag |
| Host stand / service station | box outline with tag | MW-nnn |
| Digital menu boards | dashed rectangles (2.8 pt dash) with a note and two leaders | none |
| Corner guards, hardware | small note boxes; a hardware code with "location verify in field" and a square-ended leader | HW-n |
| Signage lettering | drawn as outlines | none |

### 2.5 Annotation

| Annotation | Count on the three sheets (approx) |
|---|---|
| Finish / object tags | 290 |
| Height and width dimensions | 75 |
| EQ pairs | 22 |
| Section references ("3 ON sheet") | 9 |
| Note boxes | 25 |
| Revision clouds with red notes | 30 |

---

## 3. The 20% that covers 80%

By area of linework and by count of annotations, these eight things are nearly everything on the sheets:

1. **A multi-room section-elevation view**: floor line, cut partitions and a cut, hatched ceiling/soffit profile with steps. This is what makes it read as "overall" rather than four separate walls.
2. **Finish zones with pattern**: base, tile wainscot to a height (running bond or stacked), field above (blank or pale grey). Tile pattern is by far the largest amount of ink.
3. **Finish tags**: a white box with the code, dropped on the zone, no leader in most cases. About 290 of them; 70% have no leader.
4. **Rectangular and arched openings**, with the zone clipped to the arch and a pier between.
5. **Mullion grid** for storefront: equal or listed bay widths, one transom height.
6. **Light fixtures as symbols with one height dimension** (66" to the bottom for pendants; junction box on centre for sconces) and an EQ / EQ centring.
7. **Millwork and booths as referenced outlines**: a box or simple profile with an MW tag and "refer to millwork drawings". Nobody details them here.
8. **Title bubble and line, and the right-hand title strip.**

The long tail that can wait: raking posts, beams end-on, crown profiles, panel mouldings with mitres,
chains, signage, break lines, platform steps, art-tile insets, section reference marks, revision clouds.

---

## 4. How tags, EQ and height dimensions are drawn

### 4.1 Tags

- A tag is the finish or object code in a **white-filled box that sits on top of the linework** (it masks the tile joints behind it).
- Two shapes are used on the same sheet, with no consistent meaning:
  - **Rectangle, square corners**: about 75% of tags, and 100% on the most recent sheet.
  - **Stadium (fully rounded ends)**: about 25%, used for some tags placed in the middle of a large field.
  - Build the rectangle. Offer the stadium as a style option at most.
- Box size follows the text. Height is fixed per text size; width = text width + padding.

| Text size | Box height | Side padding | Example widths |
|---|---|---|---|
| 10 pt | 14.1 to 14.5 pt | 1.2 to 2.5 pt each side | T-5: 15.4; D-5: 18.6; PT-9: 23.4; SS-2: 23.1; TR-2: 23.5; WC-5: 30.9; WD-11: 35.8; MW-nnnA: 49 to 55 |
| 12 pt | 17.4 to 18.3 pt (some 21.2) | 3 to 5 pt | PT-9: 27.7 to 29.3; WC-1: 36.2; WC-3: 42.7 |
| 6.5 pt (tag inside a small inset) | 7.9 pt | 1 pt | PT-3: 12.6 |

- Box stroke: 0.24 to 0.25 pt black (some at 0.5 pt on older linework). Fill white.
- Text: regular weight, centred, black, caps.
- **Leader**: none when the tag sits on the thing. When it cannot, a straight 0.25 pt line from the box edge:
  - to a surface or edge: ends in a **filled arrow** 9.0 x 3.2 pt (long, narrow);
  - to an object (pendant, beam, cabinet): ends in a **filled dot** about 2.2 pt diameter touching the object;
  - leaders are horizontal or vertical, one bend at most; no curved leaders (one exception).
- Base paint is tagged from **below the floor line**: box 12 to 20 pt under the floor, vertical leader with arrow up into the base.
- Stacked codes: "WD-10 / PT-2" on one line, or two lines in one box (substrate over finish).
- Suffixes: "TYP" inside the box ("TR-2 TYP"); note text can share the box ("T-5 TO MILLWORK", "TR-3 AT T-5 TERMINATION").
- The same tag is repeated in every bay and every room. They do not tag once and rely on "typical".

Tag families seen: T (tile), TR (tile trim), PT (paint), WC (wallcovering), WD (wood), SS (solid surface / stone),
MW (millwork item), D (decorative light), L (lamp), F (furniture), HW (hardware), GL (glass), MT (metal).

### 4.2 EQ dimensions

- Used to centre a fixture or mullion in a bay or arch: one horizontal line across the bay, a tick at each end and at the centre, the letters **EQ** in each half.
- EQ text interrupts the line (white gap or white box behind it), centred on its half.
- Text 10 to 12 pt at arch scale, 8 pt in small bays.
- Placed inside the bay, at about the springing line of an arch or just above the fixture. Never outside the elevation.
- The centre tick lines up with the fixture stem; the stem itself acts as the centreline.

### 4.3 Height dimensions

- **Floor-up single dimensions, drawn inside the elevation**, next to the thing they measure. There are no outside strings of level dimensions and no level markers.
- Form: a vertical 0.25 pt line from the floor line up to a short horizontal witness line at the measured point (bottom of pendant, top of tile, junction box centre). The witness line is 30 to 60 pt long and reaches the object.
- Terminators: two styles are in use.
  - Older linework: **filled arrows**, 4.4 x 1.6 pt (small) at both ends.
  - Newest sheet: **45 degree tick**, 4.5 pt long (some 2.4 pt at 0.58 pt weight), with the dimension and witness lines crossing and running 3 to 5 pt past each other.
  - Recommendation: ticks. It is what the office's latest sheet uses.
- Text: inches only with a double prime, fractions as "47 1/2"" (stacked fractions are not used). Feet-and-inches is **not** used in elevation dimensions even for 328". A few read "84 in".
- Text placement: horizontal dimensions have the text above the line, centred. Vertical dimensions have either (a) text horizontal in a small white box centred on the line (older sheets, box about 14 x 11 pt), or (b) text rotated 90 degrees reading from the right, beside the line (newest sheet).
- Qualifiers written next to the number: "(TYP)", "J. BOX O.C.", "J. BOX CENTER", "FRG VIF", "HOLD CLEAR", "TO MILLWORK", "TYP ALL D-5 FIXTURES", "FROM PLATFORM FLOOR".
- Horizontal strings: one string per storefront run with bay widths (85", 85 1/2", 40 1/2", 29 5/8"), set at the transom; one string above the mirror grid locating four pendants (39 7/8", 83 1/8", 82", 83 1/8", 39 7/8") with an overall (328") above it.
- Standard values to offer as defaults: pendant bottom 66"; wainscot 42"; sconce box 72" / 76" / 83 1/2" / 86"; counter 34" / 36" / 42" / 44".

### 4.4 Section references

- A box with text "n ON sheet-number" (10 pt) and a 1.0 pt line with a filled arrow (7.7 x 4.1 pt) turning to show the view direction; or a dashed 1.0 pt rounded rectangle (dash 8.5 pt) round the area with a 1.0 pt line to the box.

### 4.5 Notes

- Caps, 9 to 10 pt, left-aligned, 1 to 3 lines, in a white box with a 0.25 pt stroke, with or without an arrow leader.
- Most common: "REFER TO MILLWORK DRAWINGS", "SEE MILLWORK DRAWINGS", "refer to (architect's sheets) for ceiling heights and placement of beams and light fixtures".

### 4.6 Revisions

- Red (1, 0, 0) scalloped cloud, 1.0 pt, arcs about 12 pt chord, round each changed area.
- Red note beside it in a plain sans (not the drawing font), 10 or 12 pt, caps, sometimes in a red 0.25 pt box.
- Black content inside the cloud is unchanged in style.

---

## 5. Graphic style

### 5.1 Fonts

| Use | Family as named in the PDF | Open-licensed substitute |
|---|---|---|
| All drawing text, tags, dimensions, titles, title block | `CenturyGothic` and `CenturyGothic-Bold` | **Questrial** (regular only, closest shapes) or **Didact Gothic**; for a family with a bold use **Jost** (400 / 700) or **Poppins**. Jost is the best single choice: geometric, single-storey a, has the weights needed. |
| Revision notes (red) | `Helvetica` | Arimo or Liberation Sans |
| Firm wordmark | outlines (a serif), not text | not needed |

Only two weights are used: regular for everything on the drawing, bold for titles and the title block.
No italics. Drawing text is all caps except the elevation titles on two sheets ("Title Case").

### 5.2 Text heights (points on the sheet, at 3/8" scale)

| Role | Size | Weight | Colour |
|---|---|---|---|
| Tag code (standard) | 10 | regular | black |
| Tag code (large field tag) | 12 | regular | black |
| Tag inside small inset | 6.5 | regular | black |
| Dimension text | 8 (older) / 10 (newest) | regular | black, or 0.12 grey on the newest |
| EQ | 8, 10 or 12 | regular | black |
| Note text | 9 to 10 | regular | black |
| Small note | 6.5 to 7 | regular | black |
| Section reference "n ON sheet" | 10 | regular | black |
| Elevation title | 16.9 (two sheets) / 19 (one sheet) | bold | black / 0.24 grey |
| Elevation scale line | 16.9 (two sheets) / 12.5 (one sheet) | bold | same |
| Number in title bubble | 16.9 / 25 | bold | same |
| Sheet number (title block) | 65.7 | bold | 0.24 grey |
| Sheet name (title block), 2 to 3 lines centred | 24.6 | bold | 0.24 grey |
| Project short name | 32 | bold | 0.18 grey |
| "SCALE:" label / value | 18.25 | bold | label 0.68 grey, value 0.25 grey |
| Address lines | 12 | regular | 0.25 grey |
| Revision table header | 12 | bold | 0.18 grey |
| Revision table rows | 10 | bold | 0.24 grey |
| Field labels ("PROJECT:", "DATE:", "NOTES:") | 9.5 | bold / regular | 0.68 grey |
| "DRAWN" label / value | 14 | bold | label 0.68 grey, value 0.25 grey |
| Revision cloud notes | 10 or 12 | regular (plain sans) | red |

Suggested single set for the app: tags 10, dimensions 8, notes 9, EQ 10, title 17 bold, scale 12.5 bold.

### 5.3 Stroke widths (points) by role

| Role | Width | Colour |
|---|---|---|
| Elevation outline: floor line, end walls, top of cut | **2.13** (0.85 on one sheet) | black |
| Cut partition edges | **1.42** | black |
| Cut ceiling / soffit edge, section reference lines | **1.0** | black |
| Object outline in elevation: openings, arches, millwork, casings, mullions, piers | **0.71** | black |
| Secondary object lines: panel insets, cabinet doors, furniture, fixture symbols | 0.5 | black |
| Fine detail: moulding lines, fixture detail | 0.25 to 0.28 | black |
| Tile joints (running bond) | 0.28 to 0.38 | black |
| Tile joints (stacked, newest sheet) | 0.24 | 0.50 grey |
| Mirror / panel grid | 0.24 (double line) | black |
| Ceiling hatch (45 degrees) | 0.25 to 0.36 | black or 0.48 grey |
| Wood-grain hatch | 0.24 | black, 0.77 grey for the lighter one |
| See-through X in openings | 0.28 | 0.67 to 0.71 grey |
| Dimension and witness lines | 0.24 to 0.25 | black |
| Dimension tick | 0.24 (some 0.58) | black |
| Leader | 0.24 to 0.25 | black |
| Tag box | 0.24 to 0.25 (0.5 on older tags) | black, white fill |
| Note box | 0.25 | black, white fill |
| Title bubble and title line | 0.71 | 0.12 grey |
| Sheet border | 0.28 | 0.24 grey |
| Hidden / outline-of-future-item dashes | 0.28, dash 2.8 pt on / 2.8 off | black |
| Section reference dashed outline | 1.0, dash 8.5 on / 8.5 off | black |
| Revision cloud | 1.0 | red |

Working hierarchy for the renderer (five pens): **2.1** outline / **1.4** cut / **0.7** object / **0.5** secondary / **0.25** everything fine (joints, dimensions, leaders, tag boxes).

### 5.4 Patterns and fills

| Pattern | Geometry on the sheet | Real size |
|---|---|---|
| Cut ceiling / soffit | single 45 degree lines, 5.1 to 5.3 pt apart measured horizontally (3.7 pt perpendicular) | 1 5/8 in perpendicular |
| Cut partition | dense cross-hatch / stipple, reads as mid grey | - |
| Wood (beam end, raking post) | wavy grain lines about 4.5 to 5.7 pt long segments at 143 to 162 degrees | - |
| Running-bond tile | 7.94 x 16.3 pt, half offset | 3 1/2 x 7 1/4 in |
| Running-bond tile (second) | 6.75 pt course | 3 in |
| Stacked vertical tile | 5.1 to 5.25 pt x 21.4 pt | 2 1/4 x 9 1/2 in |
| Panel / mirror grid | 41.5 x 45.6 pt, 0.56 pt double joint | 18 1/2 x 20 1/4 in |
| Wallcovering field | flat fill 0.97 grey (0.94 on newest sheet) | - |
| Glass / mirror panel | flat fill 0.90 grey | - |
| Fixture shade | flat fill 0.80 to 0.90 grey | - |

Tile patterns start from the top of the wainscot and the left edge of the zone, so a cut course falls at the floor.
Patterns are clipped to the zone outline, including arch heads.

### 5.5 Tag box

- Rectangle, square corners (default). Stadium variant: radius = half the height.
- Height 14.1 pt for 10 pt text; 17.4 to 18.3 pt for 12 pt text. Width = text + 2.5 to 5 pt.
- Stroke 0.25 pt black, fill white, drawn above all linework.
- Text baseline about 3.4 pt above the bottom of a 14.1 pt box (text visually centred).

### 5.6 Dimension terminators

- Tick: 45 degree stroke, 4.5 pt long, 0.24 pt; lines overrun the crossing by 3 to 5 pt. (Recommended.)
- Small arrow: filled, 4.4 pt long x 1.6 pt wide.
- Leader arrow: filled, 9.0 pt long x 3.2 pt wide.
- Section arrow: filled, 7.7 pt long x 4.1 pt wide.
- Leader dot: filled, about 2.2 pt diameter.

### 5.7 Elevation title

- **Bubble: circle 33.75 pt diameter** (15/32 in), 0.71 pt stroke, no fill, number centred in bold.
- **Title line**: starts at the right side of the bubble at its vertical centre, runs 429 pt (two sheets) or about 1010 pt (one sheet), 0.71 to 0.87 pt.
- Title text sits on the line: left edge 16.5 pt right of the bubble, baseline about 5 pt above the line.
- Scale text sits below the line, same left edge, baseline about 30 pt below the line (two sheets) or 12 pt (one sheet).
- Scale written as `SCALE: 3/8" = 1'-0"` on the newest sheet.
- The bubble holds only the view number. There is no sheet number in the bubble.

### 5.8 Colours

| Colour | Value | Use |
|---|---|---|
| Black | 0, 0, 0 | all linework and drawing text |
| Near black | 0.12 to 0.14 | title bubble and line, some hatch |
| Dark grey | 0.24 to 0.25 | title block text, sheet border |
| Mid grey | 0.48 to 0.50 | light hatch and stacked tile joints |
| Light grey line | 0.67 to 0.77 | see-through X, faint grain, title block labels |
| Fill greys | 0.97, 0.94, 0.90, 0.80 | wallcovering, panel, glass, fixture shade |
| White | 1, 1, 1 | tag and note box fills (mask) |
| Red | 1, 0, 0 | revision clouds and notes only |
| Blue | 0, 0, 1 | one dashed door swing (stray; ignore) |

No other colour. The drawing is black line on white with three or four flat greys.

---

## 6. Model implied

What the data model needs so these sheets come out of it. Lengths in inches internally; display as inches with fractions to 1/16.

### 6.1 Objects

**Level / room shell**
- `Room`: id, name, floor elevation (for platforms), ceiling height, list of walls.
- `Wall`: start, end, thickness, height; two faces. A wall can be shared by two rooms (one face each).
- `CeilingProfile` per room: flat height, plus `Soffit` boxes (plan outline, underside height) and `Beam` runs (section w x d, spacing, direction, underside height, MW code).
- `Opening` hosted on a wall: position along wall, sill, width, height, `head: flat | arch` (arch: semicircle, optionally segmental with rise), `kind: cased | door | window | pass-through | niche`, depth for a niche, casing width.
- `Storefront` hosted on a wall or filling an opening: mullion width, list of bay widths or "n equal", transom heights, sill height, door bays.

**Finishes**
- `Finish` (schedule row): code (prefix + number), category from prefix, description, and a `pattern`:
  `none | running-bond(w, h, offset) | stacked(w, h, orientation) | grid(w, h, joint) | vertical-lines(pitch) | fill(grey)`.
- `WallFaceZones`: per wall face, an ordered stack from the floor: `base (height, finish)`, `wainscot (top height, finish, cap trim finish)`, `field (finish)`, optional `band (bottom, top, finish)` and `crown (finish)`.
- Zones may vary along the wall: allow splitting a face into segments at piers, openings and millwork, each segment with its own stack. An arched niche carries its own stack clipped to the arch.
- `Trim`: a line element on a zone edge (top of tile, end of tile, around a panel), with a TR / WD code and a paint code.
- `PanelMoulding`: a row of framed panels on a face (count or widths, margins, moulding width), with substrate and finish codes.

**Hosted and placed things**
- `Fixture` (catalog item + instance): code (D-n, L-n), type `pendant | chandelier | sconce | picture-light | ceiling`, 2D elevation symbol, bounding size, reference point (`bottom` for pendants, `junction-box centre` for wall lights).
  - Pendant instance: plan position (or "centred on" a table / bay), **height to bottom**, suspension `stem | chain`; it hangs from whatever ceiling, soffit or beam is above.
  - Sconce instance: host wall face, distance along wall (or EQ in a bay, or offset from an edge), **junction box height**.
- `Millwork` item: code (MW-nnn), kind `base-cabinet | bar | back-bar | booth | banquette | shelf | host-stand | beam | corner-wrap`, footprint and height, a simple elevation outline (box, or front with n framed doors, or seat-and-back profile), finish codes, counter finish (SS-n) and counter height, flag `detailedElsewhere` with a reference note.
- `Furniture` (loose): code (F-n), outline, placement.
- `Accessory`: shelves, hardware, menu boards (with a `future / by others` flag that renders dashed).

**Views and sheets**
- `ElevationView`: either `wallFace` (one face of one room) or **`sectionLine`** (a line in plan through several rooms with a look direction and a depth). The overall elevation is the second kind: the app cuts everything the line crosses (walls, ceilings, soffits, beams) and projects everything beyond up to the depth.
- Per view: scale, title, number, crop extents, and its own annotation set.
- `Annotation` in a view: `Tag(target, zone or object, position, leader?)`, `Dimension(kind: height-from-floor | horizontal-string | EQ, references, qualifier text)`, `Note(text, leader?)`, `SectionRef(number, sheet)`, `RevisionCloud(outline, note, revision id)`.
- `Sheet`: size, title-block fields (sheet number, sheet name, scale or "as indicated", revision table, drawn by), list of placed views with positions.

### 6.2 Parameters that matter (the ones that are dimensioned on the sheets)

| Parameter | Typical values seen |
|---|---|
| Wainscot top | 32 3/16", 40", 42", 42 1/2", 50", 62" |
| Pendant bottom above floor | 66" (standard throughout) |
| Sconce junction box centre | 72", 76", 83 1/2", 86", 96" |
| Sconce side offset from panel edge | 14" |
| Counter / ledge height | 34", 36", 42", 44", 47 1/2" |
| Shelf spacing / projection | 10", 8 1/4" |
| Storefront bay | 85" typical; ends 29 5/8", 40 1/2", 51 1/8" |
| Clear opening | 30" "hold clear" |
| Arch | 73 to 76" wide, 8" piers between; springing about 7'-10"; crown about 10'-11" (approx) |
| Beam end | about 10 x 10 in at regular centres |
| Tile modules | 3 1/2 x 7 1/4 running bond; 3 x 6-ish running bond; 2 1/4 x 9 1/2 stacked vertical; 18 1/2 x 20 1/4 panel grid |

### 6.3 Relations

- A zone's pattern is **clipped by** openings, arches, piers and millwork in front of it. Millwork and booths hide the wall behind them.
- "Tile to millwork": the wainscot top can be **tied to** a millwork height (counter, booth back) instead of a number.
- A pendant is **centred on** a bay, an arch, or a table. EQ / EQ is the display of that relation, not a number.
- A sconce is **centred in** a panel or bay, or **offset from** an edge.
- A fixture's height reference is **the floor of the room it is in** (platform floors shift it).
- A pendant's stem length is derived: host underside height minus fixture top height.
- A tag is **bound to** its zone or object: change the finish and every tag on every sheet changes. Tag text is never typed.
- A dimension is **bound to** two model references (floor and tile top; floor and fixture reference point). Dragging the object updates it; typing the number moves the object.
- A shared wall has two independent faces; the cut through it shows its thickness and poche in any section-elevation that crosses it.
- Base finish is a zone but is tagged from outside the elevation (below the floor line); the auto-tagger needs that rule.
- Millwork carries a "see millwork drawings" note automatically when `detailedElsewhere` is set.

### 6.4 Auto-layout rules the sheet generator can take from these sheets

1. Scale 3/8" = 1'-0" for overall elevations. Two long elevations per 36 x 24 sheet, stacked.
2. Title bubble at the lower left of each view, 75 to 85 pt below the floor line; number, title, scale.
3. One tag per zone per visible bay, centred in the zone, white box masking the pattern. Move it out with a leader only when the zone is smaller than the box.
4. Base tags below the floor line with an upward arrow, one per room or per pier.
5. One height dimension per distinct wainscot height per room, placed inside the wainscot near a pier.
6. One height dimension per fixture type per room; write "TYP" rather than repeating when more than two in a row share it.
7. EQ / EQ for anything with a centring relation.
8. Bay-width string for storefront, at the transom.
9. Every MW item gets its tag; the first one in a view gets the reference note.
10. No dimension strings outside the elevation outline; no overall room widths; no ceiling heights (those live on other sheets).
