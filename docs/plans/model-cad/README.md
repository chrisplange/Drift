# Plan: CAD import and better views from 3D models

*Planned 2026-12-24 against `ae3e0a5c`. T0 has been run: [results](T0-results.md). Nothing else is built. Extends
[model-views-design.md](../../model-views-design.md).*

**Goal.** Import STEP with its real planes, cylinders and curves, so views, sections and dimensions
are exact. Alongside: draw the lines where parts pass through each other, hatch overlapping solids
correctly, and keep dimensions when the model file changes.

This file is the plan. [`detail/`](detail) holds each full design and the review that attacked it.
**Where they differ, this file wins, then the `check` parts, then the designs.** Line numbers are as of
`ae3e0a5c`. [`prototypes/`](prototypes) holds the experiments: to learn from, not to merge. `/tmp/...` paths in `detail/` were a temporary machine's and are gone.

## Decisions for the owner

**Decided 2026-12-24:** 1 yes (T0 only, in a throwaway folder), 2 yes (M1–M4 wait), 3 whole. 4–6 are open.

**T0 came back "no-go as it stands"**: `haecceity` reads well, but its mesher hangs on a drilled ball. The proposal is to keep it for
reading and exact geometry and add C2b, Drift's own mesher. **C2 and C2b wait for the owner's yes to that**, which also settles decision 4.

| # | Question | Recommendation | Needed before |
|---|---|---|---|
| 1 | May a session download, build and run third-party STEP crates in a throwaway folder? The auto mode check denied this during planning. | Yes, for T0 only, with no credentials in reach | T0 |
| 2 | Put off true-width and smooth outlines for OBJ/STL (M1–M4)? | Yes. It is the most intricate work here (its review found three blocking faults), and STEP gives exact widths anyway | Wave 2 |
| 3 | In a section, draw overlapping solids whole, or merge them into one piece? | Whole, each with its own hatch. Merging brings the cut-away lines back on the hatch layer | P2 |
| 4 | If the trial passes, depend on `haecceity`, a two-month-old library mostly by one person? | Yes, pinned and behind Drift's own types. OpenCascade is mature, but needs C++ and has no clean way into the web build | C2 |
| 5 | A STEP file with one unreadable shape: refuse it all, or draw the rest? `haecceity` refuses it all, except for offset surfaces | Refuse it, naming the shape, in the first release. Drawing the rest needs a patch to the library; decide from how often T0 sees it | C2 |
| 6 | Turn the paused Web build CI job back on (`if: false` in `ci.yml`)? | Yes, before C8. Without it nothing checks the 8 MiB limit | C8 |

Defaults taken unless you object: intersection lines are always on and share the Model edges layer;
smooth joins (a fillet meeting a face) are off, with an option; updates are never automatic; where a
hand edit and a model change collide, the model wins and the edit is named first; the drawing stores
the model file's name and hash, never its path.

## Order

| Wave | PRs | Tier | You get |
|---|---|---|---|
| **1** | T0 STEP trial (no PR) · P1 groundwork, then P2 overlapping sections · P3 "export STEP" messages | gated | A go or no-go on STEP; correct hatches |
| **2** | C1 exact types, then P4 intersection lines · C2 STEP reader, then C2b meshing its faces | gated | Lines where parts cross |
| **3** | C3 exact outlines, C4 hidden lines (**second go/no-go**), C5 exact sections | gated | Exact drawing, not yet reachable |
| **4** | C6a views drawn in the background, then C6b STEP on the desktop | gated | **STEP import** |
| **5** | U1 matching, U2 records, U3a and U3b apply, U4 command, U5 notice | mixed | Dimensions survive a changed file |
| **Later** | C7 freeform outlines · C8 STEP in the browser · C9 glTF and 3MF · C10 Rhino, then FreeCAD · M1–M4 mesh outlines · Blender link | gated | |

- **Why updating comes after the exact drawing work:** it matches curves by their shape. Records written before the
  linework settles would report changes in files that never changed.
- **If T0 is a no-go:** P1–P4 still stand. Stop C2 and everything after it, and plan again.
- **Parallel work:** nearly everything edits `crates/drift-io/src/model/`. Run at most the lanes shown
  with "·", and never two PRs that edit `project.rs`.
- Compute each tier with `scripts/tier.py`. Every PR's base is `main`, so a PR waits for the one before it to merge.

## Every PR

