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

**Decided 2026-12-24:** the STEP trial (done), M1–M4 wait, and overlapping solids are each drawn whole in a section.
A to F below are all **yes, as recommended**. Only G is open.
The report for D is written: [haecceity-report.md](haecceity-report.md). It hasn't been sent.

| # | Question | Recommendation | Needed before |
|---|---|---|---|
| A | Release STEP early (R1), with true edges, holes and arcs, and outlines and hidden lines from a fine mesh at first? | Yes. Exact outlines, hidden lines and sections then upgrade something that works. If they fail (C4), you still have STEP | Wave 2 |
| B | Depend on `haecceity`, two months old and mostly one person's work? | Yes, pinned, behind Drift's own types. `step-io` alone is smaller and faster, and keeps the good parts of a damaged file, but Drift would have to work out how each face's edges lie on its surface, and lose the exact volumes and a second opinion on hidden lines | C2 |
| C | For R1, use the library's mesher with a small patch, and write Drift's own (C2b) only if real files need it? | Yes. A few changed lines cured the hang found in T0. The cost is carrying a patched copy until the author takes the fix, some faces that won't mesh, and big files staying slow | C2 |
| D | Report the hang to the library's author? | Yes. Nothing has been sent | C2 |
| E | A STEP file with one unreadable shape: refuse it all, or draw the rest? | Refuse, naming the shape, in R1. That is what the library does, except for offset surfaces | C2 |
| F | PLAN.md lists 3D as not in v1. Is this much import work in scope? | Yes, as import for drawings only. PLAN.md now says so | Wave 2 |
| G | Turn the paused Web build CI job back on (`if: false` in `ci.yml`)? | Yes, before C8. Without it nothing checks the 8 MiB limit | C8 |

Defaults taken unless you object: intersection lines are always on and share the Model edges layer;
smooth joins (a fillet meeting a face) are off, with an option; updates are never automatic; where a
hand edit and a model change collide, the model wins and the edit is named first; the drawing stores
the model file's name and hash, never its path.

## Order

"→" means **the first must be merged by the owner before the second starts**, since every PR's base is `main`. "·" can run side by side.

| Wave | PRs | Tier | You get |
|---|---|---|---|
| **1** | P1 groundwork → P2 overlapping sections · P3 "export this instead" messages | gated | Correct hatches |
| **2** | C1 exact types → C2 STEP reader · E1 true edges. C6a background drawing, after C1 | gated; C6a is **auto** and merges itself | Nothing visible yet |
| **3** | R1 STEP on the desktop | gated | **STEP import** |
| **4** | P4 intersection lines → C3 exact outlines → C4 hidden lines (**go/no-go**) → C5 exact sections | gated | Exact outlines and sections |
| **5** | U1 matching · U2 records → U3a → U3b → U4 command → U5 notice | mixed | Dimensions survive a changed file |
| **Later** | C2b Drift's own mesher, if needed · C7 freeform outlines · C8 STEP in the browser · C9 glTF and 3MF · C10 Rhino, then FreeCAD · M1–M4 mesh outlines · Blender link | gated | |

- **Drawings made before wave 5 can't be updated later:** they hold no record of their model. The import dialog should say so from R1.
- **Why updating comes after the exact work:** it matches curves by shape, so records written before the linework settles would report changes in files
  that never changed. C7 and exact intersection curves will still do that once for the curves they touch.
- **If C4 is a no-go,** R1 stays as it is, and wave 5 can go ahead on R1's linework.
- Lanes own files: in wave 2, C2 has `crates/drift-cad` and E1 has `crates/drift-io/src/model`. Never have two open PRs that edit `project.rs`.
- Compute each tier with `scripts/tier.py`.

## Every PR

- Existing model tests pass unedited, unless the PR says which output changed and why.
- `placed_ok` (from P1) passes on its models: the document has as many curves as the view set, and none on "Model hatch".
- The time per view, for the same three models as P1. No wall-clock asserts in normal tests.
- Clippy for wasm32 `drift-web` is clean, and the change in web build size is stated.
- Only its own bullet changes in the design note. FEATURES.md changes when users can see something.

## T0. STEP trial: done
See [T0-results.md](T0-results.md).

## Wave 1

