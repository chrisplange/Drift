
## verdict
sound-with-changes

## problems
[
 {
  "severity": "blocking",
  "problem": "The design says units are \"resolved per shape context by the reader\". They are not. haecceity scales the whole file by the first unit context it finds, so an assembly holding both inch and mm parts comes in with some parts 25.4 times wrong and no error. The gate cannot catch this.",
  "evidence": "Read in source (static.crates.io crates, not run). haecceity 0.7.3 src/step.rs:2359-2363 builds one reader for the file from `unit_scales(&scene.units())`. step-io 0.4.0 src/scene/units.rs:41-48 says it \"Picks the first unit context found\", and find_unit_context (:129-138) returns the first one. haecceity step.rs:2285-2289 also falls back to 1.0 (mm) and radians when no unit resolves. `PartDefinition.declared_length_unit` is resolved per part, but brep.rs calls it \"metadata only\". I scanned all 156 corpus files: every one has exactly one length unit, so the gate would pass. Slice 2's `inch_metre_mm_same_size` uses three single-unit files and would pass too.",
  "change": "Correct the architecture text. In slice 0, add a hand-made assembly with one inch part and one mm part under a third-unit assembly, and also one with mixed degrees and radians and one with no unit. In slice 2, compare each part's `declared_length_unit` with the file scale. Either rescale that part and its placements correctly, or refuse with \"this file mixes units\". Done when: `mixed_units_right_or_refused` and `no_unit_asks` pass; a silent size is a failure. Try to get the fix made upstream. Also define `unit_mm` as a correction factor for STEP, since the geometry already arrives in mm."
 },
 {
  "severity": "blocking",
  "problem": "\"Nothing dropped quietly: the rest is drawn\" and owner decision 5 cannot be met with haecceity as it is. One bad or unknown shape entity makes it refuse the whole file. Offset surfaces are a special case that does survive, and they are the only partial-read case the design tests, so its tests would hide the gap.",
  "evidence": "haecceity src/step.rs: `refuse_dropped_shapes` (called from Parsed::new, body about :3560-3697) returns `StepError::Incomplete` if any entity reachable from a shape is missing, malformed or of a type step-io does not model. Whole-file errors also come from a closed edge whose curve does not resolve (about :1369-1390), a face with no readable bounds (:2575) and an empty loop (:2665). Only an unresolvable surface is kept, as `Surface::Other{\"UNRESOLVED\"}`, and `SurfaceKind::Offset(_) => Ok(None)` leads there. The gate accepts \"every other file gives a named error\", so a total refusal counts as a pass.",
  "change": "Add gate files with one good part plus, in a second part: a dangling reference, an unknown surface type, an unresolvable closed edge, and a face without bounds. Record whether each is partial or refused. Then choose one: (a) upstream or carry a patch that reads part by part, budgeted as its own slice; or (b) tell the owner that such files are refused whole with the entity named, and reword the \"nothing dropped\" section and decision 5. Slice 2 needs a test for each kind, not only `offset_surface_reported`."
 },
 {
  "severity": "important",
  "problem": "\"Leaves the main download almost unchanged\" is wrong, and slice 8's \"main wasm grows by under 50 KB\" measures too late. The exact drawing code of slices 1, 3, 4, 5 and 7 (types, fitter, outlines, hiding, sections, NURBS tracing) is placed in drift-io, which is part of the main web wasm. The separate worker holds only the reader.",
  "evidence": "The slices' file lists put brep.rs, curves.rs, outline.rs, hide.rs, section.rs and nurbs.rs in crates/drift-io/src/model/. ci.yml:46-50 shows drift-io and drift-app are built for wasm, and model_ui.rs calls `model::views` directly. By the design's own measurement the app is already 8.26 MiB gzipped before optimisation, against an 8 MiB limit. All that growth would be in the slice 8 baseline.",
  "change": "Put the exact drawing code behind a drift-io feature that drift-web leaves off. Have the web worker do both reading and drawing, and return a finished ViewSet plus the shaded mesh and face ids. Measure the main wasm against today's main (ae3e0a5) and report the change in every slice that touches drift-io, not only slice 8."
 },
 {
  "severity": "important",
  "problem": "The web size check that the plan relies on does not run. Slice 8's \"stays under 8 MiB\" and \"CI checks it separately\" would pass on a broken or oversized build.",
  "evidence": ".github/workflows/ci.yml:188-194: the Web build job is `if: false`, \"Paused 2026-10-28\". Only wasm clippy runs. .github/workflows/website.yml builds and deploys the web app with no size check, and on pull requests it triggers only for website/, docs/guide/ and its own file, so a change to apps/cad-worker or crates/ would first be built on main.",
  "change": "Make re-enabling the web job, or an equivalent that runs when apps/web, apps/cad-worker, drift-io or drift-app change, an explicit prerequisite of slice 8, with the owner's agreement. Add per-file budgets to website.yml before it deploys. Get a real post-wasm-opt size of today's build during slice 0, since the 8 MiB headroom is unknown."
 },
 {
  "severity": "important",
  "problem": "The first desktop release can freeze the window while drawing, and its tests would not notice. Slice 6 covers only \"during reading\". Slice 4's gate allows up to 1 s for a single view.",
  "evidence": "crates/drift-app/src/app/model_ui.rs:86-93 runs `model::views` for all chosen sides on the UI thread whenever an option changes. Four sides are the default (crates/drift-io/src/model/mod.rs, Options::new), so 1 s a view is about 4 s frozen per click, including \"make front\" and hiding a part. The earlier strand measured 1.5 to 27 ms per fitted curve with its check, and counted 565 tori in one public assembly. The view-drawing code is one call that returns only when finished, so Cancel cannot reach it.",
  "change": "Put exact view drawing on the background worker in slice 6, or in a small slice before it, with cancel on option change and the old preview left up meanwhile. Done when: with a view artificially slowed to 5 s, the dialog still repaints, options can change, and a late result is ignored. State the slice 4 budget for a full default set as well as for one view."
 },
 {
  "severity": "important",
  "problem": "Hiding rule 3, \"a curve's own faces are judged by exact normals\", is wrong for faces that can hide themselves at a distance: tori, fillets, elbows and freeform faces. A builder following it would skip all own facets and draw hidden outlines as visible. The research said to skip only nearby own facets, and the design lost that.",
  "evidence": "Measured on a full torus, R 50 r 20, isometric: of 3,674 sampled outline points that pass the local fold test, 146 are hidden by the same torus further along the ray (more than 1 mm² inside its implicit equation). At 70° from the axis it is 731 of 3,462. Example hidden point: (-7.94, 30.16, -6.78). The strand's rule 2 reads: \"Skipping every own facet is right only for a convex quadric's outline.\"",
  "change": "State the full rule in the design: local normals decide only the immediate neighbourhood; own facets further than the stated distance from the point still count; the exact ray test also includes the own face, excluding only its root at the start point. Add tests to slice 4: torus at 55° and 70°, a 270° elbow, and a rounded groove, each against an independent ray check that includes the own face."
 },
 {
  "severity": "important",
  "problem": "The list of places where hidden can become visible is incomplete, and it gives no rule for surfaces in contact. Section views lack the cut plane itself. Touching parts leave a whole interval ambiguous, so \"one vote\" is rounding noise.",
  "evidence": "Rule 3 lists crossings, cusps, outline contacts and entering another solid \"only\". Today's section code removes material in front of the plane and lets the cut region hide things (crates/drift-io/src/model/project.rs:55-61 and :95-99). No slice moves that to exact curves: slice 5 covers only cut outlines and hatches. A block standing on a plate has its bottom edges lying in the plate's face, and a pin in an equal bore has two coincident cylinders; the exact ray then starts on the other surface. Assemblies always contain these, yet slice 4 only names touching solids as a risk.",
  "change": "Add to rule 3: exact points where a curve meets the cut plane, clipping to the kept side, dropping blockers in front of the plane, and crossings with the exact cut outline. Give this to slice 5 with section-view tests, including a curve crossing the plane. Add a contact rule: surfaces coincident within tolerance do not hide the curve lying on them unless solid material continues towards the viewer. Test a block on a plate, a pin in an equal bore, two flush blocks, and identical overlapping parts."
 },
 {
  "severity": "important",
  "problem": "`Origin` will not reach the drawing as planned. The design says every drawn curve carries one, and also that \"everything after ViewSet stays\". It also treats the origin as one item, but merging joins several.",
  "evidence": "`Placed.shapes` is `Vec<(Shape, Ink)>` in crates/drift-io/src/model/mod.rs. `add_to_document` turns each into a `DxfEntity` with no origin field and returns only a report, view ids and a scale. The import then drops duplicate curves and trims, drops or splits overlapping lines (crates/drift-io/src/dxf_import.rs `add_to_document`, `overlaps_trimmed`). Linework stores spans per line without a source (lines.rs `OnLine`). In a front view of a plain box each line is a near edge and a far edge together.",
  "change": "Say that ViewSet, Placed and the document hand-off do change. Carry a list of origins per output curve, with the drawn one marked, and return a map from document curve id to origins that survives dedupe, trimming and splitting. Put this in slice 3 or its own slice. Replace \"every returned curve has an Origin\" with a test that, after `add_to_document`, a box and two flush parts give the correct full set of faces and edges for each document curve."
 },
 {
  "severity": "important",
  "problem": "The fallback is not independent. If haecceity fails on parsing, unknown entities, wasm size or unit handling, step-io is likely to fail the same way, so the gate's comparison of the two adds less safety than it seems.",
  "evidence": "haecceity 0.7.3 Cargo.toml has a required dependency on step-io 0.4.0. src/step.rs `Parsed::new` calls `step_io::read` and `step_io::parser::stream`. The unit and dropped-entity behaviour above comes from step-io.",
  "change": "Say this in the design. In slice 0, add a third reader that does not use step-io: cadmpeg-codec-step, for which an untested harness folder already exists (cad-kernels/h/cdm). Split the no-go into \"parser failed\" (go to cadmpeg or our own 112-line prototype, which read 155 of 156 files) and \"geometry failed\" (step-io or our own reader, plus our own trimming)."
 },
 {
  "severity": "important",
  "problem": "\"Mesh-only AP242 goes down the mesh path\" has no slice and no reader behind it. These files will be refused.",
  "evidence": "A search of haecceity 0.7.3 src finds tessellated entities only in PMI, schema and manifest code. The geometry reader refuses a file without faces: `NO_FACES = \"no solid or shell with faces\"` (src/step.rs, build/no_faces). Slice 2's work list has no tessellated reader, and the corpus has none of these files to expose it.",
  "change": "Either move it to \"later\" and give a clear message (\"this STEP file holds only a mesh; export STL or a STEP with solids\"), with a test, or add a separately sized slice that reads tessellated shapes from the raw records."
 },
 {
  "severity": "important",
  "problem": "`catch_unwind` on a thread does not deliver \"a panic leaves every open drawing untouched\" in all cases. Stack overflow and running out of memory end the whole desktop app. A bare catch would also make Drift report a crash at its next start.",
  "evidence": "catch_unwind catches only unwinding panics. crates/drift-platform/src/crash.rs: the hook writes `crash-note.txt` unless the thread-local `CATCHING` is set, and only `crash::catch` sets it. A new thread starts with it false, even if its parent was inside `catch`. The size limits allow a 200 MB file, and haecceity keeps the typed model and a packed copy of the records together while reading (src/step.rs `Parsed`). Peak memory is unmeasured.",
  "change": "Specify `drift_platform::crash::catch` (or the existing `reading`, import_ui.rs) called inside the worker thread, plus an explicit stack size. Test that no crash note is written. At the gate, record memory as a multiple of file size and set the desktop limit from it. Decide on the child process at the gate, not after release: a file that aborts the process or needs over an agreed memory limit means the child process goes into slice 6."
 },
 {
  "severity": "minor",
  "problem": "Several \"done when\" items can pass on weak work, because averages hide bad files and differences may simply be \"explained\".",
  "evidence": "95% of 156 files allows 7 failures. 120 of the 156 are small FreeCAD-library and SolidWorks/Alibre files, so every larger real assembly could fail and still pass. \"At least 99% of faces mesh\" allows about 127 missing faces, and one missing face spoils that part's hidden lines. haecceity's `open_edges` documentation says a zero count does not promise consistent orientation or no self-crossing. Slice 4 allows any mismatch if \"explained in the PR\".",
  "change": "Set the gate per group: all NIST and AP214 files except the one holding only external references, plus at least three real multi-part assemblies of 10 MB or more. Require the share of files with every face meshed, not only the share of faces. Add volume from the mesh against haecceity's exact volume, which catches flipped or folded faces. Cap unexplained differences and require each explained one to become a saved test."
 },
 {
  "severity": "minor",
  "problem": "Slice 1's exactness test conflicts with the tolerances it would reuse, which are only fixed in slice 3. The fixed 1e-4 mm fit is also not scaled to model size.",
  "evidence": "crates/drift-io/src/model/lines.rs `Ellipse::of` turns any ellipse thinner than 1/1000 into a line and any within 1e-5 of round into a circle. That is far above 1e-9 of size, and among 1,000 random views about one falls in the thin range, so the test is unreliable. lines.rs is listed only under slice 3. The research proposed 1e-4 mm or 1e-6 of size, and the design kept only 1e-4 mm. The document import also joins ends within 1e-6 of the drawing's size (tolerance.rs), so exactness checked on a ViewSet is not exactness in the drawing.",
  "change": "Move the `Ellipse::of` tolerance change into slice 1. Use fixed seeds plus explicit near-edge-on and near-square-on views. State the fit tolerance as the larger of 1e-4 mm and an agreed share of size, tested on a 1 mm part and a 100 m one. In slice 6 also check a rod's width and an arc's radius in the document, against the real join tolerance, not only a full circle's diameter."
 }
]

