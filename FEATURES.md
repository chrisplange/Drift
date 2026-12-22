# Features

The single list of what Drift actually does today. Every line points to code. If it isn't here, don't claim it: not in PRs, docs, the website or marketing copy. A PR that adds, removes or changes a user-visible feature updates this file in the same PR (the product checker fails it otherwise).

Seeded 2026-11-09 from the command registry, importers/exporters, agent schema and solver constraint enum. Lines marked (unverified) need a check against `docs/guide/reference/tools.md`.

## Files
- New / Open / Save / Save as for `.drift` drawings. `crates/drift-app/src/commands.rs`
- Versioned `.drift` format with test fixtures. `crates/drift-core/src/document/mod.rs`
- Crash recovery of unsaved work. `crates/drift-app/src/app/recovery.rs`
- Start panel with an example drawing. `crates/drift-app/src/app/start_ui.rs`
- Import DXF. `crates/drift-io/src/dxf_import.rs`
- Import DWG (read via acadrust). `crates/drift-io/src/dwg_import.rs`
- Import vector PDF pages. `crates/drift-io/src/pdf_import.rs`
- Import SVG. `crates/drift-io/src/svg_import.rs`
- Import Illustrator `.ai`, PDF-compatible files only (through the PDF importer). `crates/drift-app/src/app/import_ui.rs`
- Export DXF. `crates/drift-io/src/dxf.rs`
- Export DWG with fills, hatches and blocks. `crates/drift-io/src/cad.rs`
- Export PDF of sheets or the model. `crates/drift-io/src/pdf.rs`
- Export SVG of the model or a sheet. `crates/drift-io/src/svg.rs`
- Export PNG of the selection or the model: clear background (or white), cropped tight, sized Auto / PPI / exact width or height; Copy as PNG to the clipboard. `crates/drift-app/src/agent/raster.rs`
- Print sheets (through PDF). `crates/drift-app/src/commands.rs`
- Export profiles for the Blender add-on. `crates/drift-io/src/profiles.rs`
- Underlays: reference drawings placed under the sketch. `crates/drift-io/src/underlays.rs`

