
## design.summary
Find the crossings once when the file is read, as extra edges ("seams") stored on the Mesh. Every view, the sections' behind-the-cut linework and the shaded preview then draw them through the code that already draws sharp edges. Hidden-line code, arcs.rs and lines.rs need no changes.

I built a working prototype (about 200 lines, no dependencies, no threads). It gave 0 missing and 0 false pieces on 600 random heaps of overlapping boxes. The three real test parts drew the same number of curves as before. On most meshes near 2M triangles the search adds 0.4 to 0.6 s once, against 1.5 to 3 s for every view.

One rule keeps it quiet and fast: a crossing under 31 degrees is not a line. That is the same crease rule the linework uses today, and it lets the search skip whole smooth regions.

Sections need a separate fix. Today, where two solids overlap in a cut, the hatch is wrong or missing: a rod through an unbored plate comes out as a blank hole. Outlines also run through the other solid.

It is four slices: search, drawing, sections, then docs and limits. All of drift-io is gated tier, so the owner merges them.

## design.current
- **Not drawn today.** docs/model-views-design.md lists "Lines where parts pass through each other without being joined in the modeller" under what it doesn't do.
- **Mesh** is only `vertices` and `triangles` (crates/drift-io/src/model/mesh.rs:16-19). `Mesh::read` ends by joining vertices at the same place within 1e-6 of the size (mesh.rs:23-38, 69-115). Vertices of different parts are therefore merged where they coincide. STL has no notion of parts. `bounds()` looks only at vertices that triangles use (mesh.rs:41-51), so extra vertices appended for seams do no harm.
- **Edges to draw** come from the triangles on each mesh edge: sharp if n·m < CREASE (31 degrees), open, or shared by more than two faces; otherwise silhouettes (project.rs:19, 211-269). Two parts welded along an edge already get a line, because 4 faces on one edge falls to `_ => sharp.push` (project.rs:263).
- **Circles:** `circled` chains the sharp list by vertex id, breaks where degree is not 2, and runs arcs.rs on each chain (project.rs:272-334; arcs.rs:119-164). `fits` allows min(size*1e-5, r*2e-3), needs steps of at most 31 degrees and near-even lengths (arcs.rs:45-86).
- **Hiding:** `Front::hides` / `Facet::hides` cut each edge against each triangle by comparing depth, with slack `tol*4*(1+slope)` (project.rs:501-600). Two results follow:
  - An edge that pierces another part is already split at the crossing point.
  - A line lying in a triangle's plane is not hidden by that triangle, so a seam's two own faces never hide it. No skip list is needed.
- **Coinciding linework:** pieces on the same line are merged, and straight chords along an existing ellipse are absorbed (lines.rs:256-280, 324-335).
- **Sections:** `section()` builds the kept mesh and directed outline sides (project.rs:623-720). Both consumers use even-odd: `Outline::hides` through `inside` (project.rs:800-843), and `pieces`, where a loop's role comes from how many loops hold the middle of its first side (project.rs:846-896). So with overlapping solids:
  - The overlap counts as empty: things behind it show, and a solid inside another becomes an unhatched hole.
  - Every loop is drawn whole, through the other solid.
- **Shaded preview:** `Solid::new` builds its own edge list (solid.rs:83-105) and `pieces` tests each edge against the depth buffer (solid.rs:230-285).
- **When it runs:** the app reads the mesh, then Faces, then Solid, once per file (crates/drift-app/src/app/model_ui.rs:349-353). It calls `model::views` on the UI thread at every option change (model_ui.rs:87-92). `views` clones and maps the mesh (mod.rs:253-254). A seam is the same however the model is turned or scaled, so it belongs in the read step. Notes reach the dialog through `ViewSet.notes` (mod.rs:185; model_ui.rs:701).

