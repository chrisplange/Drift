
## design.summary
Interpolated normals alone do not fix width. Where they turn side-on is still a point on a flat facet, so a cylinder comes out exactly as narrow as today (measured) and never wider than the mesh. The fix is a second step: push each such point off the facet, onto the circle the edge was cut from if arcs.rs found one, otherwise onto a cubic built from the two end normals. That one mechanism gives both exact widths and points clean enough to fit. No separate cylinder/cone recovery is needed.

I built a working prototype of this and measured it. A cylinder of r = 50 (24 steps, turned off-axis) is 49.7656 wide on each side today and 50.0000 with it. Slant-cut cylinders, cones and pointed tips keep their simple line count. A 32-step sphere is one circle instead of 32 to 52 lines. Tilted ellipsoid and torus outlines drop from 72-281 lines to 10-46 curves, with end-to-end error of 0.011 to 0.015 mm at the loose tolerance and 0.003 to 0.005 mm at the tight one, against 0.07 to 0.11 mm today (more at the inner outline's sharp points). All 28 existing model tests pass, and line and curve counts are the same all 24 ways round on six more shapes.

Build it as three PRs: exact outlines; sections to match; smooth curves. All three touch crates/drift-io, so all are gated tier and the owner merges them.

Reference prototype, rough and to be rewritten rather than merged: /tmp/claude-0/s/652631642902/scratchpad/exp/outlines/src/crates/drift-io/src/model/{contour,project,lines}.rs. It has one known hole, two flat faces meeting under 31 degrees, covered in the design.

## design.current
Paths are under crates/drift-io/src/model/ unless given in full.

- **Which edges are outlines.** `edges()` (project.rs:211-269) looks at each mesh edge with two faces. Meeting at more than 31 degrees (`CREASE`, project.rs:19) makes it sharp (238-239). Otherwise it is an outline if the two faces are on different sides of the view, by sign of normal·toward with a 1e-6 dead band (241-257). Edges with one face, or three or more, are sharp (263).
- **Why outlines are choppy.** Each outline edge is drawn as a straight segment with `circle: None` (project.rs:252-257, 111-114) and only merges with others on the same straight line (lines.rs:160-207).
- **Why they are narrow.** The outline runs through mesh corners, which are inside the true outline by up to r(1 - cos(pi/n)). The design note says so (docs/model-views-design.md:106-108).
- **Side-on rims have the same fault.** A circle seen edge-on gives no ellipse (lines.rs:44-46), so its straight edges are drawn from corner to corner. Widening only the outline would leave a gap at each end.
- **Circles.** `circled()` finds them on sharp edges only (project.rs:266, 272-334) using arcs.rs `runs`/`fits` (arcs.rs:45-74, 119-164). So a cylinder with a fillet at its end has no circle there.
- **Hidden lines.** `Front::hides` cuts each segment exactly against facets (project.rs:501-556, 570-600). An outline edge is excused facets that share a corner with it and lie within 31 degrees of the faces beside it (86-94).
- **Sections.** Cut corners are put on the mesh's straight edges (project.rs:649-661), so cut widths are narrow too.
- **What already exists to use.** `Shape::Bezier` (crates/drift-core/src/shape.rs:49) goes to PDF and SVG as a true cubic (crates/drift-io/src/pdf.rs:170, svg.rs:535), and `bezier_piece` splits one exactly (shape.rs:150). `Faces` already sorts flat faces from the facets of round ones (faces.rs:122-153). solid.rs:62-82 already makes smooth corner normals for shading.
- **What drops Béziers today.** The dialog's quick preview skips them (crates/drift-app/src/app/model_ui.rs:1145), and so does the example's SVG writer (`_ => continue` in crates/drift-io/examples/model_views.rs).

## design.design
**1. Surface data, once per mesh** (new `contour.rs`, `Surface::new(&Mesh)`, called once in `views()` before the loop at mod.rs:266 and passed to `project::draw`).

It holds: facet normals; each edge's faces; the sharp edges and the circle each is on; the set of *level* edges (both faces one flat face, normals within `FLAT`); and a normal at each corner of each triangle.

Corner normals. Group the triangles round a vertex that join across smooth edges, so both sides of a smooth edge get the same normal. Then:
- A round face running into a flat one takes the flat one's normal (the solid.rs:69-72 rule). Without this, outlines run across flat faces.
- Count by flat facet, not by triangle. If exactly two facets meet there, weight them equally. This makes slant-cut cylinders exact; weighting by angle left 0.022 mm on r = 50.
- With more than two, leave out facets under a third of the largest one's area (the ratio faces.rs:18 uses), weight the rest equally if two are left, else by angle. This makes a cylinder running into a fillet right.
- A corner is a *tip* (cone point) if its normal is more than twice as far from the facet's as either other corner's. It has no normal of its own.

**2. Tracing the outline** (per view). g = corner normal · toward, sorted into -1, 0, +1 with today's 1e-6 band.
- In each triangle, the outline goes between the points where g changes sign along an edge, and corners where g is 0.
- An edge with both ends 0 is drawn if the third corners on its two sides differ in sign (today's meaning).
- A tip counts as 0 if the other two corners differ, else takes their sign.
- A triangle with all three |g| < 1e-4 is edge-on and gets nothing. Without this, a part filed askew grew stray curves along its bores.
- **Keep today's rule** for a smooth edge whose corner normals differ between its two sides (two flat faces meeting at under 31 degrees). Draw it as today if the faces are on different sides. The prototype leaves this out, so it needs its own test.
- Chain by shared points: open ends first, then closed loops, in vertex-index order, so nothing depends on which way round the model is.
- Drop points on level edges. They lie inside one flat facet and say nothing. This is what makes a cylinder's side one exact segment, rim to rim.

**3. Pushing each point onto the surface.** With x = g_a/(g_a - g_b) and chord point c = lerp(a, b, x):
- *On a found circle:* go from the circle's center through c, out to the radius. Exact.
- *On a smooth edge:* take the cubic with ends a, b and handles (2a + b - ((b-a)·n_a)n_a)/3 and (2b + a - ((a-b)·n_b)n_b)/3, at x.
- *On a sharp edge between two surfaces:* the point must stay on both. With each side's own bulge s1 along k1 and s2 along k2, and edge direction e, move by (s1(k2×e) + s2(e×k1)) / (k1·(k2×e)); if that divisor is under 0.1, stay at c. Without this, a slanted bore's outline stuck out 0.057 mm past the block.

Any sharp edge an outline point falls on is drawn a -> point -> b, unless it is on a circle seen as an ellipse. Side-on rims then reach the full width and corners close. Every other crease and open border is untouched.

**4. Hidden lines.** Each piece of the chain goes through the existing `Front::hides`, at its pushed-out place and depth, against the mesh as it is. Excused: facets sharing a corner with the triangle the piece crosses and within 31 degrees of its normal (today's rule, widened from edge to triangle). This is sound because an outside outline moves outward, clear of its own surface, and a bore's moves into the material, which hides it. An occluder's edge can shift by at most the facets' own error. Join the dark spans along the whole chain, then drop bits under size × 3e-5, as at project.rs:100-107.

**5. Fitting curves.** Fit each whole chain first, then split the fitted curves at the visible/hidden changes, so the two meet exactly.
- Tangents come from the normals: the outline runs at right angles, in the picture, to the projected normal. Curves therefore join smoothly.
- Break at turns over 31 degrees (this catches the sharp points where an inner outline doubles back).
- Break out as a line any piece over 3 times its neighbours' length whose end tangents are within 0.01 rad of it (cylinder running into a fillet).
- For each stretch try, in order: a line; one circular arc through three spread points, every point within half the tolerance; a cubic with fixed end tangents, two handle lengths by least squares, up to 8 rounds of re-spacing. If none fits, split at the worst point and repeat.
- Lines go through `Linework::segment` and arcs through `Linework::arc`, so they merge with what is there. Béziers go in a new `curves` list on `Linework`. Drop a hidden one lying within tolerance of a visible curve along its length, and any lying on an ellipse already drawn.

**The error bound to state.** The drawn curve is within `tol = max(2e-5 × model diagonal, 0.1 × the chain's median push-out)` of the traced points. That is guaranteed by construction at the points and checked between them by test. How close those points are to the designer's surface cannot be guaranteed, because the mesh doesn't say. Measured, they were 10 to 100 times nearer than the mesh corners. The 0.1 term stops a coarse mesh's noise being fitted.

**6. Sections.** Clip the traced chain at the cut depth. In `section()`, keep the mesh cut as it is for hiding, and give each new corner a second, drawn position: the point on the same circle, cubic or two-surface curve at the cut depth (bisection). Drop corners on level edges. Loops, hatches and the cut ends of edges behind use the drawn position. Later fit free-form cut loops with the same fitter.

**Quarter turns.** Corner normals, facets and circles come from the placed mesh, and every decision uses lengths, dot products or vertex order, never x against y. Results agree to rounding: counts identical, lengths to 5e-13 mm.

**Left out, and to be said in the note**
- Creases that are not circles, such as a slant-cut rim or two bores crossing, stay as short lines. The same fitter could take them later.
- No naming of true ellipses in free-form outlines.
- Views keep the mesh's box for layout, so an outline can pass it by the facet error; the margin (mod.rs:477) covers that.
- The 3D picture beside the sheet keeps mesh outlines.
- Under 12 sides stays a prism, as now.

## design.slices
[
 {
  "title": "1. Outlines at their true width (views without a cut)",
  "files": [
   "crates/drift-io/src/model/contour.rs (new)",
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/tests.rs",
   "docs/model-views-design.md",
   "FEATURES.md"
  ],
  "work": "Design parts 1 to 4. Build `Surface` once in `views()`; trace, push out and hide the outline; replace the `round` edges in `draw()` when there is no cut (sections keep today's path until slice 2, or they show the outline beside a narrower cut). Split sharp edges at outline points. Draw chains as straight pieces for now; a cylinder's side is already one. Keep today's rule for two flat faces meeting under 31 degrees. Move the adjacency out of BTreeMaps to a sorted list, as faces.rs:52-70 does.",
  "doneWhen": [
   "Test: a cylinder r = 50 at 12, 24 and 64 steps, turned 0.37 of a step, has front-view width 100 within 1e-5 and exactly 4 curves, its rims reaching the sides (today 24 steps gives 99.53).",
   "Test: the same cut at 45 degrees and seen square to the slope is 4 lines, each side at 50 within 1e-3.",
   "Test: a cone frustum is 4 curves and a pointed one 3, from the front and in isometric.",
   "Test: a cylinder with an 8-step fillet at its top reads 50 within 1e-3 down its straight part.",
   "Test: two flat faces meeting at 20 degrees, one facing away, still show their edge.",
   "Test: a sphere's and tilted ellipsoid's outline points are within 1/8 of today's worst error of the true outline.",
   "Test: 24 quarter turns give the same counts, and lengths within 1e-6 relative, for a filleted cylinder, slant-cut cylinder and tilted torus.",
   "All existing model tests pass unedited, including a_part_filed_askew and slanted_bore.",
   "`a_box_is_four_lines...` and `heaps_of_boxes...` unchanged: creases untouched.",
   "Timings in the PR: 48,000 and 200,000 triangle torus, no view over 1.5 times today's.",
   "clippy clean for wasm32 drift-web."
  ]
 },
 {
  "title": "2. Sections cut at the true width",
  "files": [
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/contour.rs",
   "crates/drift-io/src/model/tests.rs",
   "docs/model-views-design.md"
  ],
  "work": "Design part 6 except fitting. Clip the outline at the cut; give cut corners a drawn position; use it for loops, hatches and for the ends of edges behind the cut. The prototype did the first two and still shows 0.08 mm stray visible bits on the bracket's plan section because edges behind end at the old place; this slice fixes that.",
  "doneWhen": [
   "Test: a cylinder r = 50, 24 steps turned 0.37 of a step, cut through its axis gives exactly 4 cut lines, 100 wide within 1e-5 (today 7 curves, 99.20 wide).",
   "Test: a cut across a filleted cylinder's straight part is one circle of r = 50 within 1e-5.",
   "Test: the bracket's plan section stays at 31 curves, none under 0.1 mm long.",
   "Every hatch loop still closes: `open_cut` false on all closed test models.",
   "`a_section_cuts_two_hatched_pieces...` and `a_cut_level_with_a_shoulder...` pass unedited."
  ]
 },
 {
  "title": "3. Smooth curves for free-form outlines",
  "files": [
   "crates/drift-io/src/model/contour.rs (or a fit.rs beside it)",
   "crates/drift-io/src/model/lines.rs",
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/tests.rs",
   "crates/drift-io/examples/model_views.rs",
   "crates/drift-app/src/app/model_ui.rs",
   "crates/drift-app/src/ui_tests/model_views.rs",
   "docs/model-views-design.md",
   "FEATURES.md"
  ],
  "work": "Design part 5, including free-form section loops, with the tolerance as one named constant. Draw Béziers in the quick preview (model_ui.rs:1145) and in the example's SVG. Rewrite the two limits in the design note to say what is now true, with the bound.",
  "doneWhen": [
   "Test: a sphere of 32 and of 64 steps is one circle in every square view and in isometric, radius within 2e-3 of 50 (today 32 to 104 lines).",
   "Test: a tilted ellipsoid and torus (64 steps round) have every drawn curve, sampled at 21 points, within 0.006 mm of the true outline, with at most 75 curves in any uncut view.",
   "Test: neighbouring Béziers from one chain share their end point exactly and their tangents within 1e-6 rad, except at corners.",
   "Test: the tilted torus's visible inner outline ends at its sharp points; ray casting agrees, solid or hidden, at 200 points along each chain more than a facet from a change.",
   "24 quarter turns: same counts for torus, ellipsoid and sphere.",
   "UI test: the quick preview of a model with Bézier outlines draws a line for each of them.",
   "The importer keeps joined Béziers joined: test through `add_to_document` that neighbours share a point.",
   "PDF and SVG of the torus show curves, not segments; picture in the PR.",
   "Perf numbers in the PR as in slice 1."
  ]
 }
]

## design.risks
[
 "Curved surfaces with uneven or stretched triangles (sculpts, scans, decimated meshes) give poorer corner normals. On an 'ideal but randomly spaced' sphere of 596 triangles the worst point was 0.37 mm off on r = 50: better than today's 1.50, but not tight.",
 "Excusing only the ring of triangles next to the outline may not be enough where a surface is nearly flat along the view but tightly curved across it; the outline could break into dashes. It held on the tori and ellipsoid tried. If it shows, widen to two rings; do not loosen the depth test.",
 "The outline is no longer on the mesh, so where another part touches a cylinder closely, the visible/hidden change can move by up to the facet error.",
 "Exact widths assume the file's corners are on the true circle, as arcs.rs already does. A program that puts the facets' middles or outside on it would read wide by the same small amount.",
 "A surface meant to be faceted, with 12 or more sides, is drawn round and full width. It is already a circle seen end-on, so this makes the views agree, but the outline then differs from the file.",
 "Speed: the prototype took about 2.5 times as long at 48,000 triangles (45-51 ms to 115-125 ms a view) and 3 times at 200,000 (about 225 ms to 680-760 ms), because it rebuilds everything per view. Building once per model should remove most of that; this is reasoned, not measured.",
 "Béziers bring two handle points each into the drawing, and a driving dimension or a trim on one behaves as on any other Bézier. Fewer curves overall should still make it lighter.",
 "Accuracy between traced points is checked by sampling, not proved."
]

## design.ownerDecisions
[
 {
  "question": "How closely should curves follow the traced outline?",
  "recommendation": "2e-5 of the model's size (about 0.0025 mm on a 125 mm part). It gave errors of 0.003 to 0.005 mm with 20 to 62 curves a view. The looser 1e-4 gave 0.011 to 0.015 mm with 10 to 46. For a precision tool, take the tighter one."
 },
 {
  "question": "Should outlines go to the true width even though the file's own facets are slightly inside it?",
  "recommendation": "Yes. The circle seen end-on is already drawn at the true radius, so today two views of one shaft disagree. Say so in the note."
 },
 {
  "question": "Can slice 1 ship before slice 2, with sections still at the mesh's width for a while?",
  "recommendation": "Yes, as the feature is experimental and off by default. But have both in before telling anyone that widths are exact."
 },
 {
  "question": "Should creases that are not circles (slant-cut rims, crossing bores) be smoothed as well?",
  "recommendation": "Not in this work. The same fitter can take them later as a small follow-up, once slice 3 has been used on real parts."
 }
]

## design.measured
**Measured, in Python against exact shapes.** Worst / average distance of outline points from the true outline, in mm:

| Shape | Mesh edges (today) | On the facets (normals only) | Pushed out |
|---|---|---|---|
| Sphere r 50, 32 steps, isometric | 0.32 / 0.15 | 0.46 / 0.19 | 0.008 / 0.003 |
| Sphere r 50, 64 steps, isometric | 0.100 / 0.043 | 0.117 / 0.044 | 0.0007 / 0.0003 |
| Ellipsoid 50/30/20, 64 steps | 0.102 / 0.026 | 0.109 / 0.030 | 0.0034 / 0.0005 |
| Torus 40/10, n = 64 | 0.068 / 0.010 | 0.026 / 0.008 | 0.0003 / 0.0001 |
| Random sphere, 5,996 triangles | 0.18 / 0.033 | 0.18 / 0.037 | 0.055 / 0.007 |

Cylinder r 50, worst narrowing over 101 rotations: 12 steps 1.704 today, 1.704 on facets, 0.086 with the cubic; 24 steps 0.428, 0.428, 0.0055; 64 steps 0.060, 0.060, 0.0001. With the found circle it is exact, which is why circles are used where there are any.

**Measured, in a Rust prototype inside drift-io** (release build, models passed through 32-bit STL):
- Cylinder, 24 steps: half-width 49.7656 to 50.0000, 4 curves both ways. Through-axis section: half-width 49.601 to 50.0000, 7 curves to 4.
- Slant-cut cylinder: sides at 49.9999, 4 lines. Filleted cylinder front: 20 curves to 6, sides at 49.9999, with two fitted arcs of r 9.9996 for the true 10.
- Sphere: 32 to 104 lines down to one circle, error 0.0017 mm at worst.
- Ellipsoid, end to end: 72-122 lines (0.087-0.105 mm) to 10-20 curves (0.011-0.013 mm) at 1e-4, or 33-42 (0.003-0.005 mm) at 2e-5.
- Tilted torus: 208-281 lines to 16-46 curves (0.011-0.015 mm) at 1e-4, or 20-62 (0.003-0.005 mm) at 2e-5. Spikes at the inner outline's sharp points are gone; checked by eye in a picture, not by ray casting.
- Bracket: same counts in all seven uncut views; plan section 31 to 33, the known defect slice 2 fixes.
- All 28 existing model tests pass, plus a 24-turn check on six models: no count differed, lengths within 5e-13 mm.
- Speed: see risks.

**Only reasoned, not measured:** the wasm build (nothing used that it lacks, but it was not built); speed after sharing the data between views; the rule for two flat faces under 31 degrees; dropping coincident hidden Béziers; free-form section loops as curves; import, PDF and preview of the new curves.

The build folder was deleted. The prototype source and test models remain in /tmp/claude-0/s/652631642902/scratchpad/exp/outlines, which is temporary.

## design.alternatives
**Outlines from interpolated normals alone.** Turned down: smoother paths but the same width error, and the line sinks into its own facets.

**Recovering cylinders and cones as shapes** (axis, radius, angle, grown from a rim circle). Turned down as unneeded: using the circle only to place the outline's ends gives the same exact lines for cylinders and cones, and works for one end or none without region growing or fit tolerances to tune.

**Fitting curves through today's mesh-corner outline.** Turned down: smooth but still narrow, and the corners zigzag by the facet error, so the fit must be looser than the error it hides.

**Subdividing the mesh before drawing.** Turned down: several times the triangles on the UI thread, and still only an approximation of width.

**Only sliding today's outline edges out to the circle's radius.** Smallest change for plain cylinders, but wrong at slanted ends, where the corner can be 2.4 mm along from the true end on r = 50, and no help for free-form shapes.

## check.verdict
sound-with-changes

## check.problems
[
 {
  "severity": "blocking",
  "problem": "The outline of a shallow cone or dome standing on a flat face disappears or is cut short. Design part 1 gives a round face's corners the flat face's normal wherever they meet at under 31 degrees. That is right only where the round face is tangent to the flat one (a fillet). A cone with a slope under 31 degrees (a 120 degree point is 30 degrees) is not tangent. Seen side-on, every rim corner and the tip then count as 0, every triangle has all |g| < 1e-4, and nothing is drawn. The kept 'today's rule' doesn't help, because both sides of the rim now have the same normal.",
  "evidence": "Measured by building the prototype in my own copy. Model: a cone of base r 50 and 24 steps on an r 100 disc. At 30 and at 20 degrees slope, the front view has 6 curves today, including the two cone sides. With the prototype it has 4 and both cone sides are gone; the Right, Left and Back views of the 30 degree cone are the same. A dome meeting the disc at 20 degrees has its outline end at x = 49.32 instead of 50, with 0.77 mm of the left end drawn hidden. Cause: the `level` loop in the prototype's contour.rs `corners()`, as written in design part 1. None of slice 1's tests has a round face meeting a flat one at an angle under 31 degrees; the frustum and pointed cone have sharp rims.",
  "change": "Give the round face the flat face's normal only where they are tangent: the angle to the flat face is no more than about half the bend to the next facet on the far side. (On a 3-facet 90 degree fillet it is 15 degrees against a bend of 30.) Otherwise split the corner normals there as at a crease, keep each side's own, and draw that edge by today's rule. Reasoned, not built. Add slice 1 tests: cones of 20 and 30 degrees slope and a 20 degree dome on a plate keep both sides in all four side views, reaching r = 50 at the base."
 },
 {
  "severity": "blocking",
  "problem": "The tip rule ('a corner's normal is more than twice as far from the facet's as either other corner's') fires on ordinary surfaces. It fires wherever curvature changes along the profile, and at the free end of any partial cylinder. The false tip gets a different sign or normal, so chains break into single pieces or stop partway.",
  "evidence": "Measured. A tilted vase (radius 30 + 10 cos(z/12), 24 rings of 200 steps) gives 480 chains, 470 of them two points long, and 502 curves in the front view. With only the tip test switched off, the same model gives 5 chains and 93 curves. At 24 rings of 64 steps: 53 chains and 113 curves, against 5 and 86. On a D-shaft (r 50, arc of 200 degrees in 13 steps, flat back) the side outline is drawn from (-49.778, -40) to (-49.515, -16): slanted, and only 24 of its 80 mm. Today it is one full-height line. The torus, ellipsoid and sphere the design tested change curvature gently or evenly, so they don't show this.",
  "change": "Call a vertex a tip only if its fan of triangles is closed and every triangle in it passes the test. Checking that the edges running to it lie in the other corners' tangent planes (straight lines, as on a cone) would be safer still. Add slice 1 tests: the 24 x 200 vase traces to at most 5 chains in the front view, and the D-shaft's sides are full height and upright. Add the vase to slice 3's curve-count test."
 },
 {
  "severity": "blocking",
  "problem": "'On a found circle ... Exact' is false for part-round shapes and unevenly stepped circles. The point is put at the right radius but in the wrong direction, because the direction comes from averaged facet normals. At the end of an arc there is only one facet, so the 'normal' is half a step out. D-shafts, half-round grooves and bores that break through a side are common parts.",
  "evidence": "Measured. D-shaft with a 200 degree arc: rims stay at 49.7794 and the outline at 49.7784 even with the tip rule off, so nothing is gained over today's 49.7794 (true: 50). With a 190 degree arc no outline is traced, and the width stays 49.8097 on each side. With alternating 10 and 30 degree steps, which arcs.rs's `even` accepts (arcs.rs:79-86), one side goes from 49.8057 today to 49.7806, narrower than now; the other reaches 49.8902. Only the 220 degree arc reached 50. All of slice 1's cylinder tests are complete and evenly stepped.",
  "change": "At a vertex on a found circle, take out of the corner normal its part along the circle's tangent there, then normalize. That makes it truly radial for cylinders, and gives the right slope for cones, whatever the steps and at the ends of arcs. Reasoned, not built. Add tests: D-shafts of 190, 200 and 220 degrees, and an r = 50 cylinder with alternating 10 and 30 degree steps, all at 50 within 1e-5 on each side, one upright line a side."
 },
 {
  "severity": "important",
  "problem": "Lines that pass behind a round part will now poke inside its drawn outline. The outline moves outward but the hiding mesh does not, so everything behind stops at the old, narrower edge. The design mentions this only as a shift in where lines turn hidden, but it is a visible crossing in nearly every view with a boss or shaft in front of something. Today those lines end exactly on the outline.",
  "evidence": "Measured. An r = 50, 24-step cylinder in front of a bar: the outline is drawn at 50.000, while the bar's lines stay visible to 49.76586, a 0.234 mm overshoot on each side. (By the r(1-cos(pi/n)) formula it would be up to 0.06 mm at 64 steps.) Today both are at 49.7656. No 'done when' item checks where lines behind an outline end.",
  "change": "Make what hides match what is drawn. For each traced piece, add to `Front` a thin strip from its points on the facets to its pushed-out points, at their depths, and excuse it only for that chain and the edges it splits. Reasoned, not built. Test: in the cylinder and bar model, at 24 and 64 steps, the bar's visible lines end within 1e-5 of the outline. Do the same behind cut outlines in slice 2."
 },
 {
  "severity": "important",
  "problem": "Files with some faces wound the wrong way can lose their outlines. Today's code handles them on purpose; the design gives no rule for grouping corners or comparing third-corner signs across such an edge.",
  "evidence": "project.rs:236-237 flips the neighbour's normal when two faces are wound opposite ways, and faces.rs:113-119 does likewise. The prototype joins corners only when `fw != gw`. Measured on a cylinder with alternate quads flipped: 4 curves today, and 2 with the prototype, both sides missing. The prototype lacks the fallback rule, so some of this may come back once it is built, but only at the old width.",
  "change": "When grouping triangles round a vertex, carry each one's sense, flip normals and signs to match across a smooth edge, and use the same sense in the trace. Test: the r = 50 cylinder with every other quad flipped still has 4 curves and is 100 wide."
 },
 {
  "severity": "important",
  "problem": "The design allows only one outline point per sharp edge ('a -> point -> b'). Where two round surfaces meet at a sharp edge that isn't a circle, such as crossing bores or shafts, each surface can cross side-on at a different place on the same mesh edge. One would overwrite the other, leaving an outline end not joined to the rim.",
  "evidence": "The prototype's `turns` map (contour.rs, `chains()`) is keyed by the edge alone and `turns.insert(key, at)` keeps only the last triangle's point. The points come from each side's own normals, so nothing makes them equal. Reasoned from the code; I did not measure a case.",
  "change": "Keep a list of points per sharp edge, sorted along it and with equal ones merged, and draw a -> p1 -> p2 -> b. Test: two crossing shafts of different radii, seen askew; every outline end lies on a drawn rim."
 },
 {
  "severity": "important",
  "problem": "The acceptance tests would pass on work with all the faults above. They cover complete, even cylinders, sharp-rimmed cones and the shapes the prototype was tuned on. Nothing checks in general that an outline today's code draws is still drawn, and the 24-turn test passes just as well when lines are missing.",
  "evidence": "The prototype is reported to pass all the existing model tests and the 24-turn check, yet it drops both sides of a 30 degree cone on a plate. Slice 1's 'done when' lists only cylinders, a frustum, a pointed cone, a filleted cylinder, two flat faces, and a sphere and ellipsoid.",
  "change": "Add a general check to slice 1. For a set of models (cone, dome and 25 degree chamfer on a plate, D-shaft, vase, crossed bores, flipped faces), sample every visible line of the mesh-edge method and require a new line within a stated facet error, then the same the other way round. Keep today's edge finder in the test module for this."
 }
]

## check.confirmed
[
 "Today's outlines run along mesh edges and are drawn straight with no circle (project.rs:241-257, 111-114), so they are narrow by up to r(1-cos(pi/n)), as the design note says.",
 "A 24-step r = 50 cylinder turned 0.37 of a step reads 49.7656 on each side today and 50.0000 with the prototype, with 4 curves both ways.",
 "A cylinder with a sharp-rimmed cone on its end keeps 6 curves and reaches 50 on both sides with the prototype.",
 "A 25 degree chamfer above a sharp rim keeps its curve count (7) and reaches 50 at the sharp rim.",
 "A D-shaft whose arc runs well past side-on (220 degrees) reaches 50 on both sides.",
 "Circles are looked for on sharp edges only (project.rs:266, 272-334), and one seen edge-on gives no ellipse (lines.rs:44-46), so side-on rims do need widening with the outline.",
 "The quick preview skips Beziers (`Shape::Point(_) | Shape::Bezier { .. } => continue` in crates/drift-app/src/app/model_ui.rs).",
 "A long hourglass shape turned askew, in three meshings, traces to a single chain in the front view and falls from 151-405 curves to 43-74. On that shape, excusing only the nearest ring of triangles did not break the outline into dashes.",
 "Drawing time per view in the prototype was about 2 to 3 times today's on the models I ran, consistent with the design's stated risk.",
 "All three slices touch crates/drift-io, which tiers.txt lists as gated."
]
