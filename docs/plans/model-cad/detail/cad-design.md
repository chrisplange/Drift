
## summary
Build STEP (AP203/214/242) first, as the only exact format in the first release. A new crate, `drift-cad`, reads the file with the pure-Rust `haecceity` crate and turns it into Drift's own exact model: real planes, cylinders, cones, spheres, tori, NURBS, circles and splines, plus a triangle mesh in which every triangle knows its face. Drift draws each line from its exact source curve and uses the mesh only to decide whether a stretch is hidden. OBJ and STL stay on today's path.

GATE FIRST. No candidate STEP crate has ever been compiled or run: an earlier agent's build was denied by the auto mode check, and I did not retry it. Slice 0 is that trial and needs the owner's go-ahead. Slices 1, 3 and 9 need no outside crate and can start now.

WHAT I MEASURED
- Web size: the web build has almost no room. The app's wasm at ae3e0a5, stripped of custom sections, is 8.26 MiB gzipped before wasm-bindgen and wasm-opt. CI's limit after them is 8 MiB (.github/workflows/ci.yml:207-211). The final size was not measured (no wasm-opt here), but the reader should not go into the main download. Plan: a second wasm file, fetched only when someone opens a STEP file.
- STEP ids: they do not give lasting identity.
  - Face names appear in 20 of the 156 corpus files, and in none of the 120 FreeCAD-library and SolidWorks/Alibre files.
  - Names are not unique: NIST CTC-02 has 637 named faces but 454 distinct names. Two different NIST parts share 13 names.
  - UUID attributes appear in 1 of 156 files.

READ IN SOURCE, NOT RUN (haecceity 0.7.3)
- It has typed surfaces, per-face meshes with shared edge points, assemblies with placements, product names, declared unit, uncertainty and input limits.
- Its hidden-line view refuses the whole drawing if one face is unresolved, and returns outlines as points only. So Drift does its own drawing and uses haecceity's view only as a test oracle.

ORDER
0 gate; 1 model types and curves; 2 STEP reader; 3 outlines; 4 hidden lines (second gate); 5 sections; 6 desktop release; 7 freeform outlines; 8 web; 9 clear messages, glTF and 3MF (any time); 10 Rhino 3DM, then FreeCAD.

## architecture
## Data flow

```
STEP bytes -> drift-cad (haecceity behind ONE adapter file)
   desktop: worker thread + catch_unwind      web: lazily fetched second wasm in a Web Worker
        -> Model { mesh, brep: Some(Brep), info }  -> drift_io::model::views -> ViewSet (as today)
OBJ/STL -> Mesh::read -> Model { mesh, brep: None } -> today's code, unchanged
```

- `views` takes only `&Mesh` today (crates/drift-io/src/model/mod.rs:249). It becomes `views(&Model, ..)`. Everything after `ViewSet` (layout, layers, hatches, sheets: mod.rs:300-494) stays.
- **Types live in `drift-io/src/model/brep.rs`, with no outside crate named there.** `drift-cad` depends on drift-io, never the reverse. `drift-app` depends on `drift-cad` on desktop only.
- **Why haecceity:** of the crates surveyed it has the best fit on paper: trims, face-tagged meshes, recovery of plane, cylinder, cone and sphere from splines, and an independent hidden-line view. Pin `=0.7.3`, default features off. That also leaves out its optional `manifest` feature, the only place I found `unsafe`.
- **Fallback if it fails the gate:** step-io for parsing only. Drift would then write trimming and meshing, which is a new plan, not a swap.
- **Not used:** OpenCascade, a helper program, truck-stepio (drops faces with only a stderr message).

## Types

```rust
pub struct Model { pub mesh: Mesh, pub brep: Option<Brep>, pub info: ModelInfo }
pub struct Brep {
  pub parts: Vec<PartDef>,       // geometry once, in its own coordinates, mm
  pub instances: Vec<Instance>,  // part, rigid placement, name path, shown
  pub tri_face: Vec<FaceRef>, pub tri_normals: Vec<[DVec3;3]>, pub tri_uv: Vec<[DVec2;3]>,
}
pub struct PartDef { name, product_id, solids, faces: Vec<Face>, edges: Vec<Edge>, tol }
pub struct Face { surface: Surface, was_spline: bool, outward: bool, loops, solid, source: SourceId }
pub struct Edge { curve: Curve3, range, faces: [Option<u32>;2], join: Sharp|Smooth|Seam|Open, source }
pub enum Surface { Plane, Cylinder, Cone, Sphere, Torus, Nurbs, Unresolved(&'static str) }
pub enum Curve3 { Line, Circle, Ellipse, Nurbs }
pub struct ModelInfo { unit: Option<FileUnit>, up: Option<Up>, report: ReadReport }
```