## design.design
**Data**
- `Mesh` gains `seams: Vec<(u32, u32)>`, indices into `vertices`, whose points are appended after the mesh's own. `mapped()` then turns and scales them for free. Seam vertices are never shared with triangles, so seam chains stay separate from the sharp-edge chains.
- `Mesh` also gains `tangled: bool`, set when the search gave up.
- A new file `model/seams.rs` has `find(&mut Mesh)`, called at the end of `Mesh::read` after `welded()`.
- Tests that build a Mesh by hand call `find` through a `#[cfg(test)]` helper, `seamed()`.

**1. Search (whole mesh against itself, one thread)**
1. Take per-triangle normals from the existing `normals()` (project.rs:166). It already gives a sliver its neighbour's normal, so slivers need no special case. A triangle whose normal is still zero is skipped.
2. Sort triangles by the Morton code of their centroid (21 bits an axis, ties by index). Put 4 in a leaf, and build an implicit binary tree as one `Vec<Node>` per level.
3. `Node` holds an f32 box rounded outwards, plus a normal cone: an axis and a spread angle. The axis is taken without sign, flipping one side when merging. Spread is `half angle between axes + larger spread + 1e-3`; 1.6 rad or more means "anything".
4. Descend with an explicit stack from (root, root). Drop a pair if the boxes are apart, or if `angle(axes) + both spreads < 31 degrees`. The second test skips a smooth region tested against itself and is exact, because such crossings are never drawn anyway.
5. At the leaves, test triangle pairs with overlapping boxes, and skip those with `|n1·n2| >= CREASE`.

Why |n1·n2|, not n1·n2: a peg and its hole have opposite normals and cross each other hundreds of times by the facets' tiny rise. The rule removes all of that.

**2. One pair (S, T), S the lower index**
- Two or three shared vertices: skip.
- One shared vertex: test normally, with that corner's distance set to exactly 0. Parts that meet at a corner share a vertex after welding, so skipping these pairs would lose real lines.
- Class S's corners against T's plane with `d > size*1e-9` as in front, everything else behind. This is the convention `section()` uses (project.rs:624-630).
- If all of S is on one side, stop. If all of T is strictly beyond `size*1e-9` on one side of S's plane, stop.
- Compute the two crossing points on S's edges, always interpolating from the lower to the higher vertex index, so the neighbouring triangle gets the same point.
- Clip that segment by T's three sides, inclusive by `size*1e-9`. Drop it if shorter than `size*4e-9`.

Why this handles touching:
- "On the plane counts as behind" gives a vertex row lying exactly on another part's face its line exactly once, from the triangles above it.
- A part resting on another gives its own bottom edge again. That edge is already drawn, and lines.rs merges it.
- A smooth surface touching a face from one side, such as a cylinder on a table, always meets it at under 31 degrees, so the crease rule drops it.
- Coplanar pairs are dropped by the same rule. Their outlines are edges already.

**3. Join**
- Sort the found segments by (S, T), so output is repeatable.
- Join end points within `size*3e-6`, the tolerance of lines.rs. Factor the cell lookup out of `welded()`.
- Drop zero-length segments and duplicates using a `BTreeSet`.
- Chain through points of degree 2. Factor the chain walk out of `circled` so both use it.
- Run the existing `straightened()` (project.rs:724). It removes the points where the crossing passes from one triangle to the next, including quad diagonals. A square-on cylinder's seam becomes an even polygon that arcs.rs recognises unchanged.
- Append the points and sides to the mesh.

**4. Drawing**
- In `edges()`, append `mesh.seams` to `sharp` before calling `circled`. Circles, hiding, dashed lines and merging all follow. Seams use `round: None`.
- In `section()`, clip each seam at the cut depth: keep it behind, drop it in front, add a point on the cut where it crosses, and drop it if both ends are on the cut (the outline draws that).
- In `Solid::new`, append seams as `Edge { round: None }`.
- Seams use the ordinary visible and hidden layers and weights.

