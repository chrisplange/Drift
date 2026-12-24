
## key
formats

## findings
Key: cad-formats. Repo read at origin/main ae3e0a5. All experiment and download folders have been deleted.

## 1. Short answer

| Rank | Format | Decision |
|---|---|---|
| 1 | STEP AP203 / AP214 / AP242 (.step .stp .p21, zipped .stpz) | Build first. Nearly every exact modeller writes it. |
| 2 | Rhino 3DM | Second exact format. Open, and covers architecture, joinery and product design. |
| 3 | FreeCAD FCStd + OCCT .brep/.brp | Third. Open, small, one shared B-rep reader. |
| 4 | glTF/GLB and 3MF (mesh) | Cheap side task, independent of the B-rep work. Good for units and SketchUp, but NOT exact geometry. |
| 5 | IGES 5.3 | Legacy. Add when asked, once the B-rep model exists. |
| 6 | Parasolid x_t / x_b | Valuable, but the open readers are young. Trial after STEP. |
| 7 | IFC | Architects will ask, but it is a separate project (building semantics, swept and boolean solids). Not part of "STEP import". |
| 8 | ACIS SAT/SAB | Only through DWG solids or on demand. |
| 9 | Native SolidWorks / Fusion | Not now: "export STEP". Reconsider if the reader chosen for STEP also proves good at these. |
| 10 | JT, SketchUp .skp, Onshape native, .plasticity | No. Show a message naming the export to use. |

## 2. Comparison

"Checked" = I read the source. "Search" = a search summary of the vendor page only (many vendor hosts are blocked here). "Reasoned" = my knowledge, not checked. Effort assumes an exact B-rep model already exists in Drift, except for STEP, which pays for it.

| Format | Geometry | Open? Legal reading | Who writes it | Units / up / names / assembly / colour / PMI | Effort |
|---|---|---|---|---|---|
| STEP | Exact: analytic + NURBS, trimmed solids and sheets. AP242 may also carry tessellation | ISO 10303, free to implement; the text is paid (reasoned) | SolidWorks (search), Fusion including personal use (search), Onshape (search), Rhino (search), Plasticity Indie/Studio (search), Shapr3D paid plans only (search), FreeCAD (checked) | Units stated per shape context. No reliable up axis. Product names, instance tree. Colour in 214/242, unreliable in 203. PMI in 242 only | L (first) |
| 3DM | Exact NURBS B-rep, extrusions; also SubD and meshes | Permissive openNURBS source is the de facto spec. No prose spec (search: Library of Congress) | Rhino; Onshape exports it (search) | Units in file, layers, block instances, colour. Z up (reasoned). Some annotation | M |
| FCStd / BREP | Exact, OCCT shapes | Open. FCStd is a zip with Document.xml and .brp files; OCCT documents BREP | FreeCAD, CadQuery and other OCCT tools | FCStd: mm (reasoned), labels, placements, colour in GuiDocument.xml. Bare BREP: no names, colour or unit | S–M |
| IGES | Exact surfaces, often loose trimmed faces rather than a solid | Open, frozen at 5.3 | Older CAD, Rhino, Onshape; Plasticity Studio; not Fusion personal (search) | Units in header. Weak names and assembly | M, plus sewing |
| x_t / x_b | Exact, usually cleanest from Parasolid apps | Proprietary. Old XT reference circulates; IANA calls the text PDF "on request" and the binary unpublished (search) | SolidWorks, Onshape, Plasticity, Shapr3D (search) | Metres internally (cadmpeg docs). Assembly possible; names and colour as attributes | M–L |
| SAT / SAB | Exact | v7.0 (c. 2001) was public, later ones are not (search) | Fusion paid, Plasticity Studio, SolidWorks; inside DWG 3DSOLID | Scale in header. Little else | M |
| IFC | Mixed: extrusions, profiles, booleans, facets. IfcAdvancedBrep is exact but uncommon | Open standard and docs | Revit, Archicad, SketchUp Pro | Units and Z up (reasoned), rich names and storeys, instances | XL |
| JT | Facets, optionally exact XT B-rep | ISO 14306 (paid). Siemens' reference is viewable; toolkit is fee-based (search) | NX, Teamcenter, automotive | Has all of these | XL |
| 3MF | Mesh | Open, consortium spec | Slicers, Fusion, SolidWorks, Shapr3D | Unit attribute, default millimetre; build Z up; names and components; colour extension | S |
| glTF | Mesh | Open, Khronos | Blender, SketchUp Pro, Onshape | Metres, +Y up, node tree, materials | S |
| Native SolidWorks | Exact (Parasolid inside) | Undocumented | Very common in product design | All, but undocumented | Very high |
| Native Fusion | Exact (ShapeManager inside) | Undocumented | Common with makers | All, but undocumented | Very high |
| Onshape | No local model file. Use its exports | n/a | n/a | n/a | n/a |
| SketchUp .skp | Polygon faces. Arcs are segmented (reasoned) | Trimble C SDK behind an application and its own terms (search). Proprietary C library: likely not GPL-compatible and no wasm (reasoned) | Joinery, architecture | n/a | Not feasible cleanly |
| .plasticity | Exact, presumed Parasolid (unverified) | Undocumented | Plasticity | n/a | Skip; its STEP and x_t export cover it |