## Drawing
- Line and polyline. `crates/drift-edit/src/tools/line.rs`
- Rectangle. `crates/drift-edit/src/tools/rectangle.rs`
- Regular polygon. `crates/drift-edit/src/tools/polygon.rs`
- Circle. `crates/drift-edit/src/tools/circle.rs`
- Arcs: centre, three-point and tangent. `crates/drift-edit/src/tools/arc.rs`
- An arc continuing a line or arc: Space cycles tangent, reverse tangent and free. `crates/drift-edit/src/tools/tangent_arc.rs`
- Ellipse. `crates/drift-edit/src/tools/ellipse.rs`
- Pen (smooth curves, Illustrator-style). `crates/drift-edit/src/tools/pen.rs`
- Slot. `crates/drift-edit/src/tools/slot.rs`
- Point. `crates/drift-edit/src/tools/point.rs`
- Construction geometry toggle. `crates/drift-app/src/commands.rs`
- Snaps: grid (along a curve too, where it crosses the grid), end, midpoint, centre, quadrant, on curve, where two curves of the drawing cross, origin, perpendicular, tangent. `crates/drift-geom/src/snap.rs`
- Smart guides: rest on a point (or click it while drawing) to mark it with a +, up to five, and line up level or plumb with it; a guide stops exactly where it meets a curve, another guide or an angle step. Rest on a line to mark it (up to three): its extension past its ends is a guide, two marked lines give where they would meet, and a line drawn beside one snaps parallel, or square from anywhere. Drawing on from an end, the directions square to its line or on along its curve are guides too. What is moved or placed lines up its base point, edges and middle with the shapes, groups, block copies and straight edges near it, with no resting. A line pulled by its end sticks lightly to the direction it had (Extension, or Along line when shorter), unless relations keep it level or plumb. Alt places freely; moves add no relation. A switch on the status bar (F11 in the AutoCAD keys, Ctrl+U in the Illustrator ones; no key by default) turns them off, with a check each for points and directions, and for objects; kept across restarts. Level and plumb from a line's own start stay on. `crates/drift-edit/src/guides.rs`, `crates/drift-edit/src/objects.rs`, `crates/drift-app/src/app/smart_guides.rs`
- Snap pie (Shift+S): each kind of snap on or off, by flick, click or its letter (a click chooses the lit pill, so with the key held near the window's edge it matches the flick); an app preference, kept for every drawing and across restarts. The status bar's Snap kinds button is lit while a kind is off that no other status-bar switch shows (not Grid, which is grid snap's switch), and its tooltip names the kinds turned off; its menu checks each kind on and off and has Snap to every kind. Object snaps (F3 in the AutoCAD keys) turns every kind but Grid off, and back on as they were. `crates/drift-app/src/app/snap_pie.rs`
- Typed lengths and angles while drawing. `crates/drift-app/src/app/temp_dims_ui.rs`

## Modify
- Move, rotate, scale, copy, mirror. A move of several things or a group is based on the nearest of their points and their centroid (the area's, for one closed outline; else the middle of their box), and B offers the centroid as a base point or pivot, marked, in all three. `crates/drift-edit/src/modify.rs`
- Moves along a line: rest on any straight line (a block copy's or an underlay's too) during a move, by G or the mouse, and X goes along it and Y square to it, for that move only; small axes ride on what is moving, at its base point, to show which way. The same key again goes to the global axis, then off. Locked, a typed distance goes that way; not locked, G takes **Along** and **Across** in place of dX and dY. Positive goes right or up, whichever the line's direction mostly is. No relation is added. Needs smart guides' points and directions on, and Preferences → Editing → Moves follow a line passed over (off by default, #774; off, a line rested on still lights up but X and Y stay global or the coordinate base's). `crates/drift-edit/src/tools/local_axes.rs`
- Set as coordinate base (canvas menu, Object menu, palette; UCS; Shift+B; or Shift+right-click what is under the pointer, which keeps what is picked, unless turned off in Preferences → Input): moves follow the picked straight line, wall or block copy (its own turn) until it is cleared, in the status bar or by the same command. Its axes stay on what was picked and follow its edits, dim while X and Y follow something else; a line rested on wins for one move, when moves follow a line passed over. For the session, not saved. Arrow keys and drawing tools keep to global coordinates. `crates/drift-edit/src/tools/local_axes.rs`
- A faint outline where a move, rotate or scale began, until it is placed: Preferences → Editing, off by default. `crates/drift-edit/src/tools/select.rs`
- Align (Shift+A; ALIGN, AL): click an edge that stays, then each edge to put flush with it, or parallel (P): one click and one undo step each, and no relation between the two. A block copy, a group, a closed shape (or one side of it), a line or a wall moves; it keeps to its side of the line (Space flips it), and a turned rectangle stays square by relations between its own sides. A ghost and a label show what would move and where; Tab steps through edges lying on each other; what its relations hold is refused, with the reason, and the edge that stays never moves. With things picked and a line picked last, Flush once and Parallel once on the quick bar and the canvas menu line the others up with it, in one undo step. `crates/drift-edit/src/align.rs`, `crates/drift-edit/src/tools/align.rs`
- Distribute (DISTRIBUTE; quick bar, canvas menu, Object menu, palette): three or more picked objects (curves, closed shapes, groups, block copies, texts, walls by their faces) spaced evenly, horizontally or vertically, by their centers or with equal gaps between the outermost two, or by a typed gap from the leftmost or topmost (negative overlaps them). One undo step and no relation; picks that are joined, or that a relation keeps from sliding apart that way, count as one object; if a relation, a locked layer or a wall it ends on holds one, or the gaps would make them pass each other, nothing moves and it says why. `crates/drift-edit/src/distribute.rs`, `crates/drift-app/src/app/distribute_ui.rs`
- Rotate tool around a base point. `crates/drift-edit/src/tools/rotate.rs`
- Continuous grab (as Blender's): during a modal move, rotate or scale, or a move by a mouse drag, the pointer is put back at the canvas's other side when it reaches an edge and the operation carries on past it; a panel or the rail under the pointer never interrupts it, and a pointer that leaves the window is brought back in the same way. It goes round as often as needed, either way on both axes; an operation started from the rail or a menu leaves the cursor where it is until it has been on the canvas. Where the system won't move the cursor (the web build), it stops wrapping without a jump. `crates/drift-app/src/app/pointer_wrap.rs`
- Rotate by reference (R again): a line from the pivot follows the pointer while the reference point is picked; turning, lines join the pivot to the reference point and to the pointer (#695). `crates/drift-app/src/overlay.rs`
- Scale command (S with geometry picked, as G moves and R rotates; the rail, Modify menu, SC): scales the picked geometry live about the middle of its box; where the pointer is when it starts is 100% (it never jumps; from the rail, where it comes back onto the canvas), and its distance from the base sets the factor (quarter steps stick, exact snaps give exact factors), or type a factor and press Enter; B picks a base point that stays put; R scales by reference: click the two ends of a length you know, then drag the end picked second to where it should reach (it follows the pointer out from the base as a handle does, from 100%, however short the reference; the reference shows at the length it comes to) or type the length it should be. Dimensions hold the sizes they drive (Alt scales them too), and Esc puts it back. Copies of blocks keep their block's size. `crates/drift-edit/src/tools/scale.rs`
- Arrow keys nudge the selection by a set distance (default 1/16" imperial, 1 mm metric, or your own; Shift ×10) or by the grid step: Preferences → Editing → Move (#693). `crates/drift-app/src/app/nudge.rs`
- Trim (click a piece, or drag across pieces as a power trim; every curve cuts, whatever is picked), extend (to the next curve, likewise whatever is picked), break at point. `crates/drift-edit/src/tools/curve_ops.rs`
- Fillet and chamfer, editable by drag. `crates/drift-edit/src/tools/corners.rs`
- A fillet may take the shorter side whole: the side goes (kept as construction for what is measured, related or annotated on it), its leaders move onto the arc, and the arc stays tangent where it runs on, its radius driven when that sets its size. `crates/drift-edit/src/modify.rs`
- A corner kept for a dimension, and a fillet's centre, drawn as a muted cross until the fillet or its lines are lit. `crates/drift-edit/src/editor/muted_points.rs`
- Join corners. `crates/drift-app/src/commands.rs`
- Linear and circular arrays, previewed on the canvas until applied (one undo step). `crates/drift-app/src/app/arrays.rs`
- Find overlapping curves. `crates/drift-app/src/commands.rs`
- Check sketch: gaps and short ends. `crates/drift-app/src/app/checker_ui.rs`
- Undo / redo. `crates/drift-core/src/document/journal.rs`
- Cut, copy, paste, paste in place. Pasted dimensions keep their value, not their formula; wall, opening and offset formulas stay linked only where the drawing's variables give the same size, otherwise dropped with a message. `crates/drift-app/src/commands.rs`, `crates/drift-edit/src/clipboard.rs`

## Offsets
- Offset curves. `crates/drift-edit/src/tools/offset_mirror.rs`
- Live offsets that follow their source. `crates/drift-geom/src/offsets/regen.rs`
- Detach an offset to plain geometry. `crates/drift-edit/src/offsets.rs`

## Solver: relations and dimensions
- Relations: coincident, horizontal, vertical, parallel, perpendicular, equal, tangent, concentric, coradial, collinear, point on curve, symmetric, smooth, midpoint, equal distance. `crates/drift-core/src/constraint.rs`
- Fix: point, X only, Y only, radius. `crates/drift-core/src/constraint.rs`
- Driving dimensions: distance, horizontal/vertical, point-to-line, radius, diameter, the gap between two concentric circles or arcs (pick one, then the other), angle. `crates/drift-core/src/constraint.rs`
- Sparse incremental solver. `crates/drift-solver/src/lib.rs`
- Automatic relations while drawing. `crates/drift-core/src/rules.rs`
- Status colours: free, fully defined, conflicting. `crates/drift-app/src/commands.rs`
- The red "N conflicting" pill picks the conflicting relations; redundant ones are marked in the Relations list. `crates/drift-app/src/app/panels.rs`
- Why won't this move? A drag of held geometry that goes nowhere, or the canvas menu's item on a point or curve, lights up the relations, dimensions and fixes holding it, says when a fix or a locked layer holds it, and names the one removal that would free it (one click, one undo step). `crates/drift-app/src/app/why_ui.rs`, `drift_solver::why_held`
- A dimension that would over-define the sketch (new, or a reference made driving) can swap with the driving dimension in its way: the new one drives, the old one becomes a reference, one undo step; or be added as a reference. `crates/drift-edit/src/editor/swap.rs`
- A typed size (angle, length or radius) never grows a round it doesn't name: where its solve would, it is solved again with that radius held, and refused with the sketch unchanged only where it can't land without flinging a side. A radius the size sets through the relations (a slot's width, Equal circles) still follows. `crates/drift-edit/src/editor/constraints.rs`
- Clear relations / clear dimensions on the selection. `crates/drift-app/src/commands.rs`
- Variables and unit-aware expressions; Parameters panel. `crates/drift-core/src/expr.rs`
- Metric and imperial units. `crates/drift-core/src/units.rs`
- Options: saved variants (values only or whole sketch). `crates/drift-core/src/params.rs`
- Curvature combs. `crates/drift-app/src/commands.rs`
- Solves ease into place (typed values, new relations, undo, redo) over 120 ms; display only, never while dragging; Preferences → Interface → Animate solves (on by default), and reduced motion in the browser turns it off. `crates/drift-app/src/motion.rs`

## Walls and openings
- Wall tool with thickness. `crates/drift-edit/src/tools/wall.rs`
- Picking: a click on a wall (a face, an end, its fill, its centreline) picks the segment there; Shift adds segments, Ctrl takes them away; a double-click, or Tab then a click, picks the whole wall; a box picks whole walls. Delete, Move, Copy, relations and temporary dimensions act on the segments picked; thickness, justification, fill, layer, joins and Explode are the whole wall's. A segment copied is a wall of its own, with its doors. `crates/drift-edit/src/build.rs`
- Temporary dimensions of the clicked wall segment: length, distance to other walls, thickness; face to face (the clear distance, lengths inside the corners), or between centrelines by preference. `crates/drift-edit/src/temp_dims.rs`
- Temporary dimensions of a picked door, window or opening: its width, and its distance each way along the wall to the next opening, a wall's face or the wall's end; from its middle, or its jambs by preference. Typing one slides or sizes it. `crates/drift-edit/src/temp_dims/ends.rs`
- A click on the square at an end of a wall's or opening's temporary dimension steps it: near face, centreline, far face; near jamb, middle, far jamb. The far one drags onto other geometry. `crates/drift-app/src/app/temp_dims_ui.rs`
- Wall joins: join / unjoin with corner cleanup. `crates/drift-geom/src/walls/mod.rs`
- Walls from lines or curves. `crates/drift-edit/src/walls_from_lines.rs`
- Explode walls. `crates/drift-edit/src/walls.rs`
- Doors, windows and openings in walls. `crates/drift-edit/src/tools/opening.rs`
- Opening properties in the Inspector. `crates/drift-edit/src/openings_props.rs`
- Moving walls and openings: a door picked alone (by a click or a box) slides along its wall with G, a drag or the arrows; picked with its wall it moves with the wall, keeping its place along it. Walls turn and scale by their centrelines. Duplicate of a door picked alone copies it into the same wall, beside it. `crates/drift-edit/src/build.rs`
- Door jambs: a frame at each side of the cut, drawn with the door's symbol; face width and depth set in the Inspector. `crates/drift-edit/src/library/hosted.rs`
- Wall centrelines display. `crates/drift-app/src/app/wall_ui.rs`

## Fills and hatches
- Solid fills of closed areas. `crates/drift-edit/src/tools/fill.rs`
- Hatch patterns. `crates/drift-draft/src/hatch.rs`
- Pattern library in sections (ANSI, ISO, Materials, Finishes, Site, Decorative); finishes are real size. `crates/drift-draft/src/pattern.rs`
- Patterns with true arcs and circles (penny round, fish scale, arabesque). `crates/drift-draft/src/hatch.rs`
- Pattern browser: sections, swatch grid, search, Recent and Favorites. `crates/drift-app/src/app/pattern_browser.rs`
- Tile, plank and brick made to size, with joint width and layout; tile count and smallest cut; center a unit or a joint. `crates/drift-app/src/app/hatch_ui.rs`
- H with the Fill tool on switches between the last hatch and Solid. `crates/drift-app/src/app/fill_ui.rs`
- Edit fill. `crates/drift-app/src/app/fill_ui.rs`
- Closed-area detection. `crates/drift-geom/src/regions.rs`
- Paper fill: opaque, in the paper's colour (the canvas's background on screen, white in print, a WIPEOUT in DWG and DXF R2018 blocks), to hide what it covers. Chosen beside Solid and Hatch; over the AI link `add_fill` takes `"paper"`. `crates/drift-core/src/drafting.rs`, `crates/drift-app/src/output.rs`

## Annotation
- Dimensions: aligned, linear, angular, radial, ordinate. `crates/drift-edit/src/tools/dimension.rs`
- Chain and baseline dimensions (the Dimension tool's Chain / Baseline mode): click a base point or line, then entities in a row; each click adds the next dimension from the one before, all on one line (it moves out past a point that reaches it), until Esc, Enter or right-click; each link is one undo step. On a sheet the row goes on as the sheet's own reference dimensions, all through the viewport of the first pick (B switches chain and baseline there too). `crates/drift-edit/src/tools/dimension.rs`
- Dimensions to block copies: the Dimension tool picks a copy's ends, midpoints, centres, lines, circles and arcs, and its box's corners, side middles and centre and its insertion point (model and sheets); reference only, they follow the copy and block edits. `crates/drift-edit/src/block_dims.rs`, `crates/drift-core/src/document/block_refs.rs`
- Align and space dimensions: Align picked dimensions (on the first one's line) and Space picked dimensions evenly (between the outermost two), one undo step each; a dragged label snaps level with a parallel dimension's line, with a dashed guide (Ctrl places freely). On a sheet the same for its own dimensions, on the paper, across its views. `crates/drift-app/src/app/dim_align.rs`
- Measure tool (Ctrl+D; MEASUREGEOM, DIST, AREA): two points (every snap) give distance, ΔX, ΔY and angle; a point then a line or circle, the distance to it; a click inside a closed area, its area and perimeter. Shown at the cursor and in the status bar until the next pick or Esc, copied as text with Ctrl+C; nothing is added and there is no undo step. On a sheet, the paper and the model distance. Same numbers as the AI link's `measure`. `crates/drift-edit/src/tools/measure.rs`, `crates/drift-edit/src/measure.rs`
- Single and multi-line text, edited in place (Ctrl+B / Ctrl+I or the Inspector: whole-text bold, italic). `crates/drift-edit/src/tools/text.rs`
- Several texts picked (with or without other things): the Inspector sets height, angle, align, spacing, font, bold and italic on all of them; a value they don't share reads Mixed, and the others stay as each has them. Several notes picked: size, bold, italic and align the same way. One change, a dragged value included, is one undo step. `crates/drift-app/src/app/text_ui.rs`, `crates/drift-app/src/app/note_ui.rs`
- Paper text sizes (the drafting text height and its overrides, the Text tool's height, a note's size, a sheet note's and sheet dimension's text height) are shown in the drawing's text-size unit, in, mm or pt (Drawing settings › Units › Text sizes; unset, in for an imperial drawing and mm for a metric one), and typed in any of them (`1/8"`, `3mm`, `10pt`; a bare number is in the unit shown). Saved with the drawing. `crates/drift-core/src/units.rs`, `crates/drift-app/src/theme.rs`
- Typing or dragging in a field is one undo step for that field and that thing: a second view, sheet, group or block, another field, or coming back to the field later is a step of its own. `crates/drift-app/src/app/typing.rs`
- Leaders and notes, typed straight onto the canvas or sheet (Ctrl+B / Ctrl+I: whole-note bold, italic). `crates/drift-app/src/app/note_ui.rs`
- Centre marks. `crates/drift-edit/src/tools/annotate.rs`
- Section and elevation marks: a flag at each end of a section's cutting line (clear of the line's ends) and one at an elevation mark, each a circle with a wedge pointing the way the mark looks, the wedge's sides tangent to the circle; the label and the sheet stay upright. Three styles for the drawing (Drawing settings › Drafting › Marks): Teardrop ring (a ring and solid wedge, the label over a short rule over the sheet), Solid teardrop (the default: one solid shape, its text cut out in the paper's colour) and Ring with caption (the label alone in the ring, the sheet beside it away from the wedge and the line). Text inside a circle always fits it (a long sheet number is set smaller), the sheet ranking under the label by size as well as weight. The same on the canvas, on sheets and in PDF and SVG; CAD model space (DXF, DWG) has no paper to cut text out of, so a solid teardrop is written there as a teardrop ring. `crates/drift-app/src/flags.rs`, `crates/drift-app/src/notes.rs`
- Annotation scale with auto-scale: the scale the model's dimensions and notes are laid out for (the model itself is full size), in Drawing settings › Drafting, a sheet's Inspector and the status bar (click to change it). `crates/drift-app/src/app/scale_menu.rs`, `crates/drift-app/src/app/panels.rs`
- Views at the annotation scale show the model's dimensions and notes; a new view at another scale starts with them off and offers Bring onto sheet, and one turned on there says they may crowd (#426). `crates/drift-core/src/sheets.rs`, `crates/drift-app/src/app/sheet_editor.rs`
- Fonts. `crates/drift-core/src/fonts.rs`

## Sheets
- Sheets (page layouts). `crates/drift-core/src/sheets.rs`
- Views on sheets: add by region, crop, align, delete; duplicate a view with its geometry, notes and dimensions (and its sheet notes and dimensions) in one undo step. `crates/drift-app/src/app/views_ui.rs`, `crates/drift-edit/src/views.rs`
- Detail views called out on a sheet (Shift+V): circle or box part of a view, place its enlarged detail; the outline and letter stay tied to it and drag. `crates/drift-app/src/app/detail_ui.rs`
- Sheet editor and preview. `crates/drift-app/src/app/sheet_editor.rs`
- Title block, revision table and view title text, scale and paper size typed where they are on the sheet (Tab to the next field, Esc puts it back). `crates/drift-app/src/app/sheet_fields.rs`
- Title block templates (#445): a sheet's Title block › Template › Load… draws it from a `.drifttb` file, kept in the drawing: a border, and a block in the border's corner or a strip across it whose items keep to their pins (left, right, stretch, scale), show only between set widths (and with or without a logo), and are lines, boxes, fills, texts (bold, capitals, tracking, colour, fitted to a width), label-over-value fields, cells and a logo box, with `{tokens}` for the sheet's fields (`{company|Title}` for a stand-in). Save… writes the sheet's title block as one (ISO 7200 and ASME Y14.1 exactly as they are; the modern strip as a stretching strip in its manner), with the drawing's logo; On every sheet spreads it. The last one loaded is what new sheets start with (Preferences › General clears it). No editor yet: a template is edited as a file. `crates/drift-core/src/title_template.rs`, `crates/drift-draft/src/sheet.rs`, `crates/drift-io/src/title_blocks.rs`, `crates/drift-app/src/app/title_block_ui.rs`
- Leave items off sheets. `crates/drift-app/src/app/visibility_ui.rs`
- Notes, leaders and reference dimensions on a sheet (paper space), tied to the model through a view. `crates/drift-core/src/sheet_annotations.rs`
- Sheet notes and dimensions picked together and with views (Shift/Ctrl-click, box, Select all): moved, nudged, deleted, copied, cut, pasted (Ctrl+V to the pointer, Ctrl+Shift+V in place, other sheets too) and duplicated (Shift+D). A note whose leaders all point into moved views goes with them. Nothing is pasted into another drawing. `crates/drift-app/src/app/sheet_select.rs`, `crates/drift-edit/src/sheet_copies.rs`
- A sheet note's leaders: add (a "+" beside the text, Add leader), re-attach (drag the end, Re-attach) to geometry in any view, a block copy's curves or the paper, shape, and delete one; pasted into another view they point at what is there. A leader on a block copy keeps its spot in the model, not the copy. `crates/drift-app/src/app/sheet_leaders.rs`, `crates/drift-edit/src/sheet_leaders.rs`
- A sheet dimension whose measured end a view crops away stops at the view's frame with a break mark; angles aren't cut. `crates/drift-app/src/dim_crop.rs`
- Move or copy the model's notes and dimensions onto a sheet, where they are in the model, seen through the view, as SolidWorks brings model dimensions into a drawing (text and arrows at paper size). `crates/drift-edit/src/sheet_annotations.rs`
- Driving dimensions set from a sheet: double-click one where a view shows it, or a sheet dimension measuring what a model dimension drives, and type a value; the model follows. Sheet double-clicks count clicks in pairs, so two in a row both register, and they and picks reach as far as the canvas's. Bring onto sheet skips what the sheet already has. A new annotation scale keeps dimension labels where they are in the model. `crates/drift-app/src/app/sheet_annot_ui.rs`, `crates/drift-core/src/document/sheets.rs`
- Page frame. `crates/drift-draft/src/page.rs`

## Blocks, groups, layers
- Make block from a group. `crates/drift-edit/src/blocks.rs`
- Place block copies; Esc or a right-click ends the placement. `crates/drift-edit/src/tools/place_block.rs`, `crates/drift-app/src/app/view.rs`
- Parametric blocks: a block keeps the relations, dimensions and variables it was drawn with (Make block, and Finish editing through a copy that isn't turned, mirrored or scaled); a copy takes values of its own in the Inspector (Values), typed, or for a plain length dragged like any number field, stepping an inch at a time (10 mm in a metric drawing), one undo step a drag, solved apart from the drawing and kept in the block; Reset values; Make unique. `crates/drift-edit/src/parametric.rs`, `crates/drift-app/src/app/blocks_ui.rs`
- Types of a parametric block: a named set of values (a bed's Queen) that says every plain value, so the block as drawn can change without it; a copy is of a type or of none, and its own values are changes on top (typing another type's values never makes it that type); add, save a copy's values as a type, set a copy's type, rename, reorder, edit a type's values (its copies follow; own values stay), delete with another in its place. Space in the Place block tool steps to the block's next type (through its types, then no type, and round again). Over the AI link: `save_type`, `set_type`, `place` with `type`. `crates/drift-edit/src/parametric.rs`, `crates/drift-core/src/blocks.rs`, `crates/drift-app/src/app/blocks_ui.rs`
- Type picker: one popover for the picked copies' type, opened from the Inspector's Type field or from the chip beside the copies on the canvas (`Bed – Two Pillows · Queen`, `· changed` with values of the copy's own, `3 types` for a mixed pick). A row for each type and one for no type: its name, its outline (every row at one scale, so a king looks bigger than a twin), and only what it would change on the copy. The search field has the keyboard on open and matches names and values. The arrow keys or the pointer light a row and the canvas shows the copies as that type; Enter or a click makes them so in one undo step, Esc leaves them. Under the rows: Save as type (the copy's values as a new type), Update the type from the copy (says how many copies follow and how many keep values of their own), Reset values, and an offer when the copy's own values are another type's (never a silent switch). A row's menu renames the type, picks every copy of it, opens the types table to make every copy of it another type, or deletes it; one in use asks what its copies become. Edit types… opens the table. While a type's update from a copy is asked, the canvas outlines the copies it applies to. In the Inspector, a value of the copy's own has a revert button. Change type… (Alt+T, or TYPE in the command search) opens it at the pointer, and a copy's right-click menu has it too. `crates/drift-app/src/app/type_picker.rs`, `crates/drift-edit/src/parametric/picker.rs`
- Types table: a parametric block's types as rows and its values as columns, in a window over the canvas (Edit types… in the type picker or a copy's right-click menu, or Shift+Alt+T with copies of the block picked). A cell is typed over and applied with Enter (Esc leaves it): a name renames the type, a value changes it and every copy of the type follows, those with values of their own keeping them. While a row is edited the window says how many copies that applies to and how many keep their own values, and the canvas outlines them. A row is dragged by its grip to another place in the block's list of types, or stepped with its arrows; Add type adds one with the block's values as drawn. Rows copied from a spreadsheet are pasted in with Ctrl+V or Paste rows: a type's name, then its values in the table's order or under a heading row that names them; a row named like a type updates it, any other is a new type, all in one undo step, and a row that can't be drawn refuses the whole paste and is named. Copy table puts the table on the clipboard the same way. A row's menu picks every copy of the type, makes every copy of it another type (their own values kept on top, one undo step) or deletes it. `crates/drift-app/src/app/types_table.rs`, `crates/drift-edit/src/parametric/table.rs`
- Value limits and Check types (#607): the types table's Min, Max and Step rows say what each of a parametric block's values may be (typed with units, emptied for none; a step counts from Min). A value typed for a copy or a type, or pasted, that breaks them is refused, naming the limit; values already there stay as they are. A copy's value dragged in the Inspector keeps within them and steps by the Step. Check types draws the block with every type, every copy's own values, the block as drawn, and each limited value at its Min and Max (and every Step between, up to 40), and every value at its Min together and at its Max, and lists what breaks a limit or can't be drawn (a relation can't hold, a curve collapses, the shape turns over). `crates/drift-edit/src/parametric/check.rs`, `crates/drift-app/src/app/types_table.rs`
- Types in Drift script: `place c1 bed at 0,0 type "Queen"` places a copy of one of the block's types; `type c1 "King"` and `type c1 none` change a copy's type; `type c1 save "Wide"` makes the copy's values a new type. A type the block doesn't have fails the script and names the ones it has. `crates/drift-app/src/agent/script/`
- Blocks panel: New block (a name and Make) and the library, with one search field. A search also finds the drawing's own blocks (by name or type), under This drawing, each with its count of copies, even a block with none: click to place copies; right-click to place a type, open Edit types…, select all copies or delete the block. With no search the drawing's blocks aren't listed (#615). A block is renamed, given a base point and marked as a Blender profile from a picked copy's Inspector. `crates/drift-app/src/app/blocks_ui.rs`
- Delete a block with all its copies: Delete block… in a picked copy's Inspector or a found block's right-click menu, asking first when it has copies; one undo step (#615). `crates/drift-edit/src/blocks.rs`
- Save block as…: a picked copy's Inspector, right-click menu or the Object menu (`WBLOCK`), or a found block's right-click menu, saves the block as a file of its own, at its base point: a `.drift` with its fills, relations, dimensions, variables, types and limits, which opens as an ordinary drawing, or a DWG or DXF of its plain shape (#775). `crates/drift-app/src/app/block_files_ui.rs`, `crates/drift-edit/src/block_files.rs`
- Insert block from file… (File and Object menus, Blocks panel, palette `INSERT`; or drop the file and choose Insert as a block): a `.drift`, DWG or DXF comes in as a block and is placed. A file with blocks of its own asks: the whole drawing, or one of them. The same block again is the one the drawing has; another of the same name becomes `Name (2)`. One undo step (#775). `crates/drift-app/src/app/block_files_ui.rs`
- Library folders (Preferences → Blocks, kept across restarts): every `.drift`, DWG and DXF in them and their subfolders (the categories) is listed in the Blocks panel beside the built-in library, types included, under the same search; click to place. A file that can't be read is left out with a note (#775). `crates/drift-app/src/app/block_folders.rs`
- Export library… (Preferences → Blocks, File → Export): the built-in library as `.drift` files in a folder, to edit and use as a library folder; a file changed since is never overwritten. The built-in library can be hidden (#775). `crates/drift-app/src/app/block_files_ui.rs`
- Blocks to and from files over the AI link (`blocks` ops `save_file` and `insert_file`) and in Drift script (`save chair to "chair.drift"`, `insert chair from "chair.drift"`); a script or batch that fails writes no file (#775). `crates/drift-app/src/agent/blocks.rs`, `crates/drift-app/src/agent/script/`
- Purge unused blocks (Object menu, palette `PURGE`): deletes the blocks with no copies, such as those Add all brought in (#615). `crates/drift-edit/src/blocks.rs`
- Built-in block library (Blocks panel): doors, windows, kitchen, bath, furniture, lighting, laundry and utility, in US sizes. Furniture and lighting families are parametric blocks: one block for a family, each standard size a type of it, any other size a value typed on a copy (US sizes are written in inches in any drawing, a queen bed 60 in wide and never 1524 mm; a plain number typed reads in the drawing's units). They come in US sizes and in real metric sizes (a 160 × 200 cm bed, a 150 mm downlight), as types of the same block: the panel shows the sizes of the drawing's units (a search finds both), and the drawing's own come first among a block's types. Lighting: recessed downlight, ceiling light, pendant, wall sconce, linear light, track, ceiling fan with light, floor lamp, table lamp. `crates/drift-edit/src/library/`, `crates/drift-edit/src/library/par.rs`
- Type a new name into a dimension to make its value a variable. `crates/drift-edit/src/editor/constraints.rs`
- Parametric blocks over the AI link and in Drift script: `blocks` make reports what a block kept (`parametric`, `variables`), place takes `values`, `set_values` and `reset_values` change copies, and copies list their values; in script, `place c1 table at 0,0 with W = 900 mm`, `values c1 W = 900 mm` and `values c1 reset`. `crates/drift-app/src/agent/blocks.rs`, `crates/drift-app/src/agent/script/`
- Explode block copies to groups. `crates/drift-app/src/app/blocks_ui.rs`
- Library blocks that stand on the floor (kitchen, bath, furniture, laundry and utility, floor and table lamps) are opaque: a paper fill in each area they enclose hides a floor's hatch or the grid beneath a copy, under a countertop's light fill. Doors, windows, ceiling lights and wall cabinets (hidden lines) stay see-through; chairs at a dining table do too, under its top. `crates/drift-edit/src/library/mod.rs`, `crates/drift-edit/src/library/furniture.rs`
- Restaurant dining tables have an Overhang (per copy or type; 0 is flush): the chairs tuck that far under the table, and the top's paper fill hides their hidden lines on the canvas, PDF, SVG, DWG and DXF R2018. The chairs are block curves drawn under the block's fills, whether or not fills are stacked, and stay so through Explode, Make block and Edit block. The hidden lines still pick and snap. DXF R12 can't mask: they show there. Drift's own DWG and DXF import doesn't read the WIPEOUT back. `crates/drift-edit/src/library/furniture.rs`, `crates/drift-edit/src/stack.rs`
- End chairs on the restaurant tables with chairs along their sides (2, 4, 6 and 8 Top): two boxes in a picked copy's Inspector, one for each end, named as the ends stand on the canvas (Left and Right, or Top and Bottom), put a chair at either end or both. Several tables can be ticked at once. The copy keeps its place, type, own values and dimensions; one undo step. Each arrangement is a block of its own (`Dining Table – 6 Top, Left End`), so a table whose block was edited can't be ticked. `crates/drift-edit/src/parametric/end_chairs.rs`
- Desk with a task chair (Desk – Task Chair: 48″ × 24″, 60″ × 30″, 72″ × 30″ and metric sizes): Width, Depth and Overhang as the dining tables have; its corners rounded 1/2″; the chair faces the desk, centred, tucked Overhang under the top, which hides it. The task chair on its own: Chair – Task. `crates/drift-edit/src/library/furniture.rs`
- Group, ungroup, rename. `crates/drift-app/src/app/groups_ui.rs`
- Layers panel. `crates/drift-core/src/layers.rs`
- Drawing on a locked or hidden current layer: the tool doesn't start, the status bar names the layer, and a click on the message unlocks and shows it (#692). `crates/drift-app/src/app/layer_guard.rs`
- Draw order (front / back). `crates/drift-app/src/app/arrange_ui.rs`

## Selection and view
- Selection filters: points, edges, areas, fills, text, annotations, blocks/groups. `crates/drift-app/src/commands.rs`
- Box select and Shift/Ctrl modifiers (Shift adds, Ctrl toggles: clicks and boxes). `crates/drift-edit/src/tools/select.rs`
- Lasso: in the Select tool's flyout on the rail (right-click or hold Select; S again switches between them; LASSO in the command search), a drag from empty canvas draws a freehand outline that closes back to its start. With Select, Alt+drag (Option on macOS) draws one too; with Lasso, Alt+drag draws a box. It picks exactly as a box does: a window lasso (first dragged right) takes what is wholly inside, a crossing lasso (first dragged left, dashed) what it touches; Space swaps them while drawing. Shift adds, Ctrl toggles, locked and hidden layers are left alone, and groups, walls, fills, text, block copies, dimensions and notes are picked whole as with a box. Concave and self-crossing outlines work. `crates/drift-geom/src/lasso.rs`, `crates/drift-edit/src/tools/select.rs`
- Pan, zoom, zoom to fit, zoom to selection. `crates/drift-edit/src/tools/view.rs`
- Grid and origin axes; grid spacing Auto or fixed (typed length, divisions per major square, View → Grid spacing). `crates/drift-app/src/commands.rs`, `crates/drift-render/src/frame.rs`
- Right-click context menus. `crates/drift-app/src/app/context_ui.rs`
- Pies, one look and one flick-or-click model (`crates/drift-app/src/app/pie_style.rs`): relations pie (Q, `pie.rs`), Selection filter pie (Shift+Q, `select_pie.rs`), snap pie (Shift+S, `snap_pie.rs`). Hold the key and flick, or tap it and click; each pill's letter chooses it while the pie is open.

## UI
- Command palette with CAD aliases (LINE, TRIM, HATCH…). `crates/drift-app/src/app/palette.rs`
- Tool rail: Select (Lasso in its flyout) and Measure at the top, then Draw, Build, Transform (Move, Rotate, Scale, Mirror, Array), Modify (Offset, Trim, Fillet) and Annotate, each in the menus' order; a family shows its last used, and right-click or a hold opens the rest. Icons only, or rows with names (Show tool names at its foot). `crates/drift-app/src/app/rail.rs`, `crates/drift-app/src/commands.rs`
- Assignable keyboard shortcuts with presets (Drift default, AutoCAD-style, Illustrator-style, your own): Preferences → Input. `crates/drift-app/src/keymap.rs`
- Dockable panels: Inspector, Layers, Blocks, Sheets, Parameters; reset layout. `crates/drift-app/src/app/dock_ui.rs`
- Themes: light, dark, Midnight, Obsidian, follow system. `crates/drift-app/src/commands.rs`
- Colour picker: preview, hex, HSL / RGB / OKLCH sliders with typed numbers, an eyedropper for anything in the window, and swatch groups (this drawing, recent, Tailwind, Material, Apple, RAL Classic, AutoCAD colour index, Drift's own palettes, the user's own groups kept in settings), always led by the unset swatch (Ink, By layer, Match stroke). `crates/drift-app/src/colour/picker.rs`
- Preferences and drawing settings. `crates/drift-app/src/app/start_ui.rs`
- Update check. `crates/drift-app/src/app/update_ui.rs`
- Report a problem; show logs folder. `crates/drift-app/src/commands.rs`
- Web version, on the website at `/app/`: the full app without the AI link. It opens and saves files through the browser and keeps the drawing between visits. `apps/web/src/main.rs`, `.github/workflows/website.yml`

## Automation and AI
- Standalone stdio MCP server. `apps/mcp/src/router.rs`
- Agent tools: files, geometry, relations, dimensions, fills, text, offset, fillet/chamfer, trim/extend/split, transform, measure, analyze, render, batch, undo/redo, import, export, layers, blocks (make, place, explode, block ↔ group). `crates/drift-app/src/agent/schema.rs`
- Render to PNG with ids and status colours. `crates/drift-app/src/agent/render.rs`
- Analyze: DOF, conflicts, open ends, closed areas. `crates/drift-app/src/agent/analyze.rs`
- Drift script (rooms, walls, openings, grids, arrays, relations, dimensions; one undo step). `crates/drift-app/src/agent/script/run.rs`
- AI link (Labs): an AI client drives the open window. `crates/drift-app/src/app/link_ui.rs`
- UI control channel (`drift --control PORT`, localhost, token file): a script works the interface (resize, inspect widgets by name, pointer, keys, typing, window stills), with input fed to egui, never the OS; for demo recordings. Runs with its own settings (`DriftControl`). `crates/drift-app/src/control/mod.rs`
- Blender add-on imports Drift profiles. `integrations/blender/drift_profiles` (unverified: behaviour)

## Not features (don't claim)
- Block files, limits (#775):
  - An inserted block is a copy of the file's: it doesn't follow the file when that changes (no XREF-style links).
  - A DWG or DXF block is its plain shape: no relations, dimensions, variables or types. A block defined in a DWG or DXF but never placed there isn't offered.
  - Library folders and Export library… are in the desktop app only.
  - The exported library has one file for each parametric family, its sizes as types; the plain blocks (doors, windows, kitchen, bath, laundry) are one file for each size.
- Parametric blocks, limits (#607):
  - A copy's values change sizes and positions only: they can't add or remove curves (a two-seat and a three-seat sofa are two blocks).
  - Edit block opens the block as drawn, not with the picked copy's values.
  - A block keeps relations only when edited through a copy that isn't turned, mirrored or scaled; through another copy it is edited as plain curves and Finish says what was left out. Its base point can't be moved during an edit through a turned copy.
  - A drawing variable with the same name and another value is not the block's: the block's is `Name_2` while it is edited.
  - A value is refused when the block can't be solved with it, a curve collapses or the shape turns over; flips the solver doesn't report (#344) are not caught, by a copy's values or by Check types.
  - Check types is in Drift only: the AI link and Drift script keep to a block's limits but don't set them or check types.
  - The AI link and Drift script set copies' values but don't edit a block's own sketch (Edit block is in Drift only).
  - So a library family whose sizes differ in what is drawn is one block for each count: beds by pillows and nightstands, sofa and loveseat by seats, dining tables by chairs (their end chairs are ticked on a copy, which changes its block), a track by its heads (#610).
  - The library's doors, windows, kitchen, bath, and laundry and utility blocks are still one plain block for each size. A drawing made before furniture became parametric keeps its plain furniture blocks; nothing turns them into types.
  - Restaurant dining tables come in US sizes only, 30″ deep (24 to 96 wide), squares of 36 and 42, rounds of 24 to 60, their 20 × 22 chairs flush with the edge until an Overhang tucks them under; the dining chair is one plain 20 × 22 block, and the lounge and desk chairs come in one size each (a named type, in inches); its doors, windows, kitchen, bath, and laundry and utility blocks have no metric sizes of their own in the panel's furniture sense (doors and windows follow the drawing's size set).
- Script `room … walls` making real walls; it makes offset lines today (#314).
- Non-PDF-compatible `.ai` files.
- XREF palette alias target. (unverified)