**5. Sections of overlapping solids** (outline directions are already consistent, project.rs:668-678)
- **What the cut hides:** `Outline::hides` counts winding, not parity: nonzero is solid.
- **Hatch:** a loop is an outside or a hole by the sign of its area, not by nesting depth. A hole goes to the smallest outside loop round it.
  - If the closed loops' total area is negative, flip all of them (a file wound inside out).
  - A loop with nothing round it is always an outside.
  - Overlapping solids stay as separate hatches. `Hatch::new` gives every hatch the same pattern and origin (drift-core/src/drafting.rs:42-51), so the lines coincide and no 2D union is needed.
- **Outline:** `united(loops)` is used for drawing only; `out.cut` keeps the whole loops.
  - Split each loop where another loop crosses or touches it, giving runs.
  - Test each piece's winding at its middle, `size*1e-3` to either side.
  - Drop a run if, over more than half its length, both sides are solid and the two windings differ.
  - Equal windings on both sides mean two parts touching, so that line stays.
  - Decide by run, not by piece: otherwise short spurs are left by each crossing.
  - The wide offset keeps a peg's outline whole in its own hole, where the facets overlap by a hair. Without it the circle would come out dashed.
  - Each piece keeps the circle it had, so arcs survive the clipping.

**6. Limits and wording**
- Always on, with no setting.
- Count work deterministically, never by the clock: `nodes + pairs + 4*narrow tests`. Past 800 million (reasoned from the timings, about 6 s native), or past 1,000,000 found segments, stop, leave `seams` empty and set `tangled`.
- `views()` then adds the note: "Parts pass through each other in too many places to find: the lines there are left out".

**Known limits, to write in the note**
- Surfaces crossing at under 31 degrees get no line.
- Two round parts crossing each other come in as short lines, as joined ones do today.
- Edges of one part inside another are still drawn dashed.
- Where two overlapping parts have flush faces, both parts' edges on that face stay.

