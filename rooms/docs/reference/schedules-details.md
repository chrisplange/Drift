# Reference: finish schedules and section details

Source: sheets 9-13 of a 13-sheet interior design set (36 x 24 in, measured at 72 pt/in from
the vector PDF). Sheets: one of section details, one of floor-tile layout details, one of
wall-tile corner/trim details, two of finish schedule. Project, firm, people, brand and product
names are deliberately omitted; products are described generically.

All sizes below are **points on the printed sheet** unless marked `in` (real-world inches).

---

## 1. Finish schedule

### 1.1 Layout (measured)

- One continuous table per sheet, 2047.8 pt wide, top-left at (49.9, 53.5). Continues onto a
  second sheet titled "... CONT."; a section that is split repeats its band and header row.
- 12 columns, same widths in every section:

| # | Column | x0 | Width pt | Width in |
|---|---|---|---|---|
| 1 | Code | 49.9 | 122.9 | 1.71 |
| 2 | Location | 172.8 | 207.9 | 2.89 |
| 3 | Product Description | 380.7 | 196.5 | 2.73 |
| 4 | Brand (one section says Vendor) | 577.2 | 138.0 | 1.92 |
| 5 | Product Name | 715.2 | 309.0 | 4.29 |
| 6 | Color | 1024.2 | 205.1 | 2.85 |
| 7 | Finish | 1229.3 | 200.3 | 2.78 |
| 8 | Material | 1429.6 | 175.8 | 2.44 |
| 9 | SKU | 1605.4 | 81.3 | 1.13 |
| 10 | Width | 1686.7 | 137.0 | 1.90 |
| 11 | Length | 1823.7 | 137.0 | 1.90 |
| 12 | Depth | 1960.7 | 137.0 | 1.90 |

- Row height 18.9 pt (0.2625 in). A cell that wraps to two lines makes the row 32.1 pt
  (line pitch about 13.2 pt). Wrapped text is bottom-aligned with the single-line cells.
- Text: 12.28 pt, left-aligned, 3.3 pt left padding, baseline about 4 pt above the row bottom.
  Numbers typed as numbers are right-aligned with about 3.3 pt right padding; sizes typed as
  text (`3/8`, `10mm`, `7.87`) are left-aligned. The app should pick one rule (suggest: left).
- Grid: every cell boxed, one stroke weight, 0.945 pt black. No heavier outer border.
- Section band: full-width row, fill `#D9D9D9`, bold text `Section : <name>` in column 1.
- Header row: bold, white fill, directly under the band (some sections leave one blank row
  between band and header; treat that as noise).
- Empty value is a hyphen `-` or blank (used interchangeably; pick `-`).
- Retired codes stay in the table with `NOT USED` in column 2 or 3, so numbering never shifts.

### 1.2 Column set per section

Standard header (10 of 12 sections):

`Code | Location | Product Description | Brand | Product Name | Color | Finish | Material | SKU | Width | Length | Depth`

Paint is the one exception, same 12 column slots relabelled:

`Code | Color (maker's colour number + name) | Sheen | Brand | Product Name | Color (plain description, e.g. "bright white - eggshell") | Location | Material | SKU | Width | Length | Depth`

In the later sections the Location header cell is left blank but the column is still used
(it holds the millwork or door item numbers the finish applies to).

### 1.3 Sections, in sheet order, and code prefixes

