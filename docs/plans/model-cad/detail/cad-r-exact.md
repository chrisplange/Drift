
## key
exact

## findings
# cad-exact: exact drawing geometry from B-rep, with a mesh deciding only what is hidden

Repo paths are relative to `/tmp/claude-0/s/652631642902/scratchpad/plan-main` (commit ae3e0a5). `model/` means `crates/drift-io/src/model/`. **[M]** = measured here, **[R]** = reasoned only.

## 1. Answer in short

- Draw every curve from its source: B-rep edge curve, analytic outline of a surface, or plane/surface section curve. No curve in the drawing should be made from mesh points.
- Use the tessellation only to answer yes/no: "is this stretch of curve hidden?" Work out where a curve changes from seen to hidden from the exact curves, so the ends are exact too.
- In a prototype this put the hidden/visible split right on every resolved interval in 23 random scenes at 24, 48 and 96 steps per circle [M, section 6].
- A full analytic hidden-line method is not needed. It would remove only one more approximation, the yes/no test, which is wrong only for gaps smaller than the mesh tolerance.

## 2. What the code does now, and where exactness is lost

| Step | Now | Problem for exact input |
|---|---|---|
| Data | `Mesh { vertices, triangles }` only (`model/mesh.rs:16-19`) | No face or edge identity |
| Edges | Dihedral over 31° (`CREASE`, `project.rs:19`, chosen at `:238`), open borders | A B-rep knows its edges. A 20° edge is real and would be dropped |
| Outlines | Mesh edges whose two facets face opposite ways (`project.rs:240-258`) | Outline is a zigzag of mesh edges, inside the true one |
| Circles | Guessed from runs of 4 or more steps up to 31° (`arcs.rs:10-12, 45-74, 119`) | Not needed for B-rep; must stay for OBJ/STL |
| Ellipses | `Ellipse::of(circle)` (`lines.rs:33-63`) | Its maths takes any conjugate pair u, v, so it also serves 3D ellipses. But it calls anything thinner than 1/1000 a line (`lines.rs:44`) and anything within 1e-5 round (`:47`): mesh tolerances, too loose for exact input |
| Hiding | Exact segment-against-triangle clip (`Facet::hides`, `project.rs:569-600`). An outline skips triangles sharing its vertex that face much the same way (`:86-94`) | The skip relies on shared mesh vertices. An exact curve shares none |
| Sections | Triangles cut, chained, then circles fitted (`project.rs:623-765`). Loops nested in `pieces` (`:846`), hatched | A section oblique to a cylinder is an ellipse, which `runs` can't find (circles only), so it stays short lines |
| Merging | Lines, ellipses and three inks (`Linework`, `lines.rs:137-320`) | No free curves |
| Picking | Faces guessed by flood fill (`faces.rs:38-155`) | A B-rep gives them |
| Welding | Drops degenerate triangles (`mesh.rs:107`) | Per-triangle tags must be filtered in the same loop |

Measured on STL files with 66 steps per circle, r = 50 [M]:

- Cylinder from the right is 99.887 mm wide, not 100. That matches the design note's r(1 − cos(π/n)) on each side.
- Sphere: 64 to 106 curves a view. Exact: 1.
- Torus (R 50, r 20), isometric: 163 curves. Exact outline: 2 closed curves.
- Sphere and torus `SectionSide`: 8 and 19 curves. Exact: 1 and 2 cut curves.

### Curve kinds the drawing already has

`Shape` (`crates/drift-core/src/shape.rs:19-52`): Point, Line, Circle, Arc, Ellipse (whole or part), cubic Bézier. **There is no NURBS, parabola or hyperbola kind, and none is needed.**