## design.slices
[
 {
  "title": "1. Find the seams",
  "files": [
   "crates/drift-io/src/model/seams.rs",
   "crates/drift-io/src/model/mesh.rs",
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/tests.rs",
   "crates/drift-io/examples/model_views.rs"
  ],
  "work": "Add Mesh.seams and Mesh.tangled. Write seams.rs: Morton order, implicit tree with boxes and unsigned normal cones, pair test, weld, chain, straighten, work budget. Call it at the end of Mesh::read. Factor the vertex joiner out of welded() and the chain walk out of circled(); don't copy them. Use ..Default::default() where Mesh is built by hand. Report the search's own time in the example, and leave no clock in the library (wasm). Do not draw the seams yet.",
  "doneWhen": [
   "New test crossing_boxes_have_every_seam_and_no_other: 600 random heaps of 5 boxes, a third with real sizes, two thirds on a whole-number grid (so faces, edges and corners coincide), and half the grid heaps turned askew and rounded to f32. Every analytic crossing point is on a seam or a box edge, and every seam is on an analytic crossing, within 4e-6 of the size.",
   "New test a_vertex_row_on_a_face_still_has_its_line: a cylinder with a ring of vertices exactly on the plate's top gives one closed seam there.",
   "New test a_peg_in_its_own_hole_has_no_seam_down_its_wall, for equal and for different facet counts.",
   "New test a_model_too_tangled_is_given_up_on: with a small budget passed in, seams is empty and tangled is true.",
   "bracket, crossed_bores and slanted_bore test files have 0 seams.",
   "The same bytes read twice give an equal Mesh.",
   "Release build, ball of 1,996,568 triangles: model_views prints a seam search of under 1 s on a 4-core cloud machine (prototype 0.4 to 0.7 s).",
   "cargo clippy --target wasm32-unknown-unknown -p drift-web is clean."
  ]
 },
 {
  "title": "2. Draw them in views and in 3D",
  "files": [
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/solid.rs",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/tests.rs",
   "crates/drift-app/src/ui_tests/model_views.rs"
  ],
  "work": "Append seams to the sharp list in edges(). Clip them in section(). Append them to Solid's edges. Add the tangled note to ViewSet.notes in views().",
  "doneWhen": [
   "New test a_rod_through_a_plate_has_a_whole_ellipse_in_isometric: a 64-sided rod through an unbored plate adds exactly one ellipse and no other curve in isometric, and adds nothing in the top and front views.",
   "New test seams_are_seen_as_rays_see_them: on random overlapping boxes from the front, top and isometric, points on analytic seams are Visible where a ray to the looker is clear. Where it is not, they are Hidden, and not Visible unless another visible line passes there.",
   "Two crossing boxes in isometric go from 14 to 16 curves.",
   "A peg in its own hole with other facets draws no more curves than before (3 ellipses in isometric; it was 21).",
   "New test the_shaded_model_has_the_line_where_parts_cross: Shot::lines gains a line at the seam.",
   "New UI test: importing crossing boxes and drawing them puts the seam on the Model edges layer.",
   "All existing model tests pass unchanged."
  ]
 },
 {
  "title": "3. Sections of overlapping solids",
  "files": [
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/tests.rs"
  ],
  "work": "Winding in place of parity in Outline::hides. Loop role by signed area in pieces(). united() for the drawn cut outline. This fixes existing wrong output and can be built before slices 1 and 2.",
  "doneWhen": [
   "New test a_rod_in_an_unbored_plate_is_solid_where_it_is_cut: the front section has 12 cut lines (it was 8) and 2 hatched pieces (it was 1). Cut level through the plate it is 4 lines, and no blank circle in the hatch.",
   "New test: two boxes overlapping at a corner give an 8-line outline, with every line on the outside of the pair.",
   "New test: a box standing on a box keeps the line between them (7 cut lines, 2 pieces).",
   "New test: a peg in its own hole, 48 facets in 64, still draws one whole circle when cut level.",
   "New test: a hollow box keeps its cavity unhatched, wound the right way and inside out.",
   "New test: an edge behind an overlap is not visible through it.",
   "The existing section tests pass unchanged."
  ]
 },
 {
  "title": "4. Docs and measured numbers",
  "files": [
   "docs/model-views-design.md",
   "FEATURES.md",
   "crates/drift-io/src/model/tests.rs"
  ],
  "work": "Move the item out of 'What it doesn't do', and add how it works and the known limits. Update the FEATURES.md entry. Add an #[ignore] baseline for the search on a 2M-triangle ball, two balls of 1M and 100,000 cubes.",
  "doneWhen": [
   "The design note states the 31 degree rule, the flush-face limit and the measured times.",
   "cargo test -- --ignored prints the three times, and they are in the PR body.",
   "No wall-clock assert in a normal test."
  ]
 }
]

## design.risks
[
 "Thin fan triangles are the slow case. A stack of 300 bored plates (1.8M triangles) took about 5 s to search with nothing crossing, though its isometric view alone took 31 s. The same stack with 20 rods through it took 36 to 42 s to search and 20 to 26 s to join. The work budget turns that second case into a note instead of a hang.",
 "The budget figure (800 million units) is reasoned from native timings. Wasm was not measured. Expect it to be slower, and check it before fixing the number.",
 "The 31 degree rule also drops real shallow crossings, such as a plate through a table at 20 degrees. For crossings where the outward normals nearly agree, a joined model would draw nothing either. Where they are nearly opposite, a joined model would draw a line and this won't.",
 "Two round parts crossing give many short lines: two balls of 9,000 triangles each added about 100 curves in isometric. The seam zigzags by the facets' rise, more than arcs.rs allows. Loosening arcs.rs for seams only is possible later; don't do it here.",
 "In sections, the size*1e-3 offset decides between touching and overlapping. A press fit deeper than that loses the line between peg and plate in the cut; a shallower one keeps it.",
 "Any code that loops over mesh.vertices, not over triangles, will now meet seam points. Today's users are unaffected, but other planned work on Mesh should know.",
 "The search needs roughly 150 MB for a moment at 2M triangles (reasoned: 40 bytes a node, 16 a sort entry). That matters most in the browser.",
 "Work by other agents on caching views or background drawing touches the same Mesh::read and views() code. Slice 3 is independent of that; slices 1 and 2 are not."
]