- Swept, revolved, parabolic and hyperbolic forms arrive as exact NURBS from the reader, so no separate kinds are needed at first. `Unresolved` is a real value, so a bad face cannot vanish quietly.
- No new `Shape` kinds. Lines, circles, arcs, ellipses and cubic Béziers (crates/drift-core/src/shape.rs:19-52) are enough.
- Each curve drawn carries an `Origin` (instance, face or edge, role: edge / outline / section). Merging in `Linework` keeps it. The view-updating work needs this.

## Drawing rules (exact models only)

1. **Edges** come from the edge curve. The 31° rule is not used. Seams are never drawn. Smooth joins are off by default.
2. **Outlines** solve normal · view = 0 on each surface type. Their ends are the exact roots of the same equation along the face's boundary edges. The tagged mesh only says which stretch between two roots lies on the face.
3. **Hidden or seen** can change only at exact crossings, cusps, outline contacts, or where a curve enters another solid. Each interval gets one vote against the mesh. A curve's own faces are judged by exact normals.
4. **Close votes** are settled by an exact ray test on plane, cylinder, cone, sphere and torus. Otherwise the majority wins and a note says so. This avoids calling the reader back for a finer mesh.
5. **Sections** use the mesh cut for loop order and exact face/plane curves for the shape.
6. **Fitted curves** (tori, hyperbolas, freeform) are cubic Béziers within 1e-4 mm, checked by sampling. The docs say so.

**Why not haecceity's own hidden-line view?** Three reasons from its 0.7.3 source: it refuses the whole drawing for one unresolved face or one undecidable stretch; it gives outlines and cuts as points; and its notes describe cutting curves only where projections cross or end, which would miss a curve entering an overlapping solid (reasoned, not tested). It is a strong independent oracle, so it stays in tests.

## True shapes hidden in splines

Some writers store circles and cylinders as rational splines: the AP214 as1 file has 28 such faces. haecceity recovers plane, cylinder, cone and sphere. Drift adds torus, and line/circle/ellipse for edges. Tolerance is the smaller of the file's stated uncertainty and 1e-6 of the feature's size. The original spline is kept and `was_spline` is set, so the report can say it.

## Units and up

- **Unit:** resolved per shape context by the reader and converted to mm. The dialog shows "Inches, from the file" and skips the size question. The menu stays, as an override for wrong files. No stated unit: ask as today.
- **Up:** STEP states none that can be relied on, so start Z up (`Turn::NONE`), as STL does (turn.rs:33-39). The existing click-a-face-to-make-it-front fixes the rest. glTF is Y up by its specification.

## Assemblies and names

- Mesh each part once, then place it for every instance. The dialog lists parts by name with counts and lets you leave parts out. Default: all shown.
- haecceity gives product names, but on each occurrence only an entity number. Instance names would need a lookup in its raw record API (slice 2).
- Mirrored or scaled placements, and files that point to other files, are named in the report. Tests cover each.

## Nothing dropped quietly

`ReadReport` lists each problem with kind, count, part name and entity number: unresolved faces, repairs, missing references, sheets without solids, tessellated-only shapes, PMI ignored. In the dialog: "Read 53 of 55 faces. 2 offset surfaces in 'Bracket' couldn't be read." The rest is drawn, and the edges of a missing face are still drawn. If a solid has a hole because of this, a note says hidden lines and hatch near it may be wrong. No solids at all is an error with the reason.

## Hostile and huge files

