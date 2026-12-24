# Fitting the four designs together (key: fit)

Paths are relative to `crates/drift-io/src/model/` unless given in full. **[M]** means I measured it in `/tmp/claude-0/s/652631642902/scratchpad/exp/fit/repo` (tests `zz_fit` and `zz_peg`; build output deleted). **[C]** means read in the code. **[R]** means reasoned only.

## 1. Verdict

- **Build in this order:** groundwork, then linework (true-width outlines, overlap sections, seams, true-width sections, smooth curves), then update in place.
- **Changing linework does affect matching, so records must not be written until the linework has settled.** A 24-step r = 50 cylinder's side moves 0.23 mm. The matcher's "same" step allows size × 1e-5, about 0.002 mm on such a part. Free-form outlines go from 72-281 lines to 20-62 Béziers, so a type change would break any dimension on them. A drawing recorded with old linework would report changes when its file never changed.
- **Cut the cavity/crease shading slice.** Its own check found it shades outside edges and background on a plain box.
- **Everything in drift-io is gated.** The plan has 8 gated linework or record PRs, 2 auto editor PRs, 1 gated app PR and 1 auto app PR. The owner's merges are the bottleneck. PR bases must be `main`, so stacking doesn't help.

## 2. Disputed points, checked

| Point | Result |
|---|---|
| Clipped section outlines (`united()`) come back on the hatch layer | **True [C].** `crates/drift-io/src/dxf_import.rs:3957-3975` adds any hatch-loop curve it can't find and puts it on the hatch layer. |
| Today's output has no such extras | **True [M].** Bracket, crossed bores, slanted bore and plate, ten views each: `report.curves == curve_count` (256, 296, 217, 70) and nothing on "Model hatch". Make this a shared test. |
| Bringing views in one at a time (update slice 2) changes the drawing | **Not on these four models [M]:** same counts on every layer. The join tolerance does depend on the import's extent (`dxf_import.rs:3797-3800`), so the existing page-equality test must stay. |
| "Split the section loop whenever it returns to a vertex" (intersections check, problem 3) | **Dangerous as worded [C, R].** A peg and hole with equal facets are welded, so every vertex has two ways out and the walk could go a→b→a. Today it works (one circle, 4 lines, 2 pieces [M]), but only by the order ways are popped (`project.rs:688-703`). Needed rule: at a vertex with several ways, choose by angle, and go straight back only if there is no other way. |
| "A hole goes to the smallest outside loop round it" | **Ambiguous [R]** when a peg's loop coincides with its hole. Require an area clearly larger than the hole's. Today a peg out of step with its hole gives 3 pieces, with the hole as a piece of its own [M]. |
| The 20 mm widening mismatch in the update design needs each curve's 3D circle or edge | **No, one bit fixes it [M].** The bracket's counterbore edges are at x = 35 and 55, so moving that hole 20 mm puts its *left* edge where its *right* edge was. Storing which side of the line the material is on rejects that match. The 3D circle wouldn't be there anyway: these lines are outlines, on no recognised circle. A part shifted by exactly one hole pitch stays undetectable. |
| 3D preview outlines have gaps worth fixing "first" | **Minor on shafts [M].** 14 of 1,260 views drew under 95% of the outline, worst 88%, at 320 and 640 px with 32, 64 and 128 steps. I didn't test the torus or bumpy shapes. |

## 3. Conflicts between the designs

1. **`edges()` and `circled()` (`project.rs:211-334`)** are changed by both outlines and seams. The rim-speck fix also needs recognised circles inside `Mesh::read`, with no camera. So first extract a camera-free `sharp edges + circles + chains` function.
2. **`section()` (`project.rs:623-720`)** is changed by overlap sections, seams and true-width sections. Do them in that order:
   - True-width sections put a peg and its hole on exactly the same radius. Nesting by "is this midpoint inside that loop" (`project.rs:866-881`) then becomes a coin toss, so roles by signed area must land first.
   - True-width sections must also move the points where seams end on the cut.
3. **Hiding strips (outlines check) against seams.**
   - Strips must not hide the two rims or the seam they end on. Test it.
   - `Front`'s grid is sized from the mesh's own box and clamps outside it (`project.rs:372-380`). Include the strips' points in its extent.
4. **A seam that isn't a recognised circle** ends on the facets, so it stops short of the pushed-out outline by the facet error [R]. Accept it and write it in the limits.
5. **Smooth curves against sections.** A Bézier in the cut outline must be the *same* curve in the hatch loop, or it is drawn twice on the hatch layer. Leave free-form cut loops as short lines for now.
6. **Smooth curves against matching.** The fit tolerance follows the model's diagonal, so changing the size anywhere can move Bézier joints. The matcher needs a Bézier rule: lies along the old curve within about size × 5e-5, longest overlap wins [R].
7. **`Mesh.seams` against outlines and `Solid`.** Seam points belong to no triangle, so per-vertex code must accept empty groups. `Mesh` is built field by field at `project.rs:631`, `mesh.rs:111` and in tests.
8. **Text files.** Every slice edits `docs/model-views-design.md`, and FEATURES.md has the whole feature in one line (line 19). Each PR edits only its own bullet in the design note. FEATURES.md changes only in L4, L6 and U4.
9. **`tests.rs`** (1,091 lines) would be appended to by every lane. Split it first.