## design.ownerDecisions
[
 {
  "question": "Should the lines always be on, or be a setting?",
  "recommendation": "Always on. The three real test parts drew the same number of curves with it, the usual cost is well under a second, and the feature is already behind the Experimental tick."
 },
 {
  "question": "In a section, should overlapping solids be drawn as one piece (outlines inside the other solid left out), or each in full?",
  "recommendation": "As one piece. It matches what the new line says in the other views. The cost is that a solid pin in a plate with no hole disappears from a cut through both. Parts that only touch, or a peg in a real hole, keep their line."
 },
 {
  "question": "Should edges of one part buried inside another stay as dashed hidden lines?",
  "recommendation": "Leave them for now, as today. They are often clutter, but in an assembly they can be what the user wants to see, and removing them needs an inside-or-outside test for every edge."
 },
 {
  "question": "Should these lines have their own layer, so they can be hidden or thinned?",
  "recommendation": "No. Use Model edges and Model hidden. To the reader they are edges, and a fifth layer is one more thing to explain."
 }
]

## design.measured
Prototype built in a copy of the snapshot, release build, one thread, 4-core cloud machine. The source is still in /tmp/claude-0/s/652631642902/scratchpad/exp/intersections (seams.rs, project.rs, examples/seam_bench.rs), without the build output. That folder is temporary.

**Search cost, once per file** (tree build + search + join)

| Model | Triangles | Time | For comparison, one view |
|---|---|---|---|
| Ball, nothing crossing | 1,996,568 | 0.47 + 0.03 s | 2.3 to 3.0 s |
| Two balls crossing | 1,996,000 | 0.48 + 0.07 + 0.01 s | 2.7 to 2.8 s |
| 40 overlapping balls | 1,584,000 | 0.51 + 0.31 + 0.04 s | not run |
| Rough height field, nothing crossing | 977,202 | 0.29 + 0.91 s | not run |
| 100,000 separate cubes | 1,200,000 | 0.19 + 1.12 s | 1.4 to 3.3 s |
| 300 bored plates, nothing crossing | 1,800,000 | 0.56 + 5.0 s | 3.2 to 31 s |
| The same with 20 rods (1.5M seam pieces) | 1,810,160 | 0.5 + 40 + 21 s | 43 to 95 s |
| bracket.stl | 1,528 | 2.8 ms | 1 to 2.5 ms |

Times varied by up to about 45% between runs.

**Tree type.** Splitting at the median, with or without normals in the split, searched somewhat faster on some models but took 2 to 3 times as long to build. Morton order was faster overall except on the plate stacks and the rough height field (roughly level or slightly slower).

**Correctness.** 600 random heaps of 5 overlapping boxes, two thirds with coinciding faces, edges and corners, some turned askew and rounded to f32:
- 90,410 points on known crossings, 0 missing.
- 14,370 seam pieces, 0 false.
- 82,440 visibility checks from three sides on the 200 heaps with real sizes: every ray-visible point was drawn visible, and every hidden point had a line. That test did not check for hidden points wrongly drawn visible; slice 2 asks for it.

**Existing tests.** All 28 existing model tests passed with the prototype in, section changes included. The three real STL files had 0 seams and the same curve count in all ten views.

**Rod through an unbored plate.** Isometric went from 1 to 2 ellipses with no stray lines. The front section went from 8 cut lines and 1 hatched piece to 12 and 2.

**Reasoned, not measured:** wasm speed, memory use, the budget figure, the inside-out winding rule, and the look of coinciding hatches in the app.

