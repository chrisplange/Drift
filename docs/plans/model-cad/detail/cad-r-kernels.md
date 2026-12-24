
## key
kernels

## findings
## What was and was not run
- **Not done: building the third-party crates.** The compile step for haecceity, step-io, truck-stepio, vcad-kernel-step, stepmesh and cadmpeg-codec-step was denied by the auto mode check (reason shown: "Undermining Oversight"). I did not retry it another way. There are therefore no measured times, sizes, wasm results or per-file failures for any published crate. Everything about them below comes from reading released source, crates.io metadata, or the projects' own claims.
- **Measured:** a STEP reader I wrote as a throwaway (112 dense lines, no dependencies), native and wasm32, on 156 real files.
- The harness sources and corpus are ready, so the crate comparison can run once someone approves the build. The harness covers the six denied crates; cad-kernel is not wired up. The command is `cargo build --release -p h_hae` (then `h_sio`, `h_trk`, `h_vca`, `h_stm`, `h_cdm`) in `/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/h`. The harness code has never been compiled, so expect small fixes.

## Where Drift stands
- The pipeline takes only a triangle mesh: `views(mesh: &Mesh, …)` at `crates/drift-io/src/model/mod.rs:249`, calling `project::draw(&mesh, …)` at `mod.rs:273` and `project.rs:57`.
- Accepted types are `["obj","stl"]` (`mod.rs:34`). The app reads with `Mesh::read` at `crates/drift-app/src/app/model_ui.rs:350`.
- `docs/model-views-design.md:101` says "STEP needs a solid-modelling kernel". **For drawings that is too strong.** Import needs a reader plus exact projection, not booleans or fillets.
- `unsafe_code = "forbid"` (`Cargo.toml:35`) applies to Drift's own crates, not to dependencies. A Drift crate holding FFI or raw wasm start-up calls would break it.
- deny.toml allows Apache-2.0, MIT, Zlib and BSL. LGPL is not listed.
- Drift's `rust-version` is 1.92. Changes to drift-io or Cargo files are gated tier (`.github/tiers.txt:34,47-49`).

## The field has changed
Most credible pure-Rust options are under a year old. Dates and licences are from the crates.io API on 2026-12-24.