- Existing model tests pass unedited, unless the PR says which output changed and why.
- `placed_ok` (from P1) passes on its models: the document has as many curves as the view set, and none on "Model hatch".
- The time per view, for the same three models as P1. No wall-clock asserts in normal tests.
- Clippy for wasm32 `drift-web` is clean, and the change in web build size is stated.
- Only its own bullet changes in the design note. FEATURES.md changes when users can see something.

## Wave 1

### T0. STEP trial (experiment, nothing merged): **done**, see [T0-results.md](T0-results.md)
Needs decision 1. Run `haecceity` 0.7.3 (default features off), `step-io` 0.4.0 and `cadmpeg-codec-step`,
native and wasm32. `haecceity` uses `step-io` to parse, so only `cadmpeg` is an independent
fallback. Start from `prototypes/step-trial-harness.patch`; `detail/cad-r-kernels.md` and
`cad-r-formats.md` say where test files came from. Don't commit files without a confirmed licence.

*Done when* the issue has the numbers and a go or no-go:
- It builds on Rust 1.92 and wasm32, and cargo-deny passes.
- All NIST and AP214 files read, except the one with only external references. So do three or more real assemblies of
  10 MB or more. Results are given **per group**, not as one average.
- Counts by kind match `prototypes/step-corpus-results.txt`, or the difference is explained.
- Mesh volume agrees with the exact volume, and the share of files with *every* face meshed is stated.
- `as1-oc-214.stp`: 28 spline faces recovered as cylinders, radii 5 and 7.5 mm within 1e-6.
- **Mixed units:** one inch part and one mm part in one assembly. From its source, `haecceity` applies the first
  unit it finds to the whole file. Also a file with no unit, and one mixing degrees and radians.
- **Bad files:** a good part beside one with a dangling reference, an unknown surface, an unresolvable closed
  edge or a face without bounds. Record which are refused whole.
- 100,000 damaged inputs: no panic, stack overflow or run over 20 s.
- Peak memory as a multiple of file size, read time (go if under 5 s native for the largest four) and
  gzipped wasm size (go if under 3 MB).
- The real size of today's web build after `wasm-opt`.

### P1. Groundwork: output unchanged
Split `tests.rs` by topic. Pull the camera-free sharp edges, circles and chain walk out of
`edges()`/`circled()`, and the vertex joiner out of `welded()`. Add `placed_ok`.

*Done when:* output is identical, and a table test pins curve counts by kind and ink for the three STL test files in ten views.

### P2. Sections of overlapping solids
Fixes wrong output today: a rod through a plate with no hole comes out as a blank hole.
Detail: `intersections.md` slice 3, **without `united()`**.
- Hide by winding; keep even-odd where the outline doesn't balance, or a file with one flipped face loses things.
- Loop roles by signed area. At a vertex with several ways on, choose by angle, and go straight back only if there is no other way.

*Done when:* the rod in the plate gives 8 cut lines and 2 hatched pieces; a box on a box 7 lines and 2 pieces;
boxes flush at a corner and at an edge have the right hatched area by `Editor::fill_shapes`; a peg with facets equal to its hole's
still gives one circle; a flipped face loses nothing beside it.

### P3. Messages for files Drift can't read
Dropping `.sldprt`, `.f3d`, `.ipt`, `.skp`, `.plasticity`, `.x_t`, `.sat`, `.iges`, `.jt`, `.ifc`, `.3dm` or `.fcstd`
says what to export instead. Until C6b that is OBJ or STL, and afterwards usually STEP: keep the advice in one table.

*Done when:* a test shows every listed extension gives its message and changes nothing.

## Wave 2

### C1. Exact model types, and 3D curves to drawing curves
`Model { mesh, brep: Option<Brep>, info }`; `views` takes `&Model`. Types in `detail/cad-design.md`. No new `Shape` kinds.
- Fix `Ellipse::of` here: its mesh-sized tolerances turn thin ellipses into lines.
- Fit tolerance is the larger of 1e-4 mm and an agreed share of the model's size.
- Agree the **origin record** now, as U2 stores it: view, role, part and instance path, shape signature, side the material is on, optional name or UUID.
- Put the exact drawing code behind a `drift-io` feature that `drift-web` leaves off.

*Done when:* mesh linework is identical; circles project within 1e-9 of size over fixed-seed views plus
nearly edge-on and nearly square ones; fits hold at 2,000 samples, on a 1 mm and a 100 m part; all 24
quarter turns keep every surface and radius; web size is unchanged within noise.