- **First limits, to be tuned at the gate:** 200 MB on desktop, 50 MB on the web, 100,000 placed faces, 2 million triangles (the existing `MAX_TRIANGLES`, mesh.rs:8). haecceity's own bounds sit behind these: assembly depth 64, 100,000 instances, 500,000 faces.
- Compressed STEP is unpacked with a byte cap.
- **Panics:** haecceity aims never to panic but keeps some `expect` calls. Desktop catches them. The web build aborts on panic (Cargo.toml, `web-release`), so there the worker is what protects the drawing.
- **Hangs:** the web can stop a worker. On desktop a thread can be abandoned, not killed. If fuzzing finds hangs or runaway memory, desktop reruns Drift's own signed binary in a reader mode as a child process. That needs no second program to sign.

## Web

- `apps/cad-worker` builds a second wasm, fetched on the first STEP file and passing back plain bytes. It keeps the page responsive and leaves the main download almost unchanged.
- The CI size check adds up every wasm in `dist`, so it needs one budget per file.
- Offline or blocked fetch: "Couldn't load the STEP reader", nothing else affected.

## Tests and their licences

| Set | Use | Commit? |
|---|---|---|
| Our own fixtures: block with bore, countersink, fillets, sphere, torus, loft, inch, metre, repeated and mirrored assembly, offset surface, void, plus an analytic/spline pair of one assembly | Every test run | Yes |
| NIST PMI parts | Accuracy, speed | Yes, 2-3 small ones with acknowledgement. NIST says no restrictions (search summary; page not opened) |
| cadmpeg fixtures (repo Apache-2.0), stepcode samples (BSD-3-Clause with portions of other status) | Odd cases | After checking each file |
| FreeCAD library, pythonocc samples | Local runs only | No, licence not confirmed |

The saved corpus has 156 files but fewer distinct parts (its 23 NIST files are 15). It has no offsets, voids or mesh-only solids, so our fixtures must supply those.

## formats
**Now**
- **STEP AP203, AP214, AP242** (.step, .stp, .p21, compressed .stpz): nearly every exact modeller writes it. Later within STEP: tolerances and notes (PMI), and AP242 XML. Mesh-only AP242 goes down the mesh path and is labelled as a mesh.
- **Clear messages for files Drift can't read** (.sldprt, .f3d, .ipt, .skp, .plasticity, .x_t, .sat, .iges, .jt, .ifc, .3dm, .fcstd): accept the drop and say what to export, usually STEP. Very small, and it helps the most people.

**Alongside, not exact**
- **glTF/GLB and 3MF:** meshes only. Worth it because they state their unit; glTF also states which way is up. The dialog says "mesh".

**Later, exact, same `Brep` type, one at a time**
- **Rhino 3DM:** next, for architecture, joinery and product design. Needs its own gate. Candidate reader: cadmpeg-codec-rhino (Apache-2.0, first released July 2026; its scores are self-reported and it has never been run here).
- **FreeCAD FCStd and OCCT BREP:** open and small. Reads the saved shapes and never recomputes them.
- **IGES 5.3:** only if asked. Loose faces need sewing into solids.
- **ACIS SAT/SAB:** only as solids inside DWG files, since acadrust already parses that data.
- **Parasolid x_t/x_b:** trial on demand. The open readers are young and the format is not openly documented.

**A separate project:** IFC. It carries building meaning and swept or boolean solids, and its exact form is uncommon.

**Not planned:** native SolidWorks and Fusion (undocumented; ask for STEP), JT, SketchUp .skp (no true curves; needs a proprietary library), Plasticity native, Onshape native (no local file exists).