**Status, 2026-12-24:** P1 is #891 and P3 is #892; both wait for the 2.0.7 tag. P2 (#884) starts from `main` once #891 is merged.
Its tests are already there, ignored. Two cases the builder found that P2's rules don't cover: a rod *thicker* than its hole, cut level, still hatches as a ring; and a rod
flush with both faces of the plate puts curves on the hatch layer. Decide in P2 whether to fix them or list them as limits.

**Web size:** the build was about 10 KB under its 8 MiB limit. The owner chose to raise it: #893 makes it 9.5 MiB gzipped and turns the check back on (decision G).
The hard ceiling is Cloudflare Pages' 25 MiB a file, about 9.9 MiB gzipped, so STEP's reader still has to be a separate file (C8).

### P1. Groundwork: output unchanged
Split `tests.rs` by topic. Pull the camera-free sharp edges, circles and chain walk out of
`edges()`/`circled()`, and the vertex joiner out of `welded()`. Add `placed_ok`.
P2 fixes a gated bug, and WORKFLOW.md wants the failing test first: **P1 also lands P2's tests, ignored and naming its issue.**

*Done when:* output is identical, and a table test pins curve counts by kind and ink for the three STL test files in ten views.

### P2. Sections of overlapping solids
Fixes wrong output today: a rod through a plate with no hole comes out as a blank hole.
Detail: `intersections.md` slice 3, **without `united()`**. A reviewer built these rules and all 28 existing model tests passed.
- **Turn every connected piece of mesh the right way out first**, by its signed volume. Otherwise a mirrored plate's holes are hatched over.
- Hide by winding; keep even-odd where the outline doesn't balance, or a file with one flipped face loses things. Loop roles by signed area.
- **Walking a loop:** at a vertex with several ways on, take the sharpest right turn (outer loops run counter-clockwise); go straight back only if there is no other way;
  and when the walk returns to a vertex already in the chain, split that part off as its own loop. All three are needed: where boxes share a corner the ways on
  point the same way, so no angle can choose.
- **Break drawn cut lines, and the hatch loops, where another loop's corner lies on them.** Otherwise the line is merged, the hatch can't find its edge, and the importer
  draws it again on "Model hatch". This happens today.

*Done when* (areas by `Editor::fill_shapes`; `placed_ok` holds for every one):
- Rod through an unbored plate: 8 cut lines and **2** hatched pieces (today 1).
- A box sharing a big box's corner: pieces of 400 and 100, not one of 300. Two crossing boxes flush at a corner: 300 and 200.
- An equal box on a box, and side by side: 2 pieces each (today 1).
- A small box centred on a big one: 9 lines (worked out by hand, not run) and 2 pieces. Today it is 7 lines, with one more on the hatch layer.
- A bored plate wound inside out keeps its hole blank; the same plate with a rod through it is hatched solid.
- A peg with facets equal to its hole's still gives one circle. A flipped face loses nothing beside it.

### P3. Messages for files Drift can't read
One table from file type to what to export instead: `.step`, `.stp`, `.p21`, `.stpz`, `.igs`, `.iges`, `.x_t`, `.x_b`, `.sat`, `.sab`, `.sldprt`, `.sldasm`, `.f3d`,
`.ipt`, `.iam`, `.skp`, `.plasticity`, `.jt`, `.ifc`, `.3dm`, `.fcstd`, `.glb`, `.gltf`, `.3mf`. Until R1 the advice is OBJ or STL, and afterwards usually STEP.
With the experiment switched off, OBJ and STL are refused too, so the message must also say which preference to tick.

*Done when:* a test shows every listed type gives its message, with the switch on and off, and changes nothing.

## Wave 2

### C1. Exact model types, and 3D curves to drawing curves
`Model { mesh, brep: Option<Brep>, info }`; `views` takes `&Model`. Types in `detail/cad-design.md`. No new `Shape` kinds.
- Fix `Ellipse::of` here: its mesh-sized tolerances turn thin ellipses into lines.
- Fit tolerance is the larger of 1e-4 mm and an agreed share of the model's size.
- Write down the **whole update record** now, so the file format changes once. *Per model:* name, hash, unit and any override, frame, turn, hidden parts, tangent edges on or
  off, view options. *Per view:* side, place, section plane in mm. *Per curve:* a **list** of origins (role, part and instance path, shape signature, side the material is on,
  optional name or UUID). For faces, include how their loops lie in the surface's parameters, which a mesher needs.
- Put the exact drawing code behind a `drift-io` feature that `drift-web` leaves off.