### P4. Intersection lines
Search once on reading, store as `Mesh.seams`, and draw through the sharp-edge code. Crossings under 31° aren't
drawn. Detail: `intersections.md` slices 1, 2 and 4. Prototype: `seams.patch`.
- Drop specks on a peg's rim: pieces in a recognised circle's plane, between its facets' inner and outer radius.
- Tag each piece with its two faces, so STEP can solve the exact curve later.
- Cap found pieces at about 200,000, and say so truthfully: "This model is too detailed to look for lines where parts pass through each other, so any there are left out."

*Done when:* the 600-heap test passes; pegs of 32 to 200 facets at several turns, tight and loose, never draw more curves
than before; rays agree both ways on a rod (square and slanted) through a plate, a ball in a plate and crossed rods; the three
STL files don't change; wasm time is measured before the limit is fixed.

### C2. STEP reader crate, `drift-cad`
After a "go". One adapter file names the library, pinned with `=`. Not reachable from the app yet. List the crate as gated in `tiers.txt`, and run `scripts/notices.py`.
- Compare each part's unit with the file's. Correct the part, or refuse the file: **a silent wrong size is a failure.**
- Raise Drift's `rust-version` (the library needs more than 1.92; T0 used 1.97).
- `declared_length_unit()` is `None` for both mixed and missing units: look at each part's to tell them apart.
- Keep loose faces outside a solid apart: they draw, but hide nothing.
- Recover planes, cylinders, cones, spheres and tori from splines in Drift's own code (the library's recovery missed all 70 in `as1-oc-214`), and lines, circles and ellipses from spline edges. Class edges as sharp, smooth, seam or open.
- A STEP file holding only a mesh gets a clear message; reading those is later work.

*Done when:* `as1_pair_agree`; `inch_metre_mm_same_size`; `mixed_units_right_or_refused`; `no_unit_asks`; 100 copies hold one part's
geometry; a mirrored part is right or reported; each kind of bad entity from T0 has a test and is never dropped silently; hostile files
return errors on a 1 MB stack.

### C2b. Mesh the faces of exact models
Added after T0. In `drift-io`, from the `Brep` types, with no use of `haecceity`'s mesher. Plane, cylinder, cone, sphere and torus with any number of holes, and
trimmed spline faces. Neighbours share the points on their common edge. Every loop has a work limit, so a face can fail but never hang.

*Done when:* a ball with one hole, two and three meshes; each solid's volume in the corpus is within 0.1% of the exact one; every face in the 12 MB and 15 MB
assemblies meshes or is named; meshing the 12 MB one takes under 3 s native; solids that are closed in the file have closed meshes; 100,000 damaged inputs give no panic or hang.

## Wave 3

### C3. Exact edges and outlines
Plane, cylinder, cone, sphere and torus, on hand-made solids. Seams never split a curve.
`ViewSet`, `Placed` and `add_to_document` change, to carry a **list** of origins per curve: a box's front edge is also its back edge.

*Done when:* an r = 50 rod is 100 mm wide within 1e-9; a sphere is one circle in every view; torus outlines and
cusps match the formula within 1e-4 mm; after `add_to_document`, a box and two flush parts give the right full set of origins for each curve.

### C4. Hidden lines on exact models — second go/no-go
Detail: `cad-r-exact.md`, with these corrections:
- **A face can hide its own curve further along** (torus, elbow, fillet). Skip only nearby facets of its own; the exact ray test includes its own face, less the root at its start.
- **Touching surfaces** don't hide a curve lying on them, unless solid carries on towards the viewer.
- Changes can also happen where a curve enters another solid.

*Done when:* 200 random scenes with concave edges, touching and overlapping solids have no wrong stretch over 1e-4 of size against
independent rays; the same for a torus at 55° and 70°, a 270° elbow, a rounded groove, a block on a plate, a pin in an equal
bore, flush blocks and identical overlapping parts; visible length on real files agrees with the library's own view within
0.1%, with each exception saved as a test; time is given for a full default set of views as well as for one.

### C5. Exact sections and hatches
Exact shapes, the mesh giving only the order of the loops. Curves behind are clipped at the cut plane, and what is in front hides nothing.

*Done when:* a slanted cut through a rod is one exact ellipse; every loop closes on fixtures and NIST parts at 20 cut
positions each; hatched area is within 1e-4; a grazing cut is right or noted; a curve crossing the plane is cut exactly there.

## Wave 4

### C6a. Draw views in the background
Views are drawn on the UI thread at every option change today, which could freeze a large part for seconds.

*Done when:* with a view slowed to 5 s, the dialog repaints, options change, the old preview stays, and a late result is ignored.