| Order | Section name | Prefix | Means | Rows seen | Numbering notes |
|---|---|---|---|---|---|
| 1 | Paint | `PT-` | paint colour + sheen | 19 | `-F` suffix = flat (ceiling) variant of same colour, e.g. `PT-1` / `PT-1-F`, `PT-9` / `PT-9-F` |
| 2 | Wallcovering | `WC-` | wallpaper / vinyl wallcovering | 5 | Finish column can say "receives SF-1" (a cross-reference to a coating) |
| 3 | Tile & Grout | `T-` | tile (floor and wall) | 20 | letter suffix = pattern variants of one family (`T-4A` field, `T-4B` border, `T-4C` corner); a `T-n Trim` row follows its tile |
| 3 | (same section) | `GT-` | grout colour | 5 | Location column lists the tile codes it serves (`T-5, T-1, T-14`) |
| 4 | Stone / Solid Surfaces | `SS-` | stone and quartz slab | 4 | Depth holds slab thickness (`2 CM`, `3CM`) |
| 5 | Drapery | `DR-` | drapery fabric, curtains | 3 | Width = bolt width |
| 6 | Carpet | `CT-` | carpet | 4 | |
| 6 | (same section) | `CPP-` | carpet pad | 1 | |
| 7 | Wood | `WD-` | wood: flooring, panelling, beams, trim, crown, base, caps | 16 | suffix `L` / `D` = light / dark variant |
| 8 | Metal | `MT-` | metal items and finishes | 3 | |
| 9 | Special Finishes | `SF-` | clear coats / sealers applied over another finish | 2 | referenced from other rows |
| 10 | Glazing | `GL-` | glass and mirror | 5 | |
| 11 | Transitions | `TR-` | tile edge and corner profiles | 2 | |
| 11 | (same section) | `FT-` | floor transition strip | 1 | |
| 12 | Hardware & Accessories | `HW-` | pulls, knobs, grab bars, hooks, paper holder, rails | 21 | grab bars are separate codes by length (42, 36, 18 in) |
| 12 | (same section) | `ACC-` | larger accessory (changing station) | 1 | Width/Depth filled (22 x 31 in) |

Other codes that appear in the drawings but have no row here (they live in other schedules):
`MW###` millwork item, `DOOR###` door, `F-n` light fixture. The schedule's Location column
uses these as cross-references.

Rules the model needs:

- A code is `PREFIX-NUMBER[SUFFIX]`. Sort by prefix section order, then number, then suffix.
- One section can hold more than one prefix (tile + grout, carpet + pad, edge profiles + floor strips).
- Codes are sparse: gaps and `NOT USED` rows are normal and must survive.
- Codes are written both zero-padded and not (`PT-01`, `PT-1`). Normalise to no padding.

### 1.4 Tile catalog (sizes in real inches, as scheduled)

| Code | Use | Generic description | W | L | Thick | Finish | Grout |
|---|---|---|---|---|---|---|---|
| T-1 | floor | porcelain hexagon | 7 | 8 | 0.35 | - | GT-1 |
| T-2 | floor | marble-look porcelain, square | 24 | 24 | 0.35 | matte | GT-2 |
| T-3 | floor | patterned cement-style tile, floral field | 7.87 | 7.87 | 0.63 | matte | GT-5 |
| T-4A | floor / stair tread | patterned tile, second motif | 7.87 | 7.87 | 0.63 | matte | GT-5 |
| T-4B | floor border | patterned border tile | 7.87 | 7.87 | 0.63 | matte | GT-5 |
| T-4C | floor border corner | patterned corner tile | (7.87) | (7.87) | - | matte | GT-5 |
| T-5 | wall | glazed porcelain, stacked vertical | 2 | 10 | 3/8 | glossy | GT-1 |
| T-7 | wall | glossy ceramic subway | 2 | 8 | 0.326 | glossy | GT-2 |
| T-7 Trim | wall | matching bullnose | 2 | 8 | 0.326 | glossy | GT-2 |
| T-8 | floor + base | black porcelain | 12 | 24 | 10 mm | matte | GT-2 |
| T-9 | wall | tumbled travertine | 3 | 6 | 3/8 | tumbled | GT-2 |
| T-9 Trim | wall | travertine pencil trim, 1/2 in face | 12 long | - | 0.5 | tumbled | GT-2 |
| T-10 | back-of-house floor | quarry tile, with cove base | 8 | 8 | 1/2 | abrasive | GT-4 (epoxy) |
| T-11 | wall | white subway, brick bond | 3 | 6 | 3/8 | glossy | GT-2 |
| T-11 Trim | wall | white surface bullnose | 6 | 3 | - | glossy | GT-2 |
| T-12 | wall | wood-look porcelain plank | 8 | 48 | - | natural | GT-3 |
| T-13 | floor | poured epoxy (no module) | - | - | - | - | GT-3 |
| T-14 | wall | custom handmade art tile | - | - | - | - | GT-1 |

- 7.87 in is a 200 mm tile. Depth is written as decimals, fractions or millimetres; store a
  length with its entered unit.