*Done when:* mesh linework is identical; circles project within 1e-9 of size over fixed-seed views plus
nearly edge-on and nearly square ones; fits hold at 2,000 samples, on a 1 mm and a 100 m part; all 24
quarter turns keep every surface and radius. Build the web app with `trunk` locally and state its size before and after: CI doesn't.

### C2. STEP reader crate, `drift-cad`
Needs decisions B to E, and C1 merged. One adapter file names the library, pinned with `=`. Not reachable from the app yet. List the crate as gated in `tiers.txt`, run
`scripts/notices.py`, and raise `rust-version` (the library needs more than 1.92; T0 used 1.97).
- **Units: work them out in Drift's own code, from the file's raw records.** The library scales everything by the first unit it finds, and `declared_length_unit()` can name the *right* unit
  while the geometry is the *wrong* size. Collect the unit of every shape representation, including the assembly ones that hold placements. Compare them as numbers, within 1e-9, never by name:
  SolidWorks writes an inch as 0.02539999999999999897. If any differs from the first, correct it or refuse the file. If only some state a unit, ask.
- **Mesher:** a patched copy with the two sphere fixes and a hard cap on the work per face. Start from `prototypes/step-trial/haecceity-slit-sphere-experiment.patch`, which has debug
  code to remove. Mesh each part once, never the flattened assembly.
- A face that won't mesh is reported by part and kind, and its edges are still drawn.
- Loose faces outside a solid are drawn but hide nothing.
- Recover planes, cylinders, cones, spheres and tori from splines in Drift's own code, **from the surface alone**; hold the edges only to the file's stated uncertainty. The library also tests edges at
  its own tighter limit, which is why it recovers none in `as1-oc-214`. Lines, circles and ellipses likewise from spline edges.
- A STEP file holding only a mesh gets a clear message.

*Done when:*
- `as1_pair_agree`: 28 distinct cylinder faces (70 once placed) in both versions of the assembly.
- Every unit file in `prototypes/step-trial/made/` comes in at its true size, is refused, or asks. **A silent wrong size is a failure.** An inch part from SolidWorks is recognised.
- A ball bounded only by slits (one and two, exact and with 1e-16 noise) and a ball with a hole on its axis mesh. Balls with holes off the axis mesh or are named.
- 100 copies hold one part's geometry; a mirrored part and a void are right or reported; each kind of bad entity from T0 has a test.
- Damaged inputs: 10,000 **that reach the mesher**, on 1 MB stacks, with no panic and none over 5 s.

### E1. True edges on exact models
In `drift-io`, on hand-made solids, alongside C2. Draw each edge from its own curve in place of the mesh's sharp edges and guessed circles. Outlines and hidden or seen still come from
today's code on a fine mesh. Straight, circular and elliptical edges go through `Linework` as now; spline edges are Béziers, cut where they become hidden. Seams aren't drawn, and smooth joins only if asked.
Sections cut the mesh as today, but take circles from the model where the cut is square to a cylinder.

*Done when:* a hole's diameter and an arc's radius are exact within 1e-9 of size *in the document*; a rod's outline is within the stated tolerance of its true width; hidden
stretches of the 600-heap boxes match today's; mesh files draw exactly as before.

### C6a. Draw views in the background
Views are drawn on the UI thread at every option change today, which could freeze a large part for seconds. **Auto tier:** it merges itself on green, so say if you want to read it first.

*Done when:* with a view slowed to 5 s, the dialog repaints, options change, the old preview stays, and a late result is ignored.

## Wave 3

### R1. STEP on the desktop: the release
`.step`, `.stp`, `.p21` and `.stpz`, behind the experimental switch. Unit from the file, a parts list, a report before import, exact face picking.
- Read inside `drift_platform::crash::catch` *on the worker thread*, with a set stack size and a size limit. T0 saw reading take 26 times the file's size in memory.
- The dialog says what is approximate: outlines, sections and lines hidden near a face that wouldn't mesh. It also says the drawing can't be updated from the file later.
- Update P3's advice. Correct the design note's claim that STEP needs a modelling kernel. Add a regression checklist row and a smoke test.

*Done when:* an inch part opens as inches with no question; an imported hole measures its true diameter in the document; hiding a part removes its lines and shading;
Cancel is immediate; a reader panic leaves drawings untouched and writes no crash note; nothing changes with the switch off; installer growth is stated; the owner has tried it on
their own files, including one large assembly.