## slices
[
 {
  "title": "0. Gate: prove the STEP reader (experiment, no merge)",
  "files": [
   "/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/h (never-compiled harness)",
   "/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/corpus",
   "/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/own/res.txt"
  ],
  "work": "Needs the owner's approval to build third-party crates, because the earlier attempt was denied. Copy the harness and corpus somewhere durable first; the scratchpad can be cleared. Run haecceity 0.7.3 with default features off, and step-io 0.4.0, native and wasm32. Add hand-made files for offset surfaces, voids, mirrored placements, external references, mesh-only solids and cyclic assemblies. Fuzz with truncated and mutated files. Post the numbers on the issue. NO-GO on any failed item means trying step-io plus our own trimming, which needs a new plan.",
  "doneWhen": [
   "Builds on Rust 1.92 and on wasm32-unknown-unknown; cargo-deny passes with today's allow list",
   "At least 95% of the 156 files read; every other file gives a named error",
   "Face and edge counts by kind match own/res.txt for every file read, or each difference is explained (including the known 12,704 against 12,710 faces)",
   "At least 99% of faces mesh, every refusal gives a reason, and closed solids report zero open edges in at least 95% of files",
   "as1-oc-214.stp: all 28 spline faces recovered as cylinders, radii 5 and 7.5 within 1e-6 mm",
   "No panic, no stack overflow on a 1 MB stack, and no run over 20 s in 100,000 mutated inputs",
   "Recorded: gzipped worker size (go if under 3 MB), peak memory, and read plus mesh time for the four largest files, native and wasm (go if under 5 s native)",
   "haecceity's hidden-line time and refusal rate on every corpus file recorded, to judge it as an oracle",
   "Go or no-go written on the issue with the numbers"
  ]
 },
 {
  "title": "1. Exact model types and 3D curves to drawing curves",
  "files": [
   "crates/drift-io/src/model/brep.rs (new)",
   "crates/drift-io/src/model/curves.rs (new)",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/mesh.rs",
   "crates/drift-io/src/model/solid_fixtures.rs (new, tests)",
   "crates/drift-io/src/dxf_import.rs (share bspline)",
   "crates/drift-app/src/app/model_ui.rs",
   "crates/drift-app/src/app/model_3d.rs"
  ],
  "work": "Add Model, Brep and ModelInfo. Make views take &Model. Carry face tags through welding, which drops triangles at mesh.rs:107. Transform the exact model along with the mesh. Project lines, circles, ellipses and NURBS exactly where possible; fit the rest with kurbo, checked by sampling. Replace bspline's unchecked fit for weighted and high-degree curves (dxf_import.rs:638-640). Build hand-made test solids: box, rod, tube, cone, sphere, torus, filleted box. No new dependency, no visible change. Can start before the gate.",
  "doneWhen": [
   "All existing tests in model/tests.rs pass unmodified and OBJ/STL linework is identical",
   "Test `circles_project_true`: circle to circle, ellipse or line at 1,000 random views, error under 1e-9 of size",
   "Test `fits_hold_tolerance`: every fitted curve within 1e-4 mm at 2,000 independent samples",
   "Test `turns_keep_surfaces`: all 24 quarter turns keep every surface kind and radius exactly",
   "Weighted DXF splines are no worse than before; the changed error is stated in the PR"
  ]
 },
 {
  "title": "2. The STEP reader crate",
  "files": [
   "crates/drift-cad/Cargo.toml",
   "crates/drift-cad/src/lib.rs",
   "crates/drift-cad/src/haecceity_adapter.rs",
   "crates/drift-cad/src/recognise.rs",
   "crates/drift-cad/src/report.rs",
   "crates/drift-cad/tests/step.rs",
   "crates/drift-cad/tests/hostile.rs",
   "crates/drift-cad/tests/fixtures/** with a LICENCES file",
   "crates/drift-cad/examples/step_info.rs",
   "Cargo.toml",
   "Cargo.lock",
   "THIRD-PARTY-NOTICES.txt",
   "deny.toml (only if needed)",
   ".github/tiers.txt",
   ".github/workflows/ci.yml (wasm clippy list)"
  ],
  "work": "Only after a go at the gate. One adapter file names haecceity, pinned to =0.7.3. Read units per context, parts, instances, names, uncertainty and tolerances. Recognise tori, and circles, lines and ellipses in edges. Classify each edge as sharp, smooth, seam or open, treating one surface split in two as a seam. Read face names and UUID attributes where present, as hints only. Enforce size limits and the unpack cap. Not yet reachable from the app.",
  "doneWhen": [
   "Test `as1_pair_agree`: analytic and spline versions of one assembly give the same counts: 28 cylinders, radii 5 and 7.5 within 1e-6 mm",
   "Test `inch_metre_mm_same_size`: three files of one part agree within 1e-9 of size",
   "Test `instances_share_geometry`: 100 copies hold one part's geometry; the mirrored case is right or reported",
   "Test `nothing_dropped`: for every fixture, faces read plus faces reported equals faces in the file",
   "Test `offset_surface_reported`: the rest of the part comes in, with kind, part name and entity number",
   "hostile.rs: truncated, mutated, cyclic and deeply nested files, and compressed bombs, all return an error or a report, with no panic on a 1 MB stack",
   "A grep test finds the word haecceity in Rust code only in the adapter",
   "notices.py --check and cargo-deny pass, and haecceity's NOTICE text is in THIRD-PARTY-NOTICES.txt",
   "drift-cad is listed as gated in tiers.txt"
  ]
 },
 {
  "title": "3. Exact edges and outlines of the five basic surfaces",
  "files": [
   "crates/drift-io/src/model/outline.rs (new)",
   "crates/drift-io/src/model/exact.rs (new)",
   "crates/drift-io/src/model/lines.rs",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/tests_exact.rs (new)"
  ],
  "work": "Outlines of cylinder, cone, sphere and torus, ended at exact roots on the boundary edges, split at torus cusps. Seams never split a curve. Give Linework a free-curve bucket, tolerances as fields (lines.rs:152, 211 are sized for meshes) and an Origin on every curve. Works on the hand-made solids of slice 1, so it needs no reader. Keep the outline functions usable on any Surface, so recovered mesh cylinders can call them.",
  "doneWhen": [
   "A rod of radius 50 seen from the side is 100 mm wide within 1e-9 (the 66-step STL gives 99.887)",
   "A sphere is one circle in every view (64 to 106 curves from the mesh today)",
   "A torus outline matches the offset-ellipse formula within 1e-4 mm, and has 4 cusps at R 50, r 20 isometric and none at r 10",
   "A rounded box shows each outline once, though it lies on a smooth edge",
   "Every returned curve has an Origin"
  ]
 },
 {
  "title": "4. Hidden lines on exact models (second go/no-go)",
  "files": [
   "crates/drift-io/src/model/hide.rs (new)",
   "crates/drift-io/src/model/project.rs (share the Front grids)",
   "crates/drift-io/src/model/exact.rs",
   "crates/drift-io/src/model/tests_exact.rs",
   "crates/drift-cad/tests/oracle.rs (new)"
  ],
  "work": "Exact breakpoints from drift_geom::intersect after an rstar box search, including where a curve enters another solid. One vote per interval, exact ray test for close votes. Check against two independent sources: analytic rays on random solids, and haecceity's own hidden-line view on real files. The prototype tested only disjoint solids, so concave edges, touching and overlapping parts are the risk here. If it fails: keep these curves, take hidden/seen from haecceity's rays for solids it accepts, and keep the mesh vote elsewhere.",
  "doneWhen": [
   "200 random scenes including concave edges, touching and overlapping solids: no wrong interval longer than 1e-4 of size, against analytic rays that skip tangent hits",
   "On the NIST and as1 files, visible length agrees with haecceity's view within 0.1% per view, or each difference is explained in the PR",
   "No view has more visible/hidden changes than the oracle by over 1%",
   "Release times in the PR for CTC-02, FTC-10 and the largest corpus file; go if a view of CTC-02 is under 1 s single-threaded",
   "A part with one unresolved face still draws, with a note"
  ]
 },
 {
  "title": "5. Exact sections and hatches",
  "files": [
   "crates/drift-io/src/model/section.rs (new)",
   "crates/drift-io/src/model/project.rs",
   "crates/drift-io/src/model/tests_exact.rs"
  ],
  "work": "Plane cuts of the five basic surfaces as exact conics, or fitted for torus and hyperbola. Ends come from exact edge roots. Mesh cut gives loop order only. Compare exact root counts with the mesh cut to catch grazing cuts.",
  "doneWhen": [
   "A slanted cut through a rod is one ellipse with semi-axes r and r/cos of the tilt, within 1e-9",
   "Sphere cut is 1 circle and torus cut through its axis is 2 (8 and 19 curves from the mesh today)",
   "Every loop closes on all fixtures and NIST parts, at 20 cut positions each",
   "Grazing cuts are right or give a note; never a missing hatch without one",
   "Hatched area is within 1e-4 of the exact area on the fixtures"
  ]
 },
 {
  "title": "6. STEP on the desktop: the first release",
  "files": [
   "crates/drift-app/Cargo.toml",
   "crates/drift-app/src/app/model_ui.rs",
   "crates/drift-app/src/app/model_3d.rs",
   "crates/drift-app/src/app/import_ui.rs",
   "crates/drift-io/src/model/mod.rs (EXTENSIONS)",
   "crates/drift-io/src/model/faces.rs",
   "crates/drift-io/src/model/solid.rs",
   "FEATURES.md",
   "docs/model-views-design.md",
   "THIRD-PARTY-NOTICES.txt"
  ],
  "work": "Accept .step, .stp, .p21 and .stpz while the experimental switch is on. Read on a thread with catch_unwind, a progress line and Cancel. Show the unit from the file, the parts list, the report and a Tangent edges option. Pick faces and shade from the exact model instead of guessing (faces.rs:38-155 stays for meshes). Freeform outlines come from the mesh for now, and a note says so. Correct the design note's claim that STEP needs a modelling kernel (docs/model-views-design.md:101).",
  "doneWhen": [
   "App test: a STEP file of an inch part opens with inches preset and labelled as from the file, and no size question",
   "App test: dimensioning an imported hole gives its true diameter within 1e-9",
   "App test: hiding a part removes its lines and its shading",
   "App test: a file with an unreadable face shows the count, part and kind before import",
   "The window stays responsive during reading; Cancel returns at once and the late result is ignored",
   "A panic in the reader gives an error message and leaves every open drawing untouched",
   "File pickers and search are unchanged when the switch is off",
   "Installer size growth per platform is in the PR",
   "FEATURES.md and the design note list what is still approximate"
  ]
 },
 {
  "title": "7. Freeform outlines and sections",
  "files": [
   "crates/drift-io/src/model/nurbs.rs (new)",
   "crates/drift-io/src/model/outline.rs",
   "crates/drift-io/src/model/section.rs",
   "crates/drift-io/src/model/tests_exact.rs"
  ],
  "work": "Trace outlines and cuts on NURBS faces with Newton steps, then fit. Find small closed loops by bounding the normals of each patch and splitting where the bound allows an outline but none was seen.",
  "doneWhen": [
   "Traced points satisfy normal · view under 1e-9 in unit terms",
   "A cylinder, sphere and torus written as NURBS (recognition off) match their exact outlines within 1e-4 mm",
   "No closed loop is missed on 20 test surfaces, checked by dense sampling",
   "The mesh-outline note from slice 6 is gone, except for faces that failed to trace, which are counted",
   "Files with 200 or more freeform faces: time per view in the PR"
  ]
 },
 {
  "title": "8. STEP in the browser",
  "files": [
   "apps/cad-worker/Cargo.toml (new)",
   "apps/cad-worker/src/main.rs (new)",
   "apps/web/index.html",
   "crates/drift-app/src/app/model_ui.rs",
   "crates/drift-platform/src/** (worker handle)",
   ".github/workflows/ci.yml (per-file size budgets)",
   "FEATURES.md"
  ],
  "work": "Second wasm in a Web Worker, fetched on first use. Check first that wasm-bindgen can start the worker with no unsafe in our code; if not, stop and ask. Send bytes in, get the model back as bytes, with lower limits than desktop. Cancel ends the worker.",
  "doneWhen": [
   "The main wasm grows by under 50 KB gzipped and stays under 8 MiB",
   "The worker file is under the budget agreed at the gate, and CI checks it separately",
   "Opening the page fetches no worker; opening a STEP file fetches it once",
   "The same file gives identical curves on desktop and web, or within 1e-9 with the reason stated",
   "A forced panic and a forced endless loop in the worker each give a message, and the drawing survives",
   "No unsafe code in the workspace"
  ]
 },
 {
  "title": "9. Clear messages, then glTF and 3MF meshes (independent, any time)",
  "files": [
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/gltf.rs (new)",
   "crates/drift-io/src/model/threemf.rs (new)",
   "crates/drift-io/src/model/turn.rs",
   "crates/drift-app/src/app/import_ui.rs",
   "crates/drift-app/src/app/model_ui.rs",
   "FEATURES.md"
  ],
  "work": "Two PRs. First, a message per known but unsupported file type naming the export to make; the wording for each program must be checked against its current menus. Second, glTF/GLB and 3MF through the mesh path with unit and up from the file, labelled as meshes. A zip reader is needed for 3MF and later for FCStd: choose it once and cap unpacked size. The second PR needs ModelInfo from slice 1.",
  "doneWhen": [
   "Test: every listed extension gives its own message and changes nothing",
   "A glTF box in metres and a 3MF box in millimetres come in the same size and the right way up with no question asked",
   "Zip bombs, external file links and truncated files are refused with a reason",
   "The dialog says the file is a mesh and round shapes are guessed"
  ]
 },
 {
  "title": "10. Rhino 3DM, then FreeCAD FCStd/BREP (later, each with its own gate)",
  "files": [
   "crates/drift-cad/src/rhino_adapter.rs",
   "crates/drift-cad/src/freecad_adapter.rs",
   "crates/drift-cad/tests/**",
   "Cargo.toml",
   "Cargo.lock"
  ],
  "work": "Repeat slice 0 for the chosen reader. Fill the same Brep type, so no drawing code changes. For 3DM: B-reps, extrusions, blocks, layers and units; SubD and meshes go through the mesh path and say so.",
  "doneWhen": [
   "The shared shape set gives the same face and edge counts, radii within 1e-6 mm and volume within 1e-6 as its STEP version",
   "No change in drift-io's drawing files",
   "Every unread object is counted in the report"
  ]
 }
]