## 4. PRs, in order

Tiers come from `scripts/tier.py` on the file lists.

### L0. Groundwork: no change in output. Gated.
- Split `tests.rs` into `tests/{mod,outlines,seams,sections,matching}.rs`.
- Extract the camera-free sharp edges, circles and chain walk, and the vertex joiner from `welded()`.
- Move the old edge finder into the tests, for the "nothing lost" comparison.

*Done when:*
- Output is identical.
- A table test pins curve counts by kind and ink for the three STL files in ten views, so later PRs show what they change.
- A shared `placed_ok(set)` test asserts `report.curves == curve_count` and nothing on "Model hatch". Every later PR runs it on its models.

### L1. Outlines at true width, uncut views. Gated. After L0.
Outlines slice 1 with its check's fixes:
- The flat-face normal is taken only where the round face is tangent.
- A tip needs a closed fan.
- Normals are made radial on found circles.
- Faces wound the wrong way are handled.
- Several outline points are allowed on one edge.

*Done when*, besides the design's own list:
- 20 and 30 degree cones and a 20 degree dome on a plate keep both sides.
- D-shafts of 190, 200 and 220 degrees and a 10/30 degree stepped cylinder reach 50 within 1e-5.
- The 24 × 200 vase gives at most 5 chains.
- The flipped-quad cylinder has 4 curves and is 100 wide.
- Every line the old finder shows has a new one within the facet error, and the reverse.

### L2. What is hidden matches the drawn outline. Gated. After L1.
Strips added to `Front`.

*Done when:*
- The bar behind a 24- or 64-step cylinder stops within 1e-5 of the outline.
- Rims and circles are no more hidden than before.

### L3. Sections of overlapping solids. Gated. After L0, parallel with L1 and L2.
- Winding for hiding, with parity kept where the outline is not balanced.
- Roles by signed area, and the angle rule at shared vertices.
- **No `united()`:** each solid's outline is drawn whole.

*Done when:*
- A rod in an unbored plate gives 8 cut lines and 2 hatched pieces, not the design's 12.
- A box on a box gives 7 lines and 2 pieces.
- Boxes flush at a corner or an edge have the right hatched areas, by `Editor::fill_shapes` in a drift-edit test.
- An equal-facet peg still gives one circle.
- A flipped face doesn't lose what is beside it.
- `placed_ok` passes.

### L4. Seams: search and drawing in one PR. Gated. After L1, L2 and L3.
The search (`seams.rs`) can be written alongside L1-L3 as a new file; only its wiring waits. One PR avoids landing a search nobody sees.
- Drop rim specks lying in a recognised circle's plane between its facets' inner and outer radius.
- Put seams first in `Solid`'s edge list.
- Cap found segments at about 200,000 and charge each one to the budget.
- Use the truthful note: "This model is too detailed to look for lines where parts pass through each other, so any there are left out".

*Done when:*
- The 600-heap test passes.
- The peg sweep (32 to 200 facets, several turns, clearance fit) never exceeds today's counts.
- The curved ray check passes both ways.
- Wasm time is measured before the budget number is fixed.
- The three STL files don't change.
- The baselines include 300 plates with and without rods.

### L5. Sections at true width. Gated. After L3 and L4.
Outlines slice 2, plus seam ends and strips at the cut.

*Done when*, besides the design's list: a peg and its hole at the same true radius still give the right pieces, and `placed_ok` passes.

### L6. Smooth curves. Gated. After L5.
Outlines slice 3, **without** free-form cut loops. Also draw Béziers in the quick preview (`crates/drift-app/src/app/model_ui.rs:1145` skips them) and in the example (`crates/drift-io/examples/model_views.rs:120`).

*Done when*, besides the design's list: the vase is in the count test, and neighbours share a point after `add_to_document`.

### U1. Redraw in the same frame, and match. Gated. After L6.
`matching.rs` itself can be written earlier against made-up shapes. The bracket numbers must be taken again on the final linework.
- Try all three alignments and keep the one with the most "same" matches.
- Alignment (c) is uniform scale only.
- Shift by `d = kept.place(new.middle) + new.off` (`mod.rs:243-245`).
- Add the material-side bit and the Bézier rule.