- Wall tile joint is 1/16 in everywhere it is noted.
- **Nominal is not actual.** The 2 x 10 wall tile is drawn in elevation at a module of about
  2.31 in wide and 9.6 in tall (measured: 21.5 pt column pitch and 7 courses in a 67.26 in
  height, at 9.31 pt/in). Catalog entries need `nominal` (for the schedule) and
  `actual module` (for drawing joints).
- Measured checks of true-size drawing: 2 in courses are 36.0 pt at 3 in = 1 ft;
  3 in courses are 27 pt and the 7.87 in floor tile is about 71 pt at 1 1/2 in = 1 ft.

---

## 2. Section details

### 2.1 What the sheet holds

Eight small details on one sheet, each in its own thin rectangular frame, numbered 1-8.
Scales used: `3" = 1'-0"` (18 pt per in), `1 1/2" = 1'-0"` (9 pt per in), `1" : 1'`
(6 pt per in), full size `1" : 1"` (72 pt per in, for moulding profiles), and `NTS`.

| # | Subject | Scale |
|---|---|---|
| 1 | Raised counter wall with tile one side, service side the other | 3 in = 1 ft |
| 2 | Tile wainscot section in a deep arch | 1 in = 1 ft |
| 3 | Ceiling/soffit with two crown mouldings | 3 in = 1 ft |
| 4 | Tile on a pier, paint above | 3 in = 1 ft |
| 5 | Picture rail profile | full size |
| 6 | Typical toilet-room wall section | 1 1/2 in = 1 ft |
| 7 | Crown moulding profile with concealed LED strip | full size |
| 8 | Tile wainscot with stone cap on a low wall | 1 in = 1 ft |

### 2.2 The typical toilet-room wall section (the one to generate first)

Vertical cut through one wall, floor to a break line. Reading from floor up:

1. Floor: floor tile drawn as a thin slab with light grey fill; tagged with tile code and size.
2. Base: **one course of the floor tile turned up the wall** (12 in high), tagged
   "base - single course".
3. Wainscot: wall tile courses shown as a thin strip (tile thickness) against the wall face
   with a short tick at every horizontal joint (3 in pitch). Tagged with code, bond
   ("brick bond") and joint ("1/16 in grout line").
4. Top of wainscot: bullnose trim piece with rounded top edge, tagged with the trim code.
5. Above: wallcovering or mirror, tagged with the code and "see elevation sheet".
6. Wall body: two parallel lines for the substrate, a second thin line for the board layer,
   zig-zag break line across the top. No studs, no hatching.
7. One vertical dimension from floor to top of wainscot, with rotated text
   "height varies - see elevation sheet" instead of a number where the height differs per room.
8. One general note in a box: waterproofing and crack-isolation membrane on moisture-resistant
   board, minimum 6 in above finished floor.

Layers named in the other sections (useful as the layer vocabulary for a generated section):
stud/core (grey fill), 1/2 in moisture-resistant gypsum board, 1/2 in cement board with
crack-isolation membrane, waterproof membrane turned up the wall, tile, grout joint,
smooth plastic wall panel with trim and caulk joint, cove base tile, stone cap
(2 cm on low walls, 3 cm on counters) on a cement-board substrate, wallcovering with a
clear coat, paint, wood crown, picture rail, LED strip in a recess.

Heights that appear as section dimensions: counter 36 in AFF; raised bar top 42 7/16 in AFF;
tile wainscot 42 1/2 in; pier tile to 84 in AFF; picture rail at 108 in AFF; stone cap 5 in
wide over a tiled low wall; cap overhang gives 7 5/16 in overall on a 6 9/16 in wall.

### 2.3 Tile layout rules stated in notes

- Wall tile **always starts with a full-height tile at the floor**; the cut course goes at the
  top (under the cap, sill or trim).
- Outside corners of wall tile get a metal **corner profile** (`TR-` code), running from top of
  tile **to the floor**; the same profile caps the top edge where tile stops and paint starts.
- Where tile wraps onto a horizontal sill, a metal **edge strip** (a second `TR-` code) runs
  along the sill edge; the tile returns onto the sill.
- Where the top edge is tile-on-tile, use the matching **bullnose or pencil trim** row
  (`T-n Trim`) instead of metal.