Primary sources read:
- glTF: right-handed, +Y up, metres: https://github.com/KhronosGroup/glTF/blob/main/specification/2.0/Specification.adoc
- 3MF: `unit` default `millimeter`, right-handed: https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md
- OCCT BREP spec. Note there is ASCII (`CASCADE Topology V1/V2/V3`) and a separate binary format: https://github.com/Open-Cascade-SAS/OCCT/blob/master/dox/specification/brep_format.md
- FCStd is a plain zip: https://github.com/FreeCAD/FreeCAD-documentation/blob/main/wiki/File_Format_FCStd.md ; FreeCAD's .step/.stpz import and export: https://github.com/FreeCAD/FreeCAD-documentation/blob/main/wiki/Import_Export.md
- openNURBS: https://github.com/mcneel/opennurbs
- IfcAdvancedBrep is adapted from STEP part 514 (added in IFC4): https://github.com/buildingSMART/IFC4.3.x-development/blob/master/docs/schemas/resource/IfcGeometricModelResource/Entities/IfcAdvancedBrep.md

Vendor pages seen only through search:
- Onshape https://cad.onshape.com/help/Content/File/supported_file_formats.htm
- Fusion https://www.autodesk.com/products/fusion-360/blog/changes-to-fusion-360-for-personal-use/ and https://help.autodesk.com/cloudhelp/ENU/Fusion-Designs/files/TPD-SUPPORTED-FILE-FORMATS.htm
- Plasticity https://doc.plasticity.xyz/plasticity-essentials/import-export
- Shapr3D https://shapr3d.com/pricing (free plan: STL and 3MF only)
- Rhino STEP https://docs.mcneel.com/rhino/8/help/en-us/fileio/step_stp_import_export.htm (AP242 "only cosmetically different" from 214: https://discourse.mcneel.com/t/export-to-step-ap-242/86313)
- SketchUp https://help.sketchup.com/en/sketchup/using-sketchup-data-other-modeling-programs-or-tools (glTF, USDZ and IFC for Pro/Studio; no STEP listed. STEP comes from paid or third-party extensions)
- Revit IFC https://help.autodesk.com/cloudhelp/2024/ENU/Revit-DocumentPresent/files/GUID-E029E3AD-1639-4446-A935-C9796BC34C95.htm
- JT https://plm.sw.siemens.com/en-US/plm-components/jt/jt-open-program

No survey with format shares was found. "Most common" rests on vendor support lists and general agreement, not usage data.

## 3. Measured: a STEP file does not always contain the true shapes

I downloaded public STEP files and counted entities with a script (Python, not a CAD reader).