## design.alternatives
- **Joining the parts properly (a mesh boolean).** It would also remove buried edges and flush leftovers. But it is far larger, fails on open or sloppy meshes, and is 3D modelling, which v1 excludes.
- **Finding seams per view, on the picture (a depth or face-id change).** Cheap for the shaded preview, but only as exact as pixels, and it would need its own hidden-line rules.
- **Comparing only separate connected parts.** Faster when nothing crosses, but it misses a part crossing itself, and parts welded at a shared corner count as one. The normal cones give most of the speed without that loss.
- **A uniform grid.** Poor when large plate faces and tiny fillet facets are mixed. Front already needs several grid sizes for that reason (project.rs:345-349).
- **A true 2D union for the hatch.** Unneeded, since the hatches coincide, and it adds a way to fail where outlines barely touch.
- **Storing seams beside the Mesh, not in it.** Cleaner types, but every `views` and `Solid::new` caller would have to pass and turn them.

## check.verdict
sound-with-changes

## check.problems
[
 {
  "severity": "blocking",
  "problem": "The clipped section outline (united()) comes back once the views are placed in a drawing. The design says out.cut can keep the whole loops because hatches coincide. But a Drift hatch is not free-standing: the importer looks for each hatch loop's curves among the curves already drawn and ADDS any it does not find, on the hatch's layer. So every outline that united() cuts or drops is drawn again on 'Model hatch'. The slice 3 tests look only at the ViewSet, so they pass on this broken output.",
  "evidence": "model/mod.rs add_to_document turns v.cut loops into DxfHatch loops. dxf_import.rs:3944-3985 reuses a known curve or calls on.add(doc, radius), then set_entity_layer(id, layer) with the hatch layer. drift-core/src/drafting.rs says a Fill is associative and 'stores the curves of the region's outer boundary'.\nMeasured with the design's prototype by placing views into a Document:\n- Rod in unbored plate, front section: 12 Model cut curves plus 4 extra curves on Model hatch. Today it is 8 and 0.\n- The same cut level: the pin's circle is dropped from the cut, then returns as 1 curve on Model hatch.\n- Two boxes overlapping at a corner: 8 plus 4 extra.\nWith today's code all of these cases have 0 extra.",
  "change": "In slice 3, either drop united() and draw each solid's outline whole, or make the hatch boundaries the same curves as the drawn outline. The second means a real 2D union for both, or changing add_to_document so a hatch does not need curves of its own. The first is the smallest, and it also keeps a pin visible in a section, so decide it together with the owner question. Whichever is chosen, add a 'done when' that runs add_to_document, asserts no curve lies on the Model hatch layer, and asserts that report.curves equals set.curve_count()."
 },
 {
  "severity": "important",
  "problem": "A peg in its own bored hole, with no interference in the CAD model, gets dozens of stray specks on the rim when its facets are not in step with the hole's. The design claims the rim stays clean ('draws no more curves than before'), but it checked one lucky pair of facet counts. Skipping steep pairs by |n1·n2| removes only wall against wall. The plate's top against the peg's wall is at 90 degrees, and wherever a peg facet's corner pokes past a hole facet a short piece is found.",
  "evidence": "Measured with the prototype: 100 x 60 plate, r 15 hole with 64 sides, peg r 15 through it. Isometric curve counts before -> after:\n- peg 64 sides turned 0.03 rad: 46 -> 110\n- peg 96 sides turned 0.01 rad: 46 -> 126\n- peg 200 sides in step: 46 -> 75, and from the top 5 -> 61\n- peg r 14.99 with 96 sides (a clearance fit): 46 -> 110\n- the design's kind of case, 48 sides in 64: 38 -> 15, which passes\nThe additions at 64 sides are 64 separate lines of 0.13 to 0.51 mm at the rims (z 0 and 20). gather_chords (lines.rs) does not take them up.",
  "change": "In slice 1, after joining, drop a seam piece that lies in the plane of a circle recognised from the sharp edges and between its facets' inner and outer radius (r·cos(half step) to r, plus tolerance). In slice 2, replace the single peg test with a sweep: peg facets 32, 48, 64, 96 and 200, several turns, radius equal and within the facet rise. Assert that no line shorter than a facet appears and that the count never rises above today's. Correct the claim in the design."
 },
 {
  "severity": "important",
  "problem": "Two overlapping solids with a flush corner are still hatched wrongly after slice 3, and the outline inside the other solid still shows. Welding merges the parts' shared corner vertices, so their cut outlines share a point. section()'s loop walk then runs both outlines into one self-crossing loop. The sign of its area says 'outside', but the fill comes from an even-odd region, and united() skips a loop's own sides, so it never sees the crossing.",
  "evidence": "project.rs:623-720: `next` is keyed by vertex, and the walk stops only on returning to `first`. Welding is across parts (mesh.rs:69-115). Measured on the prototype, meshes read as STL, cut level, fills found by Editor::fill_shapes:\n- Small box in the corner of a large one (solid area 400): one loop of 8 sides, hatch area 300, 6 cut lines where 4 are right.\n- Two boxes flush at one corner and crossing (solid area 450): hatch area 50.\n- Bar flush at one end (solid area 450): hatch area 300.\nThese equal today's output, so slice 3 fixes nothing here. The design's tests use an off-corner overlap, so they pass.",
  "change": "Add to slice 3: when the walk comes back to a vertex already in the current chain, split off that closed part as a loop of its own, so no loop passes a point twice. Add tests with boxes flush at a corner and flush along an edge. They should assert the hatched area found by the editor (Editor::fill_shapes, in a drift-edit test), not only the number of pieces."
 },
 {
  "severity": "important",
  "problem": "Replacing parity with winding in Outline::hides is a regression for sloppy files. If one face is wound the wrong way, points outside the solid count as winding 2, so everything beside the part behind the cut disappears. The design says 'outline directions are already consistent', which holds only for consistently wound triangles. The code supports files that are not.",
  "evidence": "project.rs edges() has the comment '(Faces wound opposite ways, as sloppy files have them.)' and turns the normal for them. inside() (project.rs, 'an odd number of its sides') does not depend on direction. Measured: a 20 mm box with one side face's two triangles flipped, with a second box standing behind the cut to its left. Parity (today) draws the second box's 4 visible lines. The prototype draws none of them.",
  "change": "Use winding only where the outline closes, meaning every vertex in `next` has as many ways in as out. Otherwise keep parity for that section. Add a test: a box with one face flipped still shows what is beside it behind the cut. Also note in the limits that a mirrored part (wound inside out) overlapping a sound one still cancels to winding 0 and looks as it does today."
 },
 {
  "severity": "important",
  "problem": "The work limit does not hold the UI thread to about 6 s, and it can make the program say something false. The units leave out the join and every later view. And the budget is spent by models where nothing crosses, which would then be told 'Parts pass through each other in too many places'.",
  "evidence": "Rerun of seam_bench on this 4-core machine:\n- 300 plates, nothing crossing: 58M nodes + 271M pairs + 4 x 77M narrow tests = 636M units in 4.8 s, 0 found. That is 80% of the 800M budget.\n- With 20 rods: 35 s to search and 21.7 s to join 4.2M found segments, about 5 microseconds each.\nReasoned from that: 800M units (about 8 s) plus up to 1M found segments (about 5 s to join) is about 13 s native before any view is drawn. It would then hand hundreds of thousands of seam pieces to `views`, which runs on the UI thread at every option change (model_ui.rs PendingModel::views). The design's own table shows a view going from 3.2-31 s to 43-95 s with 1.5M pieces. Wasm is unmeasured, as the design says.",
  "change": "Cap the found segments far lower, by what a view can take (about 100,000 after joining, or 200,000 raw), and charge each found segment to the budget. Reword the note so it is true either way, for example: 'This model is too detailed to look for lines where parts pass through each other, so any there are left out'. Measure wasm in slice 1 before fixing the number, and put both cases (300 plates, and with rods) in the slice 4 baseline."
 },
 {
  "severity": "important",
  "problem": "The 'done when' for seams and hiding is tested almost only on boxes. Every silhouette, weld-and-straighten and rim problem is on curved parts, so the tests would pass with noisy output on them. The circle recognition the goal asks for is checked on a single square-on rod.",
  "evidence": "The prototype's seams_fuzz and the visibility check use only boxed() heaps. Measured isometric counts on curved parts, before -> after:\n- ball standing with its axis square to the slab: 68 -> 69 (one ellipse)\n- the same ball lying with its axis along x: 66 -> 100 at 64 steps, 129 -> 196 at 128. The true seam is a circle, but arcs.rs's tolerance (arcs.rs fits: min(size*1e-5, r*2e-3)) is tighter than the facets' rise.\n- slanted rod through a slab, from the top: 10 -> 38\n- crossed rods at 128 steps: 12 -> 122\nThe known limits list only 'two round parts crossing each other'.",
  "change": "Add to slice 2 a ray-checked test on curved parts (rod square and slanted through a plate, ball in a plate, crossed rods). It should check both ways: seen seams drawn visible, and buried ones not drawn visible. State the expected curve counts. In the note, widen the limit to 'any crossing that is not a circle square to a round part's facets, including a slanted rod or a ball meeting a flat face, comes in as short lines'."
 },
 {
  "severity": "minor",
  "problem": "The slice 2 'done when' for the peg contradicts itself: 'no more curves than before (3 ellipses in isometric; it was 21)'. A builder cannot tell which number is before and which is after, or what to assert.",
  "evidence": "Slice 2, fourth item. For 48 sides in 64, I measured 38 curves before and 15 after in total.",
  "change": "State it as exact counts by kind, before and after, for each peg in the sweep above."
 },
 {
  "severity": "minor",
  "problem": "In the shaded preview, seams are the first lines to be lost on a detailed model. They are appended last, and drawing stops at a fixed number of lines.",
  "evidence": "solid.rs: MANY_LINES = 30_000, and pieces() breaks out of the edge loop once it is passed. The design appends seams after the other edges in Solid::new.",
  "change": "Put the seams first in Solid's edge list."
 }
]