- Grout: one `GT-` code per tile, 1/16 in joint typical for wall tile, "except at floor".
- Tile-to-floor joint is **caulk** colour-matched to the floor grout, not grout.
- Paint-to-tile joint gets a caulk bead matched to the paint.
- Patterned floor: field tile throughout, with a rectangular inset "rug" of a second pattern
  framed by a one-tile border, with dedicated corner tiles at the four corners. Insets are
  dimensioned to room edges (overall room 384 in; insets 112 in wide; offsets 80, 83 1/2 in).
- Stair risers: cut tile so the border left on each vertical face is **symmetrical**.
- Stair treads: **align the tile edge to the front edge of the tread**; cuts go to the back.
- Step lights are shown as solid rectangles on the riser elevation and coordinated to joints.
- Floor tile pattern "continues per plan" in both directions (the layout origin is in plan,
  not in the detail).

### 2.4 Tile detail sheets

- Floor tile sheet: a not-to-scale key plan of the room with the tile grid drawn and red
  code tags, plus riser elevation and tread plan at 1 1/2 in = 1 ft drawn with the real tile
  artwork as a repeating image fill and black joint lines over it.
- Wall tile sheet: one elevation with numbered callout bubbles (2, 3) pointing to two circular
  enlarged views, and a shaded isometric of the corner with code tags. Enlarged views are
  clipped to a circle, not a rectangle.

---

## 3. Graphic style (measured)

### 3.1 Fonts

| Role | PDF font name | Open substitute |
|---|---|---|
| All drawing text, titles, title block | `CenturyGothic`, `CenturyGothic-Bold` | TeX Gyre Adventor or URW Gothic (same geometric skeleton and close metrics); Jost if a web font with more weights is wanted |
| Schedule body | `AcuminPro-Medium` | Inter Medium, or Source Sans 3 Medium |
| Schedule headers and section bands | `AcuminPro-Bold` | Inter Bold, or Source Sans 3 Bold |
| Revision remarks | `Helvetica` | Arimo or Liberation Sans |

All drawing text is upper case. Schedule text is mixed case.

### 3.2 Text sizes (pt on sheet)

| Role | Size | Colour |
|---|---|---|
| Note and tag text in rounded tags | 9.0 | `#000000` |
| Note text in square boxes, code-only tags | 10.0 (10.7 at 1 in scale details) | `#000000` |
| Dimension text | 9-10 (fraction numerals 7) | `#000000` |
| Large loose notes on NTS tile sheet | 15.5 | `#000000` |
| View sub-heading ("PLAN VIEW") | 18 regular | `#000000` |
| Detail title | 19.0 bold (16.9 on smaller details) | `#3C3C3C` |
| Detail scale line | 12.5 bold | `#3C3C3C` |
| Detail number in bubble | 16.9 bold (22 on tile sheet) | `#000000` |
| Schedule body / header | 12.28 medium / 12.28 bold | `#000000` |
| Title block: sheet number | 65.66 bold (49.25 for long numbers) | `#3E3E3E` |
| Title block: sheet title | 24.62 bold, centred | `#3E3E3E` |
| Title block: project name | 32 bold | `#2E2E2E` |
| Title block: scale value / label | 18.25 bold | `#404040` / `#ADADAD` |
| Title block: address | 12 regular | `#404040` |
| Title block: revision header / rows | 12 bold / 10 bold | `#2E2E2E` / `#3E3E3E` |
| Title block: small labels | 9.5 | `#ADADAD` |
| Title block: drawn-by | 14 bold | label `#ADADAD`, value `#404040` |
| Revision remark | 12 | `#FF0000` |

### 3.3 Stroke widths by role (pt)

| Role | Width | Colour |
|---|---|---|
| Heavy cut profile (moulding outline, wall face in profile details) | 1.42-1.44 | black |
| Cut slab / counter / floor line | 0.85-1.0 | black |
| Cut outline of wall layers; detail frame | 0.709 | black |
| Object lines beyond cut, layer lines | 0.369 | black |
| Fine object lines, tile joints, joint ticks | 0.24-0.283 | black |
| Tile joints on the tile elevation | 0.283, drawn as a pair of lines 0.55 pt apart (the 1/16 in joint at scale) | black |
| Tile outline over image-filled tiles | 1.0 | black |
| Dimension and extension lines | 0.5 (0.24 on small details) | black |
| Leaders | 0.24-0.283 | black |
| Tag box | 0.283 rounded; 0.24-0.25 square | black, white fill |
| Hidden / beyond | 0.283, dash `14.4 2.9` | black |
| Hatch lines | 0.18 | `#7A7A7A` |
| Grid / light reference lines | 0.24 | `#999999`, `#E1E1E1` |
| Detail title underline | 0.865 | `#282828` |
| Title bubble | 0.709 | `#1E1E1E` |
| Schedule grid | 0.945 | black |
| Sheet border (18 pt = 1/4 in inset) | 0.283 | `#3E3E3E` |
| Title block rules | 0.24 black; revision row rules 0.36 `#C0C0C0` | |
| Revision cloud | 1.0, scalloped arcs | `#FF0000` |