## effectOnOtherWork
**Order across all five:** first slice 1 here (the types). Then slice 3 (outline maths) before the mesh cylinder work. Intersections can start once slice 1 lands. The view-update file format must wait until `Origin` is settled. Cavity shading can go any time. All five touch crates/drift-io/src/model, mostly project.rs, so don't run two of them on that file at once.

**(1) Intersection lines between unjoined parts: keep, with three changes**
- Tag every segment with the two faces it came from. For meshes these are the guessed faces.
- Return 3D curves grouped by face pair, not 2D segments, so an exact version can replace the shape later.
- For STEP, the mesh crossing gives only which faces meet and in what order. The curve is then solved on the two real surfaces, or traced and fitted. Add this as a follow-up after slice 5. Until then a STEP drawing with overlapping parts says its meeting lines are approximate.
- Not covered by this piece: the point where an edge disappears into another solid. Slice 4 finds that itself.

**(2) Smooth outlines and recovered cylinders for meshes: shrink and reorder**
- Keep recovering cylinders, but output them as `Surface::Cylinder` with their triangles tagged.
- Drop its own outline code for recovered cylinders and call slice 3's instead. Do it after slice 3.
- Keep smoothing for mesh spheres and freeform shapes as a mesh-only feature, never used for STEP.
- Don't try to rescue STEP files by recovering shapes from their mesh; the reader has the real surfaces.
- If it is already being built, finish cylinders only and leave the seam where slice 3's function plugs in.