## confirmed
[
 "Repo: `views` takes only `&Mesh` (crates/drift-io/src/model/mod.rs:249); accepted types are obj and stl (:34); MAX_TRIANGLES is 2,000,000 (mesh.rs:8); welding drops degenerate triangles, so face tags must be filtered there; `bspline` is private and fits weighted or higher-degree spans without an error check.",
 "Repo: the web size check adds up every wasm in dist, as the design says, although that job is currently switched off. `web-release` aborts on panic. `unsafe_code` is forbidden for workspace crates.",
 "Repo: drift-io and all Cargo files are gated. A new drift-cad crate would fall to the auto tier (apart from its Cargo.toml) unless tiers.txt lists it, so that item in slice 2 is needed.",
 "haecceity 0.7.3 (crates.io): Apache-2.0, created 2026-10-27, 43 versions, latest 2026-12-16. With default features off its dependencies are step-io, flate2, i_overlay, libm and spade. The only `unsafe` found in its own source is memory mapping in the `manifest` feature.",
 "Licences and Rust versions of the dependencies I checked on crates.io fit today's allow list and Rust 1.92 where stated: i_overlay needs 1.88, step-io 1.85, logos 1.80. spade, i_tree, i_key_sort and robust state none. A build is still needed to prove it.",
 "haecceity source supports these claims: hidden-line output refuses the drawing if any face or edge is unresolved; silhouettes and section outlines are points only; recovery covers plane, cylinder, cone and sphere but not torus; parabola and hyperbola edges are handled exactly; meshes share edge points between faces and give UVs and refusal reasons; limits are depth 64, 100,000 instances and 500,000 faces.",
 "haecceity's documentation says its indices are not lasting identifiers, which supports \"STEP ids do not give identity\".",
 "haecceity flattens geometry on a whole read, but `StepFile::part` plus `PartDefinition.placements` gives each part once in its own coordinates, so the instance design is workable.",
 "The saved corpus has 156 STEP files, and the never-compiled harness folder exists for haecceity, step-io, cadmpeg and others.",
 "Not checked: no third-party crate was built or run (the earlier build was denied and I did not retry it), so speed, size, wasm behaviour and accuracy remain unproven. I also did not check the NIST licence wording, the 3DM reader claims or whether the worker can start without unsafe code."
]