| Crate | Latest / first release | Licence | Fit (source read, not run) |
|---|---|---|---|
| [haecceity](https://crates.io/crates/haecceity) 0.7.3 | 2026-12-16 / 2026-10-27, 43 versions | Apache-2.0 | **Best fit.** A read-only exact B-rep, with hidden-line and section views |
| [step-io](https://crates.io/crates/step-io) 0.4.0 | 2026-11-26 / 2026-04-24 | MIT OR Apache-2.0 | Reader only. Two dependencies (logos, memchr), `unsafe_code = "deny"`, typed surfaces and curves, a drop report. README says "Experimental" |
| [cadmpeg-codec-step](https://crates.io/crates/cadmpeg-codec-step) 0.7.15 | 2026-12-24 / 2026-08-06 | Apache-2.0 | STEP into its own model, with loss reports, `unsafe_code = "forbid"`. Large. The family also reads IGES, Rhino .3dm, SLDPRT, IPT, CATPart and NX at varying levels |
| [cad-kernel](https://crates.io/crates/cad-kernel) 0.42.2 | 2026-12-22 / 2026-11-01, 58 versions | MIT OR Apache-2.0 | No dependencies. README: refuses assembly product structure |
| [vcad-kernel-step](https://crates.io/crates/vcad-kernel-step) 0.10.0 | 2026-09-10 | MIT | Skips unsupported faces, but reports them. Its notes describe curved edges cut into chords |
| [stepmesh](https://crates.io/crates/stepmesh) 0.2.0 | 2026-12-15 | MIT OR Apache-2.0 | Output is triangles only; `forbid(unsafe_code)`. Possible test oracle |
| [arris](https://github.com/arris-labs/arris) | last commit 2026-12-22 | MIT OR Apache-2.0 | Pure-Rust modelling kernel; more than import needs |
| [solidcore](https://crates.io/crates/solidcore) 1.0.1 | 2026-10-30 | Apache-2.0 | Port of NVIDIA SMLib; 448k lines. I did not check for a STEP reader |
| [truck-stepio](https://crates.io/crates/truck-stepio) 0.3.0 | 2024-09-20 | Apache-2.0 | See below |
| [ruststep](https://crates.io/crates/ruststep) 0.4.0 | 2024-09-20 | Apache-2.0 | Parser and tables only |
| [step-p21](https://crates.io/crates/step-p21) 0.1.1 | 2026-08-18 | Apache-2.0 | Parser and entity tables only |
| [foxtrot](https://github.com/Formlabs/foxtrot) | last commit 2021-08-13 | MIT/Apache | Outputs triangles; dormant; self-described experimental |
| BREP_kernel | current | "non-standard" | Rejected on licence |
| openbim-step | current | AGPL or commercial | Rejected: not on deny.toml's list |

### haecceity in detail (0.7.3 source)
- **Geometry kept:** `Surface` is Plane, Cylinder, Cone, Sphere, Torus, or Freeform (exact NURBS) (`src/geom.rs:181`). `Curve` is Line, Circle, Ellipse or NURBS (`geom.rs:736`). Each face and edge maps back to its STEP entity (`brep.rs:1430,1435`), which could help a later "update views".
- **Reading:** AP203/214/242 and assemblies with placements. It reports `unresolved_faces`, `input_repairs` and the file's stated uncertainty.
- **Views:** `project`, `project_section` and `section` are in `src/hlr.rs`. Edges come back as exact lines, conics or NURBS, with an origin face or edge.
- **Gap 1:** silhouettes and section outlines come back as **points only** (documented on `Projected::exact`). Drift would need to turn them into lines and circles, using the origin face's surface type.
- **Gap 2:** offset surfaces appear to resolve to nothing (`step.rs:824`), and the hidden-line view refuses a whole part that has any unresolved face. The mesh path or a "drew all but N faces" mode is needed as a fallback.
- **Gap 3:** hidden lines run single-threaded on wasm32 (`hlr.rs:928-935`).
- **Build shape:** with default features off, dependencies are step-io, flate2, i_overlay, libm and spade. The two `unsafe` uses I found are memory-mapping in the optional `manifest` feature. No rust-version is declared; edition is 2024.
- **wasm:** [its docs](https://github.com/pzfreo/quiddity/blob/main/docs/rust.md) say CI builds wasm32 on every change and a browser drawing editor uses it.
- **Its own accuracy claim:** within 10⁻³ mm on 99.92% of 87,522 parts, median read 12.6 ms ([accuracy page](https://github.com/pzfreo/quiddity/blob/main/docs/accuracy.md)). Not independently checked.
- **Risk:** the repository dates from 2026-10-06 and one author has about 3,170 of 3,800 commits. The API is likely to move.

### truck-stepio 0.3.0
- Released code drops any face it cannot convert, printing to stderr (`src/in/mod.rs:2716-2749`), so a part can lose faces silently.
- `SurfaceAny` has no offset surface. I found no unit handling and no assembly entities in `src/in/mod.rs`.
- Master is active and gained "Report STEP shell conversion failures" on 2026-12-24, unreleased.
- It does not fit as released.

### OpenCascade
- **Licence:** LGPL-2.1 plus the [OCCT exception](https://spdx.org/licenses/OCCT-exception-1.0.html), which covers header material. LGPL-2.1 section 3 lets a copy be used under GPL v2 or later, so I read it as compatible with GPL-3.0-or-later (my reading, not legal advice). deny.toml would need an exception, and notices and source duties apply.
- [opencascade-rs](https://github.com/bschwind/opencascade-rs) (0.3.0, 2026-08-24; bundles OCCT 7.8.1): needs CMake and a C++ compiler on every platform. Another project puts the first build at about 10 minutes. The `occt-sys` crate download is 14 MB. README: "major work in progress".
- [cadrum](https://github.com/lzpel/cadrum) 0.9.3 (2026-12-04, MIT over LGPL OCCT 8.0.2): downloads prebuilt binaries for Linux, Windows, macOS and wasm32. The wasm build needs a Docker toolchain and an `unsafe` start-up call in the application, which collides with `forbid`. Build-time binary downloads also add supply-chain exposure.
- [occt-wasm](https://crates.io/crates/occt-wasm) 8.7.0: OCCT as a sandboxed wasm module run by wasmtime. 4.7 MB compressed and 21-22 MB unpacked, with "a few seconds" to compile at first use (its README). Native only; browsers use a separate npm package. It has exact surface data and hidden lines.

### A separate helper process
- [tridi-step](https://crates.io/crates/tridi-step) shows the pattern: OCCT in a process that can be killed on a hang or crash. It is Linux only and returns triangles.
- For Drift it would keep C++ out of the main binary, but adds a second signed and notarised executable on three platforms, an exchange format, and updater work.
- **It cannot exist in the browser.** Web would need another engine (a Web Worker loading about 21 MB of OCCT wasm) or no STEP. That means two engines giving different linework for one file. Not worth it as the main route.

## Measured: a reader of our own
**Corpus: 156 files, all freely available on GitHub**
- 23 NIST files (15 distinct parts, up to 4.8 MB).
- 5 AP214 files from [stepcode](https://github.com/stepcode/stepcode).
- 60 small SolidWorks and Alibre exports from [cadmpeg](https://github.com/cadmpeg/cadmpeg).
- 60 random picks from the [FreeCAD library](https://github.com/FreeCAD/FreeCAD-library).
- 8 awkward cases.

**Surfaces in the corpus:** PLANE 6,594; CYLINDER 4,620; CONE 1,012; B-spline about 610; TORUS 324; SPHERE 246; EXTRUSION 231 (one file); REVOLUTION 208 (three files). No offset surfaces, parabolas, hyperbolas, `BREP_WITH_VOIDS` or tessellated solids, so those are untested.

**Result**
- 155 of 156 files read with no unknown entity. The other, `s1-c5-214.stp`, holds only an assembly that points at external files.
- 12,704 faces and 31,802 edges. Every edge in every closed shell is used once each way.
- 180,320 checks that an edge's end lies on its curve and on its two faces; none was over 0.02 mm (worst 3.7 µm among the NIST, AP214 and awkward files). Points on B-spline, revolved and curved-extrusion faces were not checked.
- Inch files (25.4) and degree or radian angles were resolved per representation.
- Two errors in my first version show where the traps are: ignoring `FACE_BOUND` orientation left hundreds of edges unpaired, and I had missed `FACE_BASED_SURFACE_MODEL`.

**Speed and size**

| | Result |
|---|---|
| Native, whole read | median 0.3 ms; slowest 157 ms (6.4 MB file) |
| wasm32 in Node, size-optimised | 250-480 ms on four of the largest files |
| wasm32 size | 147 KB, 66 KB gzipped |
| Native executable, stripped, Rust runtime included | 465 KB |

**What it does not do:** apply assembly placements (28 files use `NEXT_ASSEMBLY_USAGE_OCCURRENCE`), build trims in surface parameters, evaluate freeform surfaces, find silhouettes, or guard fully against hostile input.

**Conclusion:** parsing and typed geometry are the small part. The large part is trimming, ray and surface intersection, silhouettes and visibility, which is what haecceity already has.

Files kept: `/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/own/own.rs`, `/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/own/res.txt`, `/tmp/claude-0/s/652631642902/scratchpad/exp/cad-kernels/corpus/`.

## recommendation
Use haecceity as the STEP reader and exact-geometry engine, conditional on a build-and-run gate that I could not perform. Do not link OpenCascade, and do not build a helper process. Native and web should share one pure-Rust path.

1. **Gate first (about one session, needs approval to build third-party crates).** Compile the harness and run haecceity, step-io and cadmpeg-codec-step on the saved corpus, native and wasm32. Pass if:
   - it builds on Rust 1.92 and on wasm32 with default features off, and cargo-deny is clean;
   - at least 95% of the corpus reads, with every failure being a named refusal and no panics;
   - face counts match `own/res.txt`;
   - the added gzipped wasm size is acceptable to the owner;
   - hidden-line time on NIST CTC-02 and FTC-10 is usable single-threaded.
   Add files with offset surfaces, voids, mirrored placements and external references, which the corpus lacks.

2. **Put Drift's own type in between.** Define a small exact `Brep` in `crates/drift-io/src/model/`: faces with plane, cylinder, cone, sphere, torus or NURBS surfaces; edges with line, circle, ellipse or NURBS curves; loops, solids, placements, names, source entity ids and import notes. Only one adapter file may name haecceity. Pin it with `=0.7.3`. This matters because the crate is two months old and largely one person's work.

3. **Keep both inputs.** Turn `views(&Mesh, …)` into a choice of mesh or B-rep. OBJ and STL stay on the current path. A tessellation of the B-rep can feed the existing shaded picture and face picking.

4. **Own the drawing quality.** Convert silhouettes and section outlines, which haecceity returns as points, into true lines, circles and ellipses, using the origin face's surface type. Plan this as its own work item. Say plainly in the dialog when faces were left out, and fall back to the mesh path rather than refusing a whole part.

5. **Fallbacks, in order, if the gate fails:** step-io for parsing with Drift's own projection; then a reader of our own. The prototype shows reading alone is modest work, but either fallback makes Drift write trimming, intersection and visibility itself, which is most of the effort.

6. **Other CAD formats:** look at the cadmpeg family (IGES, Rhino .3dm and native CAD files) as a later, separately gated option behind the same `Brep` type. Offer STEP alone first.

Do not use truck-stepio 0.3.0, because it drops unsupported faces with only a stderr message. Reconsider occt-wasm only as a native test oracle outside the shipped product.

## unverified
[
 "No third-party crate was compiled or run (the build was denied by the auto mode check), so native and wasm builds, speed, size, failures and Rust 1.92 compatibility are all unmeasured for haecceity, step-io, cadmpeg, truck, vcad and stepmesh",
 "haecceity's accuracy (87,522 parts), 12.6 ms median read and wasm CI are its own published claims",
 "haecceity not resolving offset surfaces was inferred from one source line (step.rs:824), not from a test",
 "Added size of haecceity or step-io in Drift's web build is unknown; step-io's generated code is large (238k lines), so check this first",
 "OpenCascade build time, binary size and wasm size are the bindings' README figures; nothing was built here",
 "GPL-3.0-or-later compatibility of LGPL-2.1 plus the OCCT exception is my reading of the licence, not legal advice",
 "The OCCT 8.0 licence text was not checked at source; the exception text read was the one shipped with 7.8.1",
 "NIST files came from copies in GitHub repositories because nist.gov was blocked; they were not compared with the originals",
 "My prototype did not check points on B-spline, revolved or curved-extrusion faces, and did not apply assembly placements",
 "The corpus has no offset surfaces, voids, parabolas, hyperbolas or tessellated solids, and few assemblies, so coverage of those is unknown",
 "My reader found 12,704 faces against 12,710 ADVANCED_FACE matches in a text count; the six-face difference was not investigated",
 "docs.rs, nist.gov and steptools.com were blocked, and the GitHub API was unavailable, so stars, open issues and archive status were not checked",
 "cadmpeg's support levels for other CAD formats are self-assessed and were not tested",
 "Whether solidcore has a STEP reader was not checked, and cad-kernel was judged from its README and a brief look at its source"
]