| File (origin in header) | Planes | Cylinders | Cones | Spheres | Tori | B-spline surfaces | Faces |
|---|---|---|---|---|---|---|---|
| as1_pe_203.stp (Pro/ENGINEER, AP203) | 25 | 28 | 0 | 0 | 0 | 0 | 53 |
| as1-oc-214.stp (Open CASCADE 6.1, AP214) | 25 | **0** | 0 | 0 | 0 | **28 rational** | 53 |
| KR600_R2830-4.stp (12.4 MB) | 2167 | 806 | 410 | 15 | 319 | 128 + 231 complex-form | 4121 |
| RC_Buggy_2_front_suspension.stp (Inventor 2018, 15 MB, 198 assembly uses) | 1610 | 1708 | 816 | 115 | 565 | 854 + 12 complex-form | 5680 |

All from https://github.com/tpaviot/pythonocc-demos/tree/master/assets/models .

- The two "as1" files are the same standard test assembly. One stores its holes as `CYLINDRICAL_SURFACE`; the other stores all 28 as degree 1×3 rational B-splines.
- I evaluated the 28 3D rational cubic edges in as1-oc-214. Each is a circular arc to within 1e-11 mm: 26 of radius 5, 2 of radius 7.5. The other file's `CIRCLE` radii are also 5 and 7.5.
- **So an importer that only trusts entity names would lose "true circle" on valid files.** It needs a recognise step: B-spline to line, circle, plane, cylinder, cone, sphere or torus, within the file's stated tolerance. The same step is required for 3DM, IGES and x_t. Rhino in particular tends to store NURBS (reasoned).
- On the two real assemblies most faces are analytic, so exact handling of the five simple surfaces covers most of the work. B-splines are still too frequent to leave out.
- Units traps seen: as1_pe_203 mixes millimetre contexts with 'INCH' conversion units. A CadQuery file declares its unit as a conversion named 'METRE' (https://raw.githubusercontent.com/CadQuery/cadquery/master/tests/testdata/red_cube_blue_cylinder.step). Inventor's file lists both milli- and centimetre. Resolve the unit per representation context; never search for a unit string.

## 4. Libraries that affect the ranking (crates.io API, 2026-12-24)

| Crate | Version / date | Licence | Notes |
|---|---|---|---|
| [cadmpeg-codec-step](https://crates.io/crates/cadmpeg-codec-step), -iges, -rhino, -freecad, -sat, -xt, -f3d, -sldprt | 0.7.15, 2026-12-24 | Apache-2.0 | One shared model for many formats. First release 2026-07-10, 34–35 releases since. No `unsafe` code in the step, iges, rhino, sat and xt crates (source searched; their dependencies were not). Needs Rust 1.89; Drift is on 1.92 (Cargo.toml:12) |
| [step-io](https://crates.io/crates/step-io) | 0.4.0, 2026-11-26 | MIT or Apache-2.0 | STEP only |
| [truck-stepio](https://crates.io/crates/truck-stepio) / [ruststep](https://crates.io/crates/ruststep) | 0.3.0 / 0.4.0, 2024-09-20 | Apache-2.0 | No release for over two years |
| [monstertruck-io](https://crates.io/crates/monstertruck-io) | 0.4.3, 2026-11-23 | Apache-2.0 | Fork family of truck |
| [parasolid-core](https://crates.io/crates/parasolid-core), [acis-core](https://crates.io/crates/acis-core) | 0.4.2 / 0.4.4, Dec 2026 | MIT AND Apache-2.0 / MIT | Young |
| [opencascade](https://crates.io/crates/opencascade), [cadrum](https://crates.io/crates/cadrum) | 0.3.0 / 0.9.3 | LGPL-2.1 / MIT wrapper over OCCT | C++ kernel. LGPL-2.1 is not in deny.toml's list |
| [gltf](https://crates.io/crates/gltf), [threemf](https://crates.io/crates/threemf) | 1.4.1 (2024-05) / 0.8.1 (2026-10) | MIT or Apache-2.0 / 0BSD | Mesh formats |
| [ifc-lite-geometry](https://crates.io/crates/ifc-lite-geometry) | 38.0.1, 2026-12-24 | MPL-2.0 | Produces meshes, so not exact. Needs a deny.toml exception like acadrust's |

cadmpeg's own [support table](https://github.com/cadmpeg/cadmpeg/blob/main/docs/format-support.md) scores 0–9, where 3 means connected exact faces and edges and 5 means every shape type: IGES 9, STEP 8, FCStd 5, Fusion 5, SolidWorks 4, Rhino 3, SAT 3, Parasolid 0. Its [evaluation log](https://github.com/cadmpeg/cadmpeg/blob/main/docs/evaluations.toml) lists runs on 185 3DM files (all validated; 104 gave exact solids or sheets) and 200 SAT text files (183 did). These are the author's own results on undisclosed files, and I ran nothing.

Its [LEGAL.md](https://github.com/cadmpeg/cadmpeg/blob/main/LEGAL.md) claims clean-room work and forbids vendor SDKs and decompiling. That is a stated policy, not proof, and matters most for x_t, SAT, SolidWorks and Fusion. STEP, IGES, 3DM and FCStd carry little legal risk because their formats or readers are public. This is not legal advice.

**Blocked:** I tried to build a small probe that ran the STEP and Rhino crates on the sample files. The auto mode check denied it, so accuracy, speed, wasm build and size are untested. I did not work around it. Someone with permission must run that trial before any crate is adopted.

## 5. What this means in the repo

- Accepted types: `EXTENSIONS: [&str; 2] = ["obj", "stl"]` at crates/drift-io/src/model/mod.rs:34, `is_model` at :37. The picker repeats the list at crates/drift-app/src/app/import_ui.rs:43 and :61-62; search words are at crates/drift-app/src/app/model_ui.rs:294.
- Units: `Options::new` always starts at 1 mm per unit (mod.rs:159-161), and the dialog says "OBJ and STL files don't say what unit they are in" (model_ui.rs:774). STEP, 3DM, IGES, 3MF and glTF do say. The reader must return an optional unit; when present, preset it, show "from the file", and skip the "is this metres or inches?" question.
- Up axis: guessed from the name only (crates/drift-io/src/model/turn.rs:33). Add glTF = Y up. STEP has no dependable up flag; SolidWorks and Fusion models are often Y up (reasoned). Start with Z up and rely on the existing click-a-face-to-make-it-front.
- Entry point: `Mesh::read(name, bytes)` (mesh.rs:23) and `views(&Mesh, …)` (mod.rs:249) take only a mesh. glTF and 3MF fit there unchanged; exact formats need a separate exact model type beside `Mesh`. Turning STEP into a `Mesh` would miss the request.
- docs/model-views-design.md says "STEP needs a solid-modelling kernel". That is too strong for reading: storing exact faces and edges needs no modeller. Exact hidden lines and sections do need surface intersection and silhouette code.
- DWG: acadrust 0.6.9, already used for DWG import (crates/drift-io/Cargo.toml, `dwg` feature), ships SAT and SAB parsers under src/entities/acis; its docs name SAT 400–700 and 21800. A search of drift-io's source found no handling of 3DSOLID. Solids inside DWGs are therefore the cheapest reason to do ACIS.
- Dependencies: flate2 is in Cargo.lock and miniz_oxide is a direct drift-io dependency, but there is no zip crate. FCStd, 3MF and .stpz each need one; choose once. Limit unpacked size.
- Files are untrusted. Existing importers follow "never a panic" (e.g. crates/drift-io/src/svg_import.rs:10). Apply that plus limits on recursion, references and sizes.

## 6. Scope per format

**STEP, first release.** Read: planes, cylinders, cones, spheres, tori, extrusions and revolutions, B-splines (plain and rational, simple and complex-form entities); lines, circles, ellipses, B-splines, trimmed curves; solids with voids and open shells; assembly tree with repeated instances; units per context; part names; tolerance. Carry colour if cheap. Report anything not understood by name and count; never drop a face silently.
Later: AP242 PMI (few exporters fill it, and Rhino is reported to ignore it), AP242 XML, mesh-only AP242 files (treat as a mesh, and say so).

**3DM.** B-reps, extrusions, blocks, layers, units, saved versions 5–8. SubD and meshes go through the mesh path and are labelled as such.

**FCStd / BREP.** Read stored shapes and placements from the zip, never recompute features. If a shape is missing, ask the user to recompute and save in FreeCAD.

**Messages for unsupported files.** Accept the drop and say what to do, for example ".sldprt: in SolidWorks choose File > Save As > STEP AP214", ".f3d: File > Export > STEP", ".skp: export glTF (SketchUp Pro) or STL; SketchUp has no true curves". This is small work and covers the largest group of native-file users.

**Tests.** One shape set in every format: block with holes, countersink, fillet, sphere, torus, spline loft, mirrored and repeated assembly, inch file, metre file. Pass = same face and edge counts by type, radii within 1e-6 mm, same volume. Keep the as1 pair as a permanent test: both must give 28 cylinders and radii 5 and 7.5. Check sample file licences before committing any.

## recommendation
Build STEP (AP203, AP214, AP242) first and make it the only exact format in the first release. Then add Rhino 3DM, then FreeCAD FCStd with OCCT BREP. Do glTF and 3MF as a separate small mesh task that needs none of the new exact-geometry work, and label them as meshes in the interface. Hold IGES, Parasolid and ACIS until there is demand; ACIS is best approached through solids in DWG files. Treat IFC as its own later project. Skip JT, SketchUp, Onshape and Plasticity native files, and for now SolidWorks and Fusion native files too: accept the drop and tell the user which export to make.

Three requirements for the build:
1. Add an exact model type beside the existing Mesh, with units, names and the instance tree. Do not convert STEP to a mesh at import.
2. Include shape recognition from the start. One of two public files of the same assembly stores all 28 cylinders as splines; both files must come in as true cylinders and circles.
3. Before choosing a reader, get approval to build and test cadmpeg-codec-step and step-io on the same files, native and wasm: correctness, unknown-entity reporting, speed, size and dependency licences. cadmpeg could later cover 3DM, FCStd and IGES through one shared model, but it is five months old and its scores are self-reported. Keep whichever is chosen behind Drift's own model type so it can be replaced.

## unverified
[
 "Everything about how cadmpeg behaves when run: accuracy, speed, wasm32 build, binary size, unsafe code in its dependencies. My probe build was denied by the auto mode check. Its support levels and evaluation counts are the author's own claims.",
 "step-io, monstertruck-io, parasolid-core, acis-core, cadrum and ifc-lite were checked for version, date and licence only. Their code was not read or run.",
 "Vendor export lists (Onshape, Fusion, Plasticity, Shapr3D, SolidWorks, Rhino, SketchUp, Revit) come from search summaries; most vendor sites are blocked from this session, so current versions and paid tiers need a direct check.",
 "Whether Fusion personal use can export SMT: sources disagree. STEP allowed and IGES/SAT not allowed is the consistent reading, but not confirmed on Autodesk's own current page.",
 "Default up axis and units of STEP and Parasolid exports from Plasticity, SolidWorks and Fusion. Test with real exports.",
 "Statements marked reasoned: Rhino being Z up and storing mostly NURBS, FCStd being in mm, SketchUp arcs being segmented, IFC being Z up, ISO STEP text being paid.",
 "Real usage shares of the formats. No survey with numbers was found.",
 "Legal points (reading undocumented native formats, Siemens terms for the XT and JT references, SketchUp SDK terms versus GPL) were not verified at source and are not legal advice.",
 "The exact openNURBS licence scope: the LICENSE file is permissive in wording, and rhino3dm is listed as MIT on npm; the full terms were not reviewed.",
 "How often real IFC files contain IfcAdvancedBrep. Autodesk describes it as produced in some cases only.",
 "Licences of the public sample STEP files. Check before committing any as test data.",
 "That drift-io ignores 3DSOLID in DWG files rests on a text search finding no handling; it was not tested with a file."
]