*Done when:*
- Moves of 2, 10 and 30 mm on each single axis match all 256 curves as "same", with square and slanted turns and unit 25.4.
- Edits with a known answer give **zero wrong matches**, the 20 mm widening included. Curves lost is a separate limit.
- 1% and 10% scale-ups are covered.

### U2. Remember where views came from. Gated, heavy matrix. After L6, parallel with U1.
Agree the record's shape with U1 first, including `side: left | right | none` for each curve and Bézier shapes.
- Correct the "keeps nothing of the model" comment (`mod.rs:4-5`) and the same words in FEATURES.md.
- Take the next free fixture number at merge time.

### U3a. Apply: curves, points, hand edits, undo, report. Auto. After U1 and U2.
One `apply(&mut Editor)`, run first on a throwaway `Editor` and then on the real one. This is needed because fills, links, readings and refusals are decided inside `commit` (`crates/drift-edit/src/editor/solve.rs:658-776`).
- Refuse for now if a relation ties model and user geometry.
- A user's locked line gets its own point and is reported, because `commit_import` skips that check (`solve.rs:715`).
- Leftover pieces of a cut model line are named.

### U3b. Hatches, relations with pinning, crops and viewports. Auto, heavy matrix (`document/layers.rs`). After U3a.
- Start with a test of `set_constants` together with linked guides.
- If that needs a change in `solve.rs`, stop and make a separate **solver-tier** PR.
- Judge "all the model's" by points, not by who owns the line.

### U4. The command and dialog. Gated (`document.rs`, `import_ui.rs`). After U3b.
- Decide "up to date" by the redrawn curves, never by the hash.
- If the hash is the same but the curves differ, say "The file hasn't changed, but Drift now draws it differently". No version field is needed.

### U5. "The file has changed" notice. Auto. Last, after U4 has been used on real parts.

## 5. What can run in parallel

| Stage | Lane A | Lane B | Written ahead, merged later |
|---|---|---|---|
| 1 | L0 | | |
| 2 | L1, then L2 | L3 | `seams.rs`, `matching.rs` |
| 3 | L4, then L5, then L6 | | U2's core record and reading checks |
| 4 | U1 | U2 | |
| 5 | U3a, U3b, U4, U5 | | |

Don't run L4, L5 and L6 in parallel: all three edit `draw()` and `section()`.

## 6. Cut

- Crease shading, and the pixel cavity pass.
- `united()`, the clipped section outline.
- Free-form cut loops as curves.
- Alignment by stretching each axis separately.
- Storing the 3D circle or edge of each curve; one bit replaces it.
- "Update its views" in the import dialog, from the first version.
- The separate seams docs slice, folded into L4.
- The Blender link, until U4 has been used.
- Preview outline gaps: optional and small. If done, it must state its measure (under 95% drawn) and start by tracing the cause.

## 7. Still open, for the owner

1. **Overlapping solids in a section.** I recommend whole outlines and separate hatches. The seams design recommended one merged piece, which needs a real 2D union for the hatch as well.
2. **Is it all right that views and sections disagree on width between L1 and L5?** I'd say yes: it is experimental and off by default. L2 should follow L1 quickly, because between them lines behind a shaft poke past its outline.
3. **The promise in the update dialog.** Say "a lost dimension is listed", not "a wrong one can't happen". The one-pitch case can't be detected from a mesh.
4. **U3a and U3b merge themselves on green**, though they reshape user drawings. Nothing calls them until U4. If you want to read them first, ask for a review: the tier won't stop them.
5. **STEP and other CAD import (separate plan).**
   - It should fill the same places: sharp edges, circles and corner normals in L0's structure, and optional lasting edge ids in U2's records.
   - Exact edges would make L1's guesswork unnecessary for those files, but not for STL and OBJ. Settle that structure before L0 is built.

## 8. Missing work

- **Issues first.** One per PR with its "Done when"; decisions go there as comments (CLAUDE.md).
- **`docs/regression-checklist.md` has no row for model views** and there is no smoke test. Add both in U4: import, dimension, change the file, update, undo.
- **Guide and what's-new notes.** I found no mention of the feature in the guide or `docs/whats-new-draft.md`. Leave it out while it's experimental; write one page when it stops being so. That differs from the update design, which puts it in U4.
- **Design note limits** to rewrite as their PRs land: widths (L1, L5), parts passing through (L4), free-form outlines (L6), "Follow the model" (U4), and timings.
- **Time per view.** Views are redrawn on the UI thread at every option change (`crates/drift-app/src/app/model_ui.rs:86-93`), and the outline prototype was 2 to 3 times slower. Every L PR should give view times for the same three models, against L0's numbers. No clock asserts.
- **Wasm:** clippy for `drift-web` in every PR, and a real timing in L4.
- No Cargo changes are needed, so `scripts/notices.py` isn't either.