## Wave 4: exact outlines, hidden lines and sections

### P4. Intersection lines
Search once on reading, store as `Mesh.seams`, and draw through the sharp-edge code. Crossings under 31° aren't
drawn. Detail: `intersections.md` slices 1, 2 and 4. Prototype: `seams.patch`.
- Drop specks on a peg's rim: pieces in a recognised circle's plane, between its facets' inner and outer radius.
- Tag each piece with its two faces, so STEP can solve the exact curve later.
- Cap found pieces at about 200,000, and say so truthfully: "This model is too detailed to look for lines where parts pass through each other, so any there are left out."

*Done when:* the 600-heap test passes; pegs of 32 to 200 facets at several turns, tight and loose, never draw more curves
than before; rays agree both ways on a rod (square and slanted) through a plate, a ball in a plate and crossed rods; the three
STL files don't change; wasm time is measured before the limit is fixed.

### C3. Exact outlines
Plane, cylinder, cone, sphere and torus. Builds on E1. Seams never split a curve.
`ViewSet`, `Placed` and `add_to_document` change, to carry a **list** of origins per curve: a box's front edge is also its back edge.

*Done when:* an r = 50 rod is 100 mm wide within 1e-9; a sphere is one circle in every view; torus outlines and
cusps match the formula within 1e-4 mm; after `add_to_document`, a box and two flush parts give the right full set of origins for each curve.

### C4. Hidden lines on exact models: go/no-go
Detail: `cad-r-exact.md`, with these corrections:
- **A face can hide its own curve further along** (torus, elbow, fillet). Skip only nearby facets of its own; the exact ray test includes its own face, less the root at its start.
- **Touching surfaces** don't hide a curve lying on them, unless solid carries on towards the viewer.
- Changes can also happen where a curve enters another solid.

*Done when:* 200 random scenes with concave edges, touching and overlapping solids have no wrong stretch over 1e-4 of size against
independent rays; the same for a torus at 55° and 70°, a 270° elbow, a rounded groove, a block on a plate, a pin in an equal
bore, flush blocks and identical overlapping parts; visible length on real files agrees with the library's own view within
0.1%, with each exception saved as a test; time is given for a full default set of views as well as for one. If it's a no-go, keep C3's outlines with E1's hiding.

### C5. Exact sections and hatches
Exact shapes, the mesh giving only the order of the loops. Curves behind are clipped at the cut plane, and what is in front hides nothing.

*Done when:* a slanted cut through a rod is one exact ellipse; every loop closes on fixtures and NIST parts at 20 cut
positions each; hatched area is within 1e-4; a grazing cut is right or noted; a curve crossing the plane is cut exactly there.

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
- **C2b. Drift's own mesher.** Worth it if real files show faces that won't mesh, or are too slow or heavy: not because of the hang, which a patch fixes. It is probably the largest item here, so **write and
  review `detail/mesher.md` first**: method, tolerance, seams, poles, shared edge points, work cap, spline faces as a second PR. State volume accuracy against the chosen tolerance and check that it shrinks as
  that is refined: 0.1% needs steps of about 4° on a rod and under 3° on a ball. Test on the robot and buggy files named in `T0-results.md`.
- **C7. Freeform outlines and sections**, traced on the splines.
- **C8. STEP in the browser.** A second wasm in a worker, fetched on first use, that reads *and* draws. Needs decision G and a size limit per file.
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
- Mirrored parts, offset surfaces from real programs, real mixed-unit assemblies, and large CATIA, NX or Creo files. A third large assembly may well show more faults.
- E1's mix of exact edges and mesh hiding.
- Exact hidden lines were prototyped only on separate, simple solids.
- The STEP test files hold few assemblies, and no offset surfaces or voids.

## Starting a wave
> ultracode. Build wave 1 of `docs/plans/model-cad/README.md` (on branch `claude/laughing-lovelace-jo160t` if it isn't on main yet). First open one issue each for P1, P2 and P3 with
> its "Done when". Then build P1 and P3, each in its own worktree from `origin/main`, with an implementer and a separate reviewer who tries to break it. Open those two PRs, then **stop
> and tell me**. Don't merge, and don't stack P2 on P1: start P2 from `origin/main` once I say P1 is merged.

For later waves, change the names and keep the stop at every "→".