### C6b. STEP on the desktop: the release
`.step`, `.stp`, `.p21` and `.stpz`, behind the experimental switch. Unit from the file, a parts list, a report before import, a
tangent edges option, exact face picking.
- Read inside `drift_platform::crash::catch` *on the worker thread*, with a set stack size. If T0 found files that end the process or use too much memory, read in a child process instead.
- Freeform outlines still come from the mesh, and a note says so.
- Correct the design note's claim that STEP needs a modelling kernel. Add a regression checklist row and a smoke test.

*Done when:* an inch part opens as inches with no question; an imported hole measures its true diameter **in the
document**, as do a rod's width and an arc's radius; hiding a part removes its lines and shading; Cancel is immediate; a
reader panic leaves drawings untouched and writes no crash note; nothing changes with the switch off; installer growth is stated.

## Wave 5: keep dimensions when the file changes
Detail: `update.md`, corrected by `fit.md` section 4 (U1–U5).

**First make a real test pair:** two exports of one part, changed in between, as STEP and STL. Nobody has tested this on
one. STEP ids don't last between exports, and names are only hints.

- **U1. Redraw in the same frame, and match.** Try all three alignments and keep the one with the most exact matches.
  STEP matches by part, then 3D shape, then position; meshes by position and material side. Never guess between equals.
  *Done when:* moves of 2, 10 and 30 mm on each axis match every curve; edits with known answers give **zero wrong matches**; 1% and 10% scaling, turned models and inch files are covered.
- **U2. Records in the `.drift` file.** One format change for meshes and STEP. Heavy matrix.
  *Done when:* round trip, fixture and hostile-file tests pass, and a drawing without a model saves byte for byte as before.
- **U3a. Apply: curves, points, hand edits, undo, report.** One `apply(&mut Editor)`, tried on a throwaway copy first, so the dialog tells the truth.
  *Done when:* ids survive for dimensions, sheet dimensions and leaders; undo is exact; a user's locked line doesn't move and is named.
- **U3b. Hatches, relations, crops.** Start with a test of pinned points together with linked guides. If `solve.rs` has to change, stop and make a **solver-tier** PR.
- **U4. "Update 3D views…" and its dialog.** *Done when:* import, dimension, change the file, update, undo works as a UI test, and Cancel or a bad file changes nothing.
- **U5. "The file has changed" notice.** Desktop only, after U4 has been used on real parts.

The dialog says a lost dimension is *listed*. It mustn't promise that every kept one is right: in a mesh, a part that moves by exactly
one hole spacing can't be detected.

U3a and U3b are auto tier, though they reshape drawings. Nothing calls them until U4, so ask for a review if you want to read them first.

## Later
- **C7. Freeform outlines and sections**, traced on the splines.
- **C8. STEP in the browser.** A second wasm in a worker, fetched on first use, that reads *and* draws. Needs decision 6 and a size limit per file.
- **C9. glTF and 3MF.** Meshes, but they state their unit.
- **C10. Rhino 3DM, then FreeCAD**, each with its own trial. IGES, Parasolid and ACIS on request. IFC is its own project.
- **M1–M4. True-width and smooth outlines for OBJ/STL**: `fit.md` L1, L2, L5 and L6. Use C3's outline code for recovered cylinders. If these land after U4,
  drawings already recorded will offer a one-time change.
- **Exact intersection curves for STEP**, using P4's face tags. Until then STEP says those lines are approximate.
- **Blender live link**, after U4 has been used.

## Dropped
Cavity shading: its review found that it shades outside edges and background on a plain box. Also `united()`, OpenCascade, a separate
helper program and native SolidWorks or Fusion files.

## What hasn't been tested
- Mirrored parts and voids in STEP files, and `cadmpeg`'s geometry. T0 lists what it covered.
- Exact hidden lines were prototyped only on separate, simple solids.
- The STEP test files hold few assemblies, and no offset surfaces or voids.

## Starting a wave
> ultracode. Build wave 1 of `docs/plans/model-cad/README.md` (on branch `claude/laughing-lovelace-jo160t` if it isn't on main yet). My decisions: 2 yes, 3 whole. T0 is done. First open
> one issue per item with its "Done when". Give each PR its own worktree from `origin/main`, an implementer and a separate reviewer who tries
> to break it. Open the PRs, don't merge. Stop at the end of the wave.

For later waves, change the number and add any decisions they need. Waves 3 and 4 stop if C4 is a no-go.