## check.confirmed
[
 "Mesh is only vertices and triangles, welding merges coinciding vertices of different parts, and bounds() looks only at vertices that triangles use (mesh.rs:16-51, 69-115). Appending seam points does not disturb size or framing.",
 "Lines where parts pass through each other are not drawn today, as docs/model-views-design.md says.",
 "The prototype's box test reproduces: 90,410 points, 0 missing, 0 extra of 14,370 pieces, and 0 bad visibility checks.",
 "Search cost on ordinary large meshes reproduces: 2M-triangle ball 0.59 + 0.04 s, two 1M balls 0.46 + 0.06 + 0.01 s, 100,000 cubes 0.19 + 0.96 s. With 300 plates and nothing crossing it was 0.49 + 4.8 s, and with 20 rods through them 0.48 + 35 + 22 s.",
 "The seam's own two faces do not hide it: hiding needs a triangle in front by more than tol*4*(1+slope) (project.rs, Facet::hides).",
 "A square-on rod through a plate gives one clean extra ellipse in isometric, and so does a ball whose axis is square to the plate. arcs.rs needs no change for those.",
 "Today's section of a rod in an unbored plate is wrong: 8 cut lines and one hatched piece. With the prototype it is 12 cut lines in the view and 2 pieces.",
 "Where two solids overlap without sharing a corner, the editor does find both hatches whole (areas 350 and 400 for the rod in the plate), so overlapping separate hatches work there.",
 "Mesh::read runs once per file, and views() runs on the UI thread at each option change (model_ui.rs), so the search belongs in the read step.",
 "All drift-io paths are gated tier (.github/tiers.txt), as the design says."
]