### 3.4 Fills

| Role | Colour |
|---|---|
| Wall core in section | `#EAEAEA` |
| Tile body / board in section | `#E6E6E6`, `#F4F4F4` |
| Blocking, steel, sub-top | `#CCCCCC`, `#C0C0C0` |
| Floor finish band | `#666666` |
| Stone and cement board | white with random stipple: 0.5 pt dots, `#231F20` |
| Schedule section band | `#D9D9D9` |
| Step light marker | `#FFE600` |
| Tag and dimension text knock-out | white |

### 3.5 Tags and leaders

- **Rounded note tag** (most common): white fill, 0.283 pt stroke, corner radius 4.06 pt.
  Height 16.2 pt for one line, 27.1 pt for two (10.85 pt per extra line; 6-line tag 70.2 pt).
  Width = text + about 5 pt each side. Text 9 pt, left- or right-aligned toward the leader.
- **Square note tag**: white fill, 0.24 pt stroke, square corners. Height 14.1 pt one line,
  25.9 two, 49.6 four (11.8 pt line pitch). Text 10 pt, about 1.5 pt left padding.
- **Code-only tag** (on isometric and key plan): square, 27.5-30 x 17.4 pt, 0.25-0.5 pt
  stroke, 10 pt text centred. On the key plan the same tag is drawn in red with red leaders.
- **Leader**: starts at the middle of the tag's side, short horizontal landing (15-40 pt),
  then one straight angled leg to the target. Ends in a slim filled triangle 8.9 pt long x
  3.1 pt wide. A few details end leaders in a filled dot about 3.5 pt across.
- A tag can stack a tile code over its grout note: line 1 `T-7`, line 2 `GT-2 1/16" GROUT JOINT`.
- Many leaders have no box at all (plain text at the landing), mainly on full-size profiles.

### 3.6 Dimensions

- Two terminator styles are mixed: slim filled arrows (8.9 x 3.1 pt) on the largest section,
  short 45-degree ticks with the lines overshooting about 4-6 pt on the smaller ones.
  Pick ticks for generated sheets; that matches the majority.
- Extension lines run past the dimension line by about 5 pt and stop short of the object.
- Text sits in a break in the line, centred; vertical dimensions read bottom-to-top.
  Some values sit in a small white box with 0.25 pt outline (32 x 11.9 pt).
- Units: inches with fractions, inch mark, no feet in details (`42 7/16"`, `6 9/16"`);
  heights say `A.F.F.` on a second line. Fraction numerator/denominator set at 7 pt next to
  a 10 pt whole number.
- A dimension may carry words instead of a number ("height varies - see sheet ...",
  "to 84 in AFF").

### 3.7 Detail title block (under each detail)