- **Splines in.** `bspline()` in `crates/drift-io/src/dxf_import.rs:640` converts exactly for degree 1 to 3 without weights. Weighted or higher-degree spans are cut in quarters and interpolated with **no error control**. It is private and 2D. Orthographic projection is affine, so project the control points, keep the weights and call it. Make it `pub(crate)` and replace the fitted branch with the checked fitter below.
- **Fitting.** `kurbo` 0.13 is already a dependency (`crates/drift-io/Cargo.toml`), licensed Apache-2.0 OR MIT per its source headers. `fit_to_bezpath` takes any curve that gives point and derivative ([fit.rs](https://github.com/linebender/kurbo/blob/main/kurbo/src/fit.rs); I read the 0.13.1 source in the cargo registry, not that link).
- **Crossings.** `drift_geom::intersect` handles every pair. Ellipse and Bézier pairs are solved by sampling plus Newton (`crates/drift-geom/src/intersect.rs:198-201, 270-460`). `drift-io` already depends on `drift-geom` and `rstar`.
- **Hatches.** Loops of any `Shape` become fills (`dxf_import.rs` ~3944-4005). Regions take ellipses and Béziers as fine chords (`crates/drift-geom/src/regions.rs:549`), so hatch edges are approximate but the drawn outline is not.
- **`shifted`** (`model/mod.rs:365-385`) already moves all kinds.

## 3. Data to carry

```rust
pub struct Model {            // OBJ/STL: brep = None, today's path unchanged
    pub mesh: Mesh,
    pub brep: Option<Brep>,
}
pub struct Brep {
    pub faces: Vec<Face>,     // surface, outward sign, solid id, trimming loops, colour/name
    pub edges: Vec<BEdge>,    // curve, t0..t1, [face; 2], smooth/seam/open
    pub tri_face: Vec<u32>,   // one per triangle
    pub tri_uv: Vec<[DVec2; 3]>,        // only needed on NURBS/other faces
    pub mesh_edge: HashMap<(u32, u32), u32>, // boundary mesh edge -> BEdge
    pub deflection: Vec<f64>, // per face, checked chord error
    pub file_tol: f64,        // the file's own stated uncertainty
}
pub enum Surface { Plane, Cylinder, Cone, Sphere, Torus, Extrusion, Revolution, Nurbs, Offset }
pub enum Curve3 { Line, Circle, Ellipse, Parabola, Hyperbola, Nurbs }
```

- Tessellate edges once, and use the same points in both faces, so the mesh closes.
- Every transform must act on `Brep` as well as `Mesh`. `views` calls `mesh.clone().mapped(..)` (`mod.rs:254`): a rigid turn plus one uniform scale, so every surface keeps its kind.
- `turn.rs` quarter turns stay exact.
- Use the kernel's face/edge types behind one adapter. This module should not know where they came from.

## 4. The maths, orthographic, `v` = unit vector to the looker

Outline condition everywhere: **n·v = 0**. Let β = angle between axis `a` and `v`, `e(θ)` the unit radial direction, and φ the direction of `v` projected perpendicular to `a`.

| Surface | Outline | On the view |
|---|---|---|
| Plane | None. Edge-on, its own edges show it | – |
| Cylinder r | θ = φ ± 90°: two generators at `c ± r (a×v)/|a×v|`. None if a ∥ v | 2 lines |
| Cone, half angle α, opening along +a | n = cos α·e − sin α·a, so cos(θ − φ) = tan α · cot β. Two generators if \|tan α cot β\| < 1, else none | 2 lines through the apex |
| Sphere r | Great circle square to v | Circle, radius r |
| Torus R, r | tan ψ = −tan β · cos(θ − φ), two branches ψ and ψ + 180°. P = R e(θ) + r n | **Offset by ±r of the ellipse with semi-axes R and R\|cos β\|** (n lies in the view plane and is that ellipse's normal). Down the axis: circles R ± r. Side on: 2 circles of radius r plus 2 lines |
| Extrusion along d | Profile points where (T × d)·v = 0 | Lines |
| Revolution | Solve for θ at each profile point, as for a cone whose slope is the profile's | Free curve |
| NURBS, offset | Trace g(u,v) = n(u,v)·v = 0. Seed from sign changes of exact vertex normals along mesh edges, polish by Newton, step along the curve | Free curve. Its image tangent is square to n, so points and tangents are both exact for the fitter |

- **Checked [M]:** torus image against offset of the ellipse, mismatch 1.5e-14 mm at R = 50.
- **Torus cusps [M]:** the inner branch has 4 cusps when r > R cos²β. At R = 50, r = 20, isometric (threshold 16.67) 4 were found; at r = 10, none. Split at cusps before fitting.
- Each outline is then clipped to the face's trimming loops. A cylinder outline ends where its generator meets the rim curve, not at a mesh vertex.
- **Fold test:** an outline is hidden by its own surface where the surface's normal curvature along v is concave. So a bore's outline is always hidden when seen from outside; a convex quadric's never is by itself; a torus's flips at the cusps. For the torus, the sign is (t_ψ·v)²/r + (t_θ·v)² cos ψ/(R + r cos ψ), with t_ψ and t_θ the unit tangents round the tube and round the axis.

### Projected edges

- Line → line. Circle or ellipse → `Ellipse::of` with u, v as conjugate semi-axes → line, circle, arc or ellipse.
- NURBS → project control points → `bspline`.
- Parabola → exact cubic Bézier. Hyperbola → fitted.
- An edge-on circle or arc becomes a line from its extreme points, not from its ends.

### Sections by plane N·x = D (γ = angle between N and a)

| Surface | Curve |
|---|---|
| Plane | Line |
| Cylinder | γ = 0: circle. Oblique: ellipse, semi-axes r and r/\|cos γ\|. Plane parallel to the axis at distance d < r: 2 lines at ±√(r² − d²) |
| Cone | Conic of eccentricity sin γ / cos α: circle, ellipse, parabola, hyperbola; lines through the apex |
| Sphere | Circle, radius √(r² − d²) |
| Torus | Square to the axis or through it: 2 circles. Otherwise a quartic: fit |
| NURBS, other | Trace N·S(u,v) = D the same way as outlines, then fit |

Loop building:

1. Keep today's triangle cut (`project.rs:623`) for **topology only**, each cut piece tagged with its face.
2. Group consecutive pieces by face.
3. Each join between groups is a root of N·C(t) = D on a B-rep edge. Solve it exactly.
4. Draw the exact face curve between those two roots, on the side nearest the mesh pieces.
5. Flatten the exact loops for `Outline::hides` (`:800`) and hand the exact shapes to `pieces`.

Trap: a plane that grazes a round face within the mesh tolerance may miss it in the mesh. Compare the count of exact edge roots with the mesh cut, and tessellate that face finer if they differ.

### Fitting cost [M], kurbo 0.13.1, R = 50 torus and similar

| Curve | 1e-3 mm | 1e-5 mm | 1e-6 mm |
|---|---|---|---|
| Torus outline, one smooth branch | 8 to 12 cubics | 16 to 20 | 24 to 36 |
| Torus outline with 4 cusps | 20 | 32 | 52 |
| Hyperbola | 2 | 6 | 8 |
| Torus section (quartic) | 8 | 16 | 32 |

Worst measured error was within the asked tolerance in every case. Each fit plus its 2,000-point error check took about 1.5 to 27 ms, most of it probably the check (the two weren't timed apart). **Suggest 1e-4 mm (or 1e-6 of model size if larger): 4 to 28 cubics per curve here.**

## 5. Smooth edges, seams, coincident curves

- **Seam** (same face on both sides, periodic surface): never drawn as an edge. It must not split an outline, circle or section curve either: join arcs across it.
- **Same surface split into two faces** (STEP writers often halve cylinders): treat as a seam when both surfaces are equal within tolerance.
- **Smooth edge** (normals agree along it, e.g. fillet to flat): not drawn by default. OCCT sorts results the same way into sharp, smooth (G1), sewn and outline ([HLRBRep_HLRToShape.hxx](https://github.com/Open-Cascade-SAS/OCCT/blob/V7_9_0/src/HLRBRep/HLRBRep_HLRToShape.hxx)), and FreeCAD offers smooth and seam lines as switches ([TechDraw View](https://github.com/FreeCAD/FreeCAD-documentation/blob/main/wiki/TechDraw_View.md)). Suggest one option, "Tangent edges: none / thin". Sample exact normals at several points along the edge; start at 0.5° and tune on real files.
- **Outline lying on a smooth edge.** This is the common case, not a corner case: the side of a box with rounded corners, seen from the front. The outline angle is exactly the fillet's trim limit. Treat face domains as closed, with a small angular tolerance, and let merging drop the duplicate. Today's three-way sign (`project.rs:241-251`) does the same job.
- **Sharp edges:** drop the 31° rule for B-rep. Any edge that is not smooth or a seam is drawn. Keep it for OBJ/STL.
- **Merging:** lines and ellipses go through `Linework` as now. Add a third bucket for free curves, keyed on source curve id, with parameter spans per ink so `settled`/`less` are reused. Free curves from different sources that coincide are only merged when their control points match.

## 6. Hiding: how it goes wrong near outlines, and the fix

**Why it goes wrong.** Mesh vertices lie on the surface, so facets lie inside a convex face and stand proud in a bore, by up to the deflection δ.

- An exact outline or bore rim then falls just outside, or just inside, its own facets, and flickers.
- A fixed depth allowance can't fix it: near an outline the surface falls away by √(2rδ). For r = 50 and δ = 0.01 that is 1 mm of depth for 0.01 mm of width.
- A line passing behind a disc stops at the polygon, not the rim, up to δ/sin(crossing angle) wrong, and worse where it is nearly tangent.

**Remedy, in four rules:**

1. **Own faces are judged by exact normals, not the mesh.** At an edge with outward normals nA, nB: on a convex edge the edge is hidden by its own solid where nA·v < 0 **and** nB·v < 0; on a concave edge where **either** is < 0. For outlines use the fold test above. Zero counts as not hidden.
2. **Own and neighbouring facets are skipped by distance to their plane**, |(P − q)·n| ≤ about 2δ, never by depth. Facets of other faces always count. (Skipping every own facet is right only for a convex quadric's outline.)
3. **Ends come from exact breakpoints.** Visibility can only change where the curve:
   - crosses, on the view, an outline or edge that is nearer the looker;
   - meets an outline on its own face (n·v changes sign);
   - has a cusp; or
   - pierces another solid (assemblies with parts that overlap).

   Find these with `drift_geom::intersect` after an `rstar` box search.
4. **One vote per interval.** Test a few points from the middle half of each interval against the mesh, using the existing `Front` grids (`project.rs:350-556`). An interval shorter than the drawing tolerance takes its neighbour's ink. If the votes disagree, tessellate the faces concerned finer and try again; if still split, keep the majority and note it.

**Measured [M].** 7 disjoint random solids per scene (tubes with bores, cones, spheres, tori), random poses, orthographic, against analytic ray tests. The wrong share is by length of curve.

| Steps round | Scenes | True runs | Exact curve against raw mesh | Rules 1 + 2 | Rules 1 to 4 |
|---|---|---|---|---|---|
| 24 | 12 | 450 | 7.28 % wrong, 1,145 runs | 0.09 %, 454 runs | 0 of 987 intervals wrong |
| 48 | 8 | 319 | 6.51 %, 992 runs | 0.018 %, 319 runs | 0 of 694 |
| 96 | 3 | 138 | 3.13 %, 422 runs | 0.019 %, 138 runs | 0 of 387 |

How to read it:

- The third column is a naive baseline. It is **not** today's Drift, which draws the mesh's own edges and skips neighbours; it shows what happens if exact curves are dropped into the current test without the rules.
- 26 to 32 intervals at 24 and 48 steps (17 at 96) were shorter than one of the 600 samples per curve and were not voted on. They are not counted as wrong.
- An earlier 4-scene run at 24 steps (different scenes) gave 1 wrong interval of 304, 0.018 % of length. So a coarse mesh can still mis-vote.
- My first ground truth was itself faulty: rays tangent to a cylinder gave rounding noise and 292 false runs. I fixed it and re-ran. **Builders will meet the same trap in their checker.**
- Not tested: concave edges, blends, NURBS faces, touching or overlapping parts, sections. Breakpoints came from 600-step polylines, not Newton.

**Mesh settings [R]:** at most 15° a step on curved faces, and chord error at most 1/10,000 of the model's size, finer on any face whose thickness or gap to a neighbour is under 10δ. Smoothness no longer depends on the mesh, so it can be coarse and fast.

## 7. Tolerances

| Use | Value | Why |
|---|---|---|
| Same point, topology | max(file uncertainty, 1e-9 × size) | `tolerance::SAME` is 1e-9 (`crates/drift-core/src/tolerance.rs:22`) |
| Merge on the view, exact input | max(1e-7 × size, file uncertainty) | Now 3e-6 × size (`lines.rs:152`) and 2e-5 for ellipses (`:211`), both sized for meshes. Make them fields of `Linework` |
| Circle seen as a line, ellipse seen as a circle | Semi-axis, or difference of the two, under the merge tolerance | Replaces 1e-3 and 1e-5 |
| Snapping free-curve ends | Merge tolerance; move the ends of the fitted curve | Hatches need closed loops |
| Curve fit | 1e-4 mm or 1e-6 × size | Section 4 |
| Import join | Leave: `IMPORT_JOIN` 1e-6 × size, capped at 5e-3 mm (`tolerance.rs:52, 61`) | Already runs over model views, via `dxf::add_to_document` (`mod.rs:462`) |

A STEP edge curve may sit off its faces by the file's uncertainty. Draw the edge curve, never the re-intersected surfaces, and snap outline ends to it.

## 8. Picking faces

- With a B-rep, fill `Faces.of` from `tri_face` and take `normal` from the surface. `faces.rs:38-155` stays for meshes. `Seen`, `Shot` and highlighting read the face id only, so they change little.
- `round` becomes "not a plane". Drop the note's limit about a flat face taken for a facet.
- New for free: the axis of a cylinder, cone or torus. Clicking a round face can offer "look along its axis", and centre marks and centre lines (missing today per the note) can be placed exactly.
- `Solid::new` (`solid.rs:39`) can take exact vertex normals for shading.

## 9. What stays approximate, to be said in the docs

1. Torus outlines, torus sections, hyperbolas, NURBS outlines and sections, and rational or high-degree edges: cubic Béziers within 1e-4 mm.
2. Which of two parts is in front, where the gap is smaller than the mesh tolerance.
3. The hatch's own edge and area (chords); its outline is as exact as the curve.
4. Intersection edges in the file, which are often already splines fitted by the CAD program to its own tolerance.
5. OBJ and STL: as today.

Curves come in free, as now. Exact means true size, not locked to the model.

## 10. A true analytic hidden-line method

**What it is.** Replace rule 4's mesh vote with a ray/surface/trimming test: line against plane or quadric, a quartic for the torus, Newton for NURBS, then point-in-trim-loop.

**Size, by comparison [M].** OCCT 7.9.0's packages: HLRBRep 26,156 lines, HLRAlgo 6,448, HLRTopoBRep 2,766, Contap (outlines) 7,420. About 42,800 lines including headers and comments, on top of its surface and intersection libraries. Counted from [OCCT V7_9_0](https://github.com/Open-Cascade-SAS/OCCT/tree/V7_9_0/src/HLRBRep). OCCT is LGPL 2.1 with an exception.

**Speed.** OCCT's guide says the exact version takes the shape itself, while the polyhedral one cuts computation time but gives polygon segments ([modeling_algos.md, line 3257](https://github.com/Open-Cascade-SAS/OCCT/blob/V7_9_0/dox/user_guides/modeling_algos/modeling_algos.md)). FreeCAD keeps both, and documents its polygon Coarse View as "much faster for complex models" ([TechDraw View](https://github.com/FreeCAD/FreeCAD-documentation/blob/main/wiki/TechDraw_View.md)). I found no published timings.

**Is it needed? No.** The hybrid already has exact curves and exact ends. An analytic test would change only intervals where the mesh vote is unsure, and can be added there later: planes and quadrics are a few dozen lines each. Do that before trying it for NURBS.

**Research on the same trap.** Outlines of smooth surfaces taken from meshes have spurious breaks; that is the subject of [ConTesse](https://dgp.toronto.edu/~hertzman/contesse/) and [Algebraic Smooth Occluding Contours](https://arxiv.org/abs/2306.01973). I saw these only as search summaries.

## 11. Work slices

All touch `crates/drift-io/**`, so all are gated tier (`.github/tiers.txt`).

| # | Slice | Done when |
|---|---|---|
| 1 | `Model`/`Brep` types, transforms, `tri_face` through welding; hand-built solids for tests; OBJ/STL linework unchanged | Existing `model/tests.rs` passes untouched |
| 2 | 3D curves to `Shape` (lines, conics, NURBS); checked fitter; `bspline` shared | Error under tolerance for each kind, sampled independently |
| 3 | Outlines of plane, cylinder, cone, sphere, torus, clipped to trims; seams and smooth edges | Rod is exactly 2r wide; sphere is 1 circle; torus matches the offset ellipse; rounded box has its outlines once |
| 4 | Hiding rules 1 to 4; free curves in `Linework` | Random scenes against analytic rays: no wrong interval at 48 steps; adds concave edges and touching parts |
| 5 | Exact sections and hatch loops | Oblique cut of a rod is 1 ellipse; all loops close; grazing cuts right or reported |
| 6 | Extrusion, revolution, NURBS and offset outlines and sections | Traced points have \|n·v\| under 1e-9; no missed closed loop on test surfaces |
| 7 | Picking, exact shading, tangent-edge option; perf numbers | `Faces` from the B-rep; note and FEATURES.md updated |

Slices 1 and 2 can start before the STEP reader exists. 3 needs 1 and 2; 4 and 5 need 3; 6 needs 2 to 5.

**Speed risks [R], not measured:**

- Crossing tests are pairwise. `intersect_numeric` samples up to 128 chords for an ellipse and 48 for a Bézier (`intersect.rs:367-377`) and compares all pairs, so dense views need the box search, and coarse chords cached per curve.
- Views run on the UI thread (`docs/model-views-design.md`; `crates/drift-app/src/app/model_ui.rs:86-93`).

**NURBS risk [R]:** a small closed outline loop lying inside one triangle gives no sign change and is missed. Bound the normals over each patch (a cone from its control net) and split any patch whose cone includes n·v = 0 but shows no crossing.

## Experiment files

`/tmp/claude-0/s/652631642902/scratchpad/exp/cad-exact/proto/`: `vis3.py` (hiding), `fit/src/main.rs` (fits, torus), `base.py` (STL baselines), and `o3_*.txt` (results). Build output and the OCCT checkout are deleted; the repo snapshot is unchanged.

## recommendation
Build the hybrid. Draw every edge, outline and section from its exact source curve, get visible/hidden end points from exact curve crossings, and use the tagged tessellation only for one hidden-or-not vote per interval. In random-scene tests this gave no wrong intervals among those it could vote on, at 24, 48 and 96 steps per circle; one earlier 24-step run had 1 wrong in 304.

Four choices to fix in the plan:
1. Add no new Shape kinds. Lines, circles, arcs, ellipses and cubic Béziers cover everything. Fit torus outlines and sections, hyperbolas and NURBS results with kurbo (already a dependency) to 1e-4 mm.
2. Never test an exact curve against the raw mesh with the present code. Judge a curve's own faces by exact normals, and skip nearby own facets by distance to their plane, not by depth.
3. Keep today's mesh path unchanged for OBJ and STL. The 31° rule and circle guessing apply only there.
4. Do not write or port a full analytic hidden-line engine. OCCT's is about 43,000 lines and would improve only gaps smaller than the mesh tolerance. If needed later, add analytic ray tests for planes and quadrics where the mesh vote is unsure.

Order: B-rep types and hand-built test solids; curve projection and fitting; outlines of the five basic surfaces; hiding; sections; NURBS and swept surfaces; then picking and the tangent-edge option. The first two can start before the STEP reader is chosen. All of it is gated tier. Require an independent analytic ray checker, and make it treat tangent rays with care: mine was wrong there at first.

## unverified
[
 "Hiding rules were tested only on disjoint solids with convex sharp edges plus bore, cone, sphere and torus outlines. Concave edges, fillets, NURBS faces, touching or overlapping parts, and sections were not tested.",
 "Intervals shorter than 1/600 of a curve (17 to 32 per run) were not voted on in the prototype, so their handling is a proposal only.",
 "Prototype breakpoints came from sampled polylines, not from drift_geom::intersect or Newton. Exact end points in the real pipeline are reasoned, not measured.",
 "No timing of the hybrid in Rust. The cost of pairwise curve crossings on dense parts is unknown.",
 "NURBS outline and section tracing, including finding small closed loops, is reasoned only.",
 "Suggested settings (15° step, chord error 1/10,000 of size, 2δ skip distance, 0.5° smooth-edge angle, merge tolerance 1e-7 × size) are starting points. The prototype used 2.5 times an upper-bound sag of twice the per-circle value, with evenly stepped meshes. Tune on real STEP files.",
 "OCCT documentation site and arxiv.org were blocked. OCCT statements come from its GitHub source and guide at V7_9_0; the two research papers were seen only as search summaries.",
 "No published timings were found comparing OCCT's exact and polygon hidden-line methods; only the statements that polygon is faster.",
 "ISO/ASME rules for drawing tangent edges were not checked at source.",
 "The kurbo GitHub link was not opened; the API and licence header were read from the 0.13.1 crate source.",
 "Whether the chosen STEP reader or kernel supplies trims, shared edge points, per-triangle face ids and UVs in the form assumed here depends on the other research strands."
]