**(3) Updating views in place: keep curve matching, but match richer things**

Do STEP ids give lasting identity? **No.**
- **Entity numbers (#123):** no. They are numbered afresh when a file is written, and haecceity's own docs say not to store them.
- **Face names:** a hint only. Present in 20 of 156 files, absent from all 120 FreeCAD-library and SolidWorks/Alibre files, repeated within a file, and shared between different parts.
- **UUID attributes in AP242:** the only real candidate. Present in 1 of 156 files (159 of its 163 faces, 474 edges). Use one as a strong hint, but check that the geometry agrees. I could not open the recommended-practice document, so what the id promises is unverified.
- **Face and edge ancestry:** reliable within one import. It says exactly which face or edge made each drawn curve. It says nothing about the next export.

I had no two exports of one changed part, so none of this was tested on a real re-export. Make that pair before building the matcher.

What to change:
- **Store per curve, once, in the file format:** view, role (edge / outline / section), part name and instance path, a shape signature (surface kinds beside it, radii, axis, position), and optional name or UUID. For OBJ/STL only role and position are filled in. Settle this before the format change ships, or the format changes twice.
- **Match in this order:** part, then 3D signature, then neighbours, then position on the view. Position alone stays as the mesh route.
- **Never guess between equals**, such as holes in a pattern. Say which dimensions could not be kept.
- **Keep the scope:** its first version can ship for OBJ/STL. Drop any design that treats a STEP id as the key.
- quiddity, haecceity's sister library, has a revision-matching design worth reading, not depending on.

**(4) Cavity shading: almost no change**
- Take per-corner normals and face ids as inputs, not facet normals. `Solid` already keeps corner normals (solid.rs:23-26), and STEP will supply exact ones.
- With STEP, use the face ids and edge kinds to tell a real crease from tessellation. Smooth joins should not be darkened.
- It shares solid.rs with slice 6. Land the shading first, or agree on `Solid::new`'s inputs.

## risks
[
 "The chosen reader has never been built or run by us. All haecceity claims here come from its source and its own documents. Slice 0 exists for this and is blocked until building third-party crates is approved.",
 "haecceity is about two months old, mostly one author, with 43 versions so far. Mitigation: exact pin, one adapter file, our own types and our own drawing code. If it is abandoned, we would maintain a fork under Apache-2.0.",
 "If haecceity fails, the fallback makes Drift write trimming and meshing itself, which is most of the effort.",
 "Hidden lines were prototyped only on disjoint solids with convex edges and bores. Concave edges, fillets, touching parts, overlapping parts and freeform faces are untested. Slice 4 is the second go/no-go.",
 "Speed of finding curve crossings on dense parts is unknown, and views are still drawn on the UI thread. Large assemblies may freeze the window at each change even though reading is in the background.",
 "Web: main download headroom is unmeasured but small (8.26 MiB gzipped before optimisation, against 8 MiB after). Other features may hit the limit regardless of STEP.",
 "Web: starting a worker without unsafe code in our crates, and memory use on 50 MB files, are unproven.",
 "On desktop a hung read cannot be killed, only abandoned. A child process using Drift's own binary is held in reserve.",
 "Recognising shapes in splines can be wrong in the other direction: a nearly round freeform face called a cylinder. Tight tolerance, the was_spline flag and the report limit this.",
 "Files with small gaps or missing faces give meshes that aren't closed, so hidden lines and hatches near the gap can be wrong. The note must say so.",
 "The corpus lacks offsets, voids and mesh-only solids, and has few assemblies. High pass rates on it overstate real coverage.",
 "Test file licences: the FreeCAD library and pythonocc samples are unconfirmed and must not be committed. NIST's no-restriction wording was seen only in a search summary.",
 "People may expect the drawing to stay tied to the model. Curves come in at true size but free, as today, until the view-updating work lands."
]

## ownerDecisions
[
 {
  "question": "May an agent download, build and run the third-party STEP crates (haecceity, step-io) in a throwaway folder? An earlier attempt was blocked by the auto mode check.",
  "recommendation": "Yes, for slice 0 only, in an isolated folder with no credentials. Without it the reader cannot be chosen on evidence, and only slices 1, 3 and 9 can proceed."
 },
 {
  "question": "If the trial passes, is it acceptable to depend on a two-month-old library that is mostly one person's work?",
  "recommendation": "Yes, pinned to one version and hidden behind Drift's own types. The mature alternative, OpenCascade, brings a large C++ library, a licence exception and no clean path to the web build."
 },
 {
  "question": "Should the web version read STEP through a separate download, fetched the first time someone opens a STEP file?",
  "recommendation": "Yes, aiming for under 3 MB. The main download is already close to its 8 MiB limit, and the separate worker also protects the open drawing if a file crashes the reader. Desktop ships first."
 },
 {
  "question": "Should smooth joins, such as where a fillet meets a flat face, be drawn?",
  "recommendation": "Off by default, with a thin-line option in the import dialog."
 },
 {
  "question": "What should happen when part of a file can't be read?",
  "recommendation": "Draw the rest, say exactly what is missing before the views are placed, and add a note about possible wrong hidden lines. Refuse only when nothing usable was read."
 },
 {
  "question": "Which exact format comes after STEP?",
  "recommendation": "Rhino 3DM, then FreeCAD. Keep IFC as its own project, and tell SolidWorks, Fusion and SketchUp users which file to export."
 },
 {
  "question": "Can the view-updating work wait to fix its file format until each curve's origin record is agreed?",
  "recommendation": "Yes. Settle the record with slice 1, so the .drift format changes once and serves both meshes and STEP."
 }
]