- Circle, diameter **33.8 pt** (0.47 in), 0.709 pt stroke, bold number centred.
- Underline 0.865 pt starts at the circle's right edge at mid-height and runs under and past
  the title (274-648 pt long; ends near the detail frame's right edge).
- Title: bold caps sitting on the underline, starting about 14 pt right of the circle.
- Scale: bold 12.5 pt directly below the underline, `SCALE:  1 1/2" = 1'-0"`.
- Detail frame: plain rectangle, 0.709 pt, title block sits 25-45 pt below the frame,
  left-aligned with it.

### 3.8 Sheet title block (right edge)

Column from x = 2403 to 2529 pt (126 pt wide, right margin 63 pt), text only, separated by
0.24 pt horizontal rules. Top to bottom: firm logo; `PROJECT:` label + name; address; `DATE:`;
revision table (two columns: revision, date; rows 13.5 pt apart); `NOTES:`; sheet title
(centred, up to 4 lines); `SCALE:` + value; sheet number; `DRAWN` + initials.
Drawing area is everything left of about x = 2340 pt.

---

## 4. Model implied

### 4.1 Finish catalog

```
Finish {
  code: { prefix, number, suffix? }      // "T", 11, "Trim" | "PT", 9, "F" | "T", 4, "B"
  section: enum (12 sections, fixed order, maps from prefix)
  status: active | not_used
  location: text                          // rooms, or item refs (MW###, DOOR###)
  description, brand, productName, color, finish, material, sku: text
  width, length, depth: Length? (value + unit as entered: in decimal, in fraction, mm, cm)
  // paint only
  sheen?: text
  // tile only
  kind?: field | trim | border | corner | base
  nominal?: {w, l};  actualModule?: {w, l}
  shape?: rect | square | hex
  defaultPattern?: stack | brick | herringbone;  orientation?: horizontal | vertical
  jointWidth?: Length (default 1/16 in);  grout?: ref Finish(GT)
  trim?: ref Finish(T..Trim);  cornerProfile?: ref Finish(TR);  edgeProfile?: ref Finish(TR)
  image?: asset                           // patterned tiles are drawn with their artwork
  // any finish
  receives?: ref Finish(SF)               // clear coat over wallcovering / stone
  parent?: ref Finish                     // "-F" flat variant, "Trim" row, A/B/C variants
}
```

Relations: grout -> many tiles; tile -> its trim row; tile -> corner and edge profiles;
wallcovering/stone -> special finish; finish -> item refs in Location.

### 4.2 Wall and its finish zones

```
Wall { layers: [core, board(type, thickness), membrane?, ...]  }
WallFace.zones (bottom to top): [
  { role: base,     finish, height }                 // often one course of the floor tile
  { role: wainscot, finish, topHeight, pattern, startRule: fullTileAtFloor,
    topTermination: bullnose | pencil | stoneCap | metalProfile | none }
  { role: field,    finish, to: ceiling | height }
  { role: rail | crown, profile, finish, height }    // picture rail, crown
]
```

- Wainscot height is a per-room (or per-wall) parameter; the typical section prints
  "height varies" when rooms differ.
- Tile layout per zone: origin = floor line, full tile first, cut course at top; horizontal
  origin chosen so cuts are symmetrical; outside corners and exposed top edges get the
  finish's profile or trim automatically.
- Joints: caulk at tile-to-floor and paint-to-tile; grout elsewhere.
- Low walls / counters: `cap { finish (SS), thickness (2 cm | 3 cm), width, overhang }`.

### 4.3 Floor finish

```
FloorFinish { field: Finish, origin, rotation,
  insets: [{ rect, field: Finish, border: Finish, corner: Finish }],
  stairs: { tread: Finish (aligned to nosing), riser: Finish (symmetrical cut) } }
```

### 4.4 Sheets and views

- `ScheduleView`: built from the catalog; fixed 12 columns and widths (section 1.1); grouped by
  section in fixed order; band + header per group; continues across sheets with repeated
  band and header; keeps `NOT USED` rows; option to show only codes used in the model.
- `SectionView`: cut plane through one wall; scale from the fixed set; break lines where the
  view is trimmed; layer fills from 3.4; auto tags for each zone (code + note), one height
  dimension per zone top, standard notes attached to layer types (membrane, caulk).
- `EnlargedView`: circular clip of an elevation or 3D view, with numbered callout bubble on
  the parent view.
- `TileLayoutView`: plan or elevation at true tile size with image fill and joint lines.
- `DetailTitle`: number bubble, title, scale (section 3.7). `Tag`: rounded note / square note /
  code-only (3.5). `Dimension`: tick style, fractional inches, optional text override, AFF flag.
- `Sheet`: 36 x 24 in, 1/4 in border, right-hand title column (3.8), revision list,
  optional revision clouds (red, 1 pt) with a red remark.

### 4.5 Standard values worth seeding

Counter 36 in AFF; bar top 42 in AFF; tile wainscot 42 1/2 in; tall tile to 84 in AFF;
picture rail 108 in AFF; base = one 12 in course; wall joint 1/16 in; membrane min 6 in AFF;
stone 2 cm / 3 cm; grab bar lengths 18, 36, 42 in as three catalog items.
