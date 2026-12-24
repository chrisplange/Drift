
## design.summary
Update views in place is feasible with one additive change to the .drift file and no solver-file changes.

- **What the drawing keeps:** which file and unit the views came from, the turn, where the model sat in the file, and for each view the curves it made *as they were drawn*.
- **How an update works:** redraw the views in the same frame, match new curves to the recorded ones by position in four conservative steps, and reshape the existing entities under their own ids. Dimensions, sheet dimensions, notes, hatches, relations and linked-view guides all name entity ids, so they follow without being touched.
- **What the user sees:** anything that can't be kept is listed before the update is applied. The whole update is one undo step.

A throwaway matcher on the repo's bracket (ten views, 256 curves) kept every curve for a re-export, a moved part, a small widening, a moved or enlarged hole and an added lug. It lost 10 curves for a large widening, and made a few wrong matches there.

The measurements changed three things in the design:
1. The model's place in the file must be remembered. Today every import re-centers it.
2. Section planes must be stored in mm, not as a fraction of the depth.
3. "Moved whole" matches must be refused when a similar curve is nearby.

There are five buildable slices, then the Blender link as a brief sixth.

## design.current
**Import**
- `begin_model` reads the bytes, and gets only the file's name, not its path (crates/drift-app/src/app/model_ui.rs:334). `draw_model` begins one transaction, optionally adds a sheet, calls `place`, and commits with `commit_import` (model_ui.rs:596-660).
- `model::add_to_document` (crates/drift-io/src/model/mod.rs:405) turns all the views into one `DxfImport` and hands it to `dxf_import::add_to_document` (dxf_import.rs:3766). That function shares points, drops doubles, trims overlaps and joins ends. It returns only counts, so nothing says which entity came from which view.
- `Frame::new` always puts the middle of the model's box at the origin (mod.rs:253-272). If the part grows on one side, everything in the views shifts.
- A section's plane is a fraction of the depth (mod.rs:302-306), so it moves when the size changes.
- The module note says Drift "keeps nothing of the model" (mod.rs:4).

**What refers to entities**
- Constraints and measurements name entity ids. So do annotations, and sheet dimensions and leaders through a viewport (sheet_annotations.rs:633), fill boundaries (drafting.rs:66), groups, paths, offsets and link sources (links.rs `LinkSource::entities`).
- `set_entity_kind` reshapes a curve and keeps its id "so relations on it stay". It drops only the relations and sheet dimensions that no longer fit (document/geometry.rs:237-318).
- `delete` removes curves and orphaned points, then prunes constraints, measurements, emptied fills, annotations and sheet annotations (geometry.rs:648-760). A note keeps its text and loses only that leader.
- A link whose source is deleted stays, broken (document/links.rs:268).

**Commit**
- `commit` solves, follows offsets, links and fills, then records one step (editor/solve.rs:658-776). A new conflict rolls the whole edit back (solve.rs:678).
- `commit_import` skips the "moved something locked" check (solve.rs:651, 715) and stops area fills becoming shapes (fills.rs:2149).
- `Document::set_constants` pins curves during a solve, but its comment says it is for tests only (document/layers.rs:385-398).

**File format**
- Format 54, reader 54. Additions are optional tables with no version bump, a new fixture and a line in the table (docs/file-format.md §1 rules 1-3, §2).
- Unknown tables are carried through by older builds, and ids they name are reserved (§4; `reserve_ids`, document/mod.rs:498).

**Watching and reloading: little exists to reuse**
- An `Underlay` keeps only a name and a source text, no path (underlays.rs:85-88).
- Library folders re-read files on a thread, by a (size, modified time) stamp (block_folders.rs:34, 163, 201-240).
- Drift writes Blender profiles live (document.rs:944), and the add-on polls modified times (integrations/blender/drift_profiles/ui.py:194-231).
- `FileEvent::Opened` has a path on the desktop and none on the web (drift-platform/src/lib.rs:95-107).

**Related notes**
- `LinkedView` guides follow entity ids and move at commit (docs/linked-views-design.md §5.8). It is a different record from this one.
- Issue #872 is open. It asks for a Replace file command, not a live link, with losses listed first and one undo step.

## design.design
### 1. What the drawing remembers
Two journaled records in a new `drift_core::models`, both with ids spelled `d3` (the letter `d` is free) from `next_drafting_id`. The curve list is behind an `Arc`, so an undo step doesn't copy it.

```
ModelSource { file: String, bytes: u64, hash: u64 /*FNV-1a 64*/, unit_mm: f64,
              turn: [DVec3;3], middle: DVec3, off: DVec3 }
ModelView   { model, side, at: DVec2, bounds, hidden: bool, cut_mm: Option<f64>,
              view: Option<ViewId>, hatches: Vec<Option<FillId>>,
              curves: Arc<Vec<ModelCurve>> }
ModelCurve  { id: Option<EntityId>, ink: Visible|Hidden|Cut, shape: Shape }
```

- `shape` is the curve **as Drift drew it**, relative to `at`, read back from the document after import (so after points were shared and overlaps trimmed). It is needed to match against what the model was, to tell a hand edit from an untouched curve, and to recognise a curve the user deleted.
- `id: None` means the user deleted it. In memory the id is kept, so undo brings it back; saving writes `null` when the entity is gone.
- `middle` and `off` are `Frame`'s. `cut_mm` is the section plane's distance from the kept middle along the view.
- **No path in the file.** The app keeps a local list of (name, hash) → absolute path, latest 100. It needs no drawing path, survives Save As, and puts no user folder names into shared drawings.
- Drawings imported before this have no record and can't be updated. The feature is experimental, so that is acceptable.

### 2. File format
Two optional tables, `models` and `model_views`, one record per line. It is an addition: no version or reader bump, fixture `v54.1.drift`, one line in §3's additions table.

```
{"id":"d1","file":"bracket.stl","bytes":92084,"hash":"9f…","unit":1,"turn":[[..],[..],[..]],"middle":[..]}
{"id":"d2","model":"d1","side":"front","at":[0,0],"box":[..],"view":"w3","curves":[["e12","v",[x1,y1,x2,y2]],[null,"h",[…]]],"hatches":["f4"]}
```

- Shapes are written to 9 significant digits. The curve's type comes from a letter in the array or from the number count; choose one and document it.
- **Ids must be spelled `e12`, never as bare numbers.** That is what makes an older build reserve them. Otherwise it could give a deleted model curve's id to a new line, which an update would then overwrite.
- **Older builds.** A 54 build without this passes over both tables, keeps them, and warns on saving if a named curve was deleted. Shipped builds (up to 51) refuse any 54 file already.
- **On reading (rule 3).** Drop to none any curve, fill or view that isn't there, isn't a curve, or is already claimed by an earlier record. Drop a view whose model is gone. Refuse non-finite numbers, an unknown side, a unit of 0 or less, and a turn that isn't three right-angled unit axes.

### 3. Redrawing in the same place
`model::redraw(mesh, &ModelSource, &[ModelView]) -> Redrawn`

- Project as now, in the box-centered frame, because `Linework` buckets lines assuming the middle is at the origin. Then shift each view's result by `camera.flat(new_middle - kept_middle)` and place it at the view's own `at`. The layout is never redone, so views don't move.
- Cut sections at the kept plane. If it misses the part now, leave that view alone and say so.
- Try three alignments, in this order, and stop at the first that matches at least half the curves in steps 1 and 2 below: (a) the kept middle; (b) the new box middle, for a part that moved in its file; (c) the old box fitted to the new one on each axis, for a part scaled as a whole. If none does, use the best one and say in the dialog that the model is very different. The record then takes the new middle.

### 4. Matching (`model/matching.rs`, pure, on shapes)
For each view, `t = size × 1e-5`. Each step uses only what is still unmatched, in a fixed order (cost, then index).

1. **Same.** Same type and ends, or same center and radii, within `t`. Same ink first, then any ink. Uses a hash grid.
2. **Same line or circle.** Collinear and overlapping, or the same circle or ellipse with overlapping sweep. Longest overlap first.
3. **Ends.** Where a matched curve's end went tells where its neighbor's end went. A free curve whose two ends both went to a new curve's ends is that curve; one end also counts if the direction is the same. Repeat until nothing changes. Ties are left unmatched.
4. **Resized, then moved whole.** A round with the same center and another size; then a round of the same size, or a line of the same length and direction, moved. Accept only if it is the nearest both ways, the runner-up is more than twice as far, **and** it moved less than half the distance to any similar curve in either view, matched or not.

What is left in the old view is gone, and what is left in the new one is new. Never guess: a lost dimension is reported, a wrong one isn't.

### 5. Applying it (`drift-edit/src/model_views.rs`)
Draw the new views into a scratch document with the same import code, so points are shared and trimmed alike. Then, for each view:

1. **Where the view is now.** Take the median offset between living curves and their recorded shapes. If fewer than half agree within `t`, the view was turned, reshaped or made into a block: skip it and say so. If all its curves are gone, skip it. This lets a view dragged elsewhere update where it is.
2. **Edited curves.** A curve is edited if its shape isn't the recorded one.
   - The model hasn't changed there: keep the edit, and don't let the curve vote on points.
   - The model has changed there: the model wins, and the dialog names it.
   - The user deleted it: it stays deleted.
   - Color, weight, line type and layer are always kept. The layer changes only when the ink does and the curve was still with its ink's other curves.
3. **Points.** Each matched curve votes for where its old points go. Each new point takes one old point's id; the rest are new. Set the points, then `set_entity_kind_exact` for each curve. A user's line drawn from a model corner follows it.
4. **New and gone.** Add new curves on their ink's layer (found from that ink's other curves, else by name). Delete gone ones with `doc.delete`, so the existing pruning applies and a point a user's line still uses survives.
5. **Hatches.** Match by shared boundary curves; set boundary and seed, keep pattern, color and scale. A deleted hatch stays deleted.
6. **Relations.** Driving dimensions whose geometry is all the model's become reference dimensions, and are reported. Relations wholly among model curves that `drift_solver::unmet` finds broken go, and are reported. Those between the model and the user's geometry are solved with the model pinned: `set_constants` just before `commit_import`, cleared after, including on failure. Change the comment on `set_constants` to allow this.
7. **Views and sheets.** Move each side of the view's crop by as much as that side of the view's bounds moved, so a hand-set crop keeps its margins. Shift the viewport by the change in the crop's center at scale, as Fit frame to drawing does (sheets_ui.rs:2701), so nothing moves on the paper.
8. Replace both records and commit once as "Update 3D views". If the solve is refused, everything is rolled back and Drift says what stood in the way.

`plan(&Document, …) -> Report` runs steps 1-7 on a cloned document, so the dialog shows exactly what will happen. The report compares what is tied to model curves before and after: curves kept, moved, new and gone; dimensions (model and sheet) lost; leaders lost; dimensions whose reading changed, as "40 → 45"; dimensions no longer driving; links that will break; edits overwritten; views skipped.

### 6. UI
- **File → Update 3D views…**, also in the command search, shown only when the experiment is on and the drawing has a model record. With several models, a menu in the dialog.
- **Finding the file.** The remembered path, then a file of that name beside the drawing, then "bracket.stl isn't where it was" with **Find file…**. A different name is allowed.
- **The dialog.** "12 curves moved, 3 new, 2 gone. 14 dimensions kept." Then **Can't be kept** (each with its reading and sheet), **Read differently now**, and **Changed by hand**. **Update views** and Cancel. If nothing changed: "The views are up to date", and only the hash is refreshed.
- After it: a status line, and the report window if anything was lost. That window's title says "Imported …" (sheets_ui.rs:2032), so give `ImportSummary` its own title.
- Importing a file of a name the drawing already has a record for offers **Update its views** in the import dialog.
- **Noticing a change (slice 5).** For each open drawing with a known path, read (size, modified time) on a thread every 2 s while Drift has the focus, and when focus returns. Read the file only after the stamp has stayed the same for two looks, so a half-written export is never read. If its hash differs, the status bar shows "bracket.stl has changed · Update views…". Drift never updates by itself. Closing the notice silences that stamp.
- **Web.** The same command always opens the file picker and nothing is watched. Everything else is the same code.

### 7. Links to other work
- **Linked views.** A guide following a model point or circle moves in the same commit, since ids are kept. One whose source goes shows as broken, as that design says. Nothing is shared in the records.
- **#872.** Share the way it works (Replace file, losses listed first, one step) and the small "where was this file, has it changed" module from slices 4 and 5. Don't share the matcher: an underlay is swapped under one id, and a block's copies are tied by item. #872 rules out watching, so only its open question would use slice 5.

## design.slices
[
 {
  "title": "1. Redraw in the same frame, and match curves by position (no user-visible change)",
  "files": [
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/src/model/turn.rs",
   "crates/drift-io/src/model/matching.rs",
   "crates/drift-io/src/model/tests.rs",
   "crates/drift-io/examples/model_views.rs"
  ],
  "work": "Expose the frame (middle, off) and the turn's axes, with a checked constructor. Add redraw() with a kept middle, kept view places and section planes in mm. Add the pure matcher (design section 4) and the three alignments. Tier: gated.",
  "doneWhen": [
   "Test: views(mesh) and redraw() of the same mesh give the same shapes, for all ten sides and all 24 square turns",
   "Test on the bracket: the same file, and the file moved by (3, 7, 11), both match every curve",
   "Test: 2 mm wider at the right loses no curve; with 20 mm, no non-section line is matched by the moved-whole step to a place the edit didn't send it",
   "Test: a hole moved 4 mm or made 10 % larger loses no curve; a lug added changes no old curve's match",
   "Test: a plate meshed at 64 then 65, 96 and 256 steps matches every curve",
   "Test: a section's plane stays put in mm when the part grows, and a plane that misses the part is reported",
   "Matching is the same run to run, and for 5,000 old and new curves its time is printed by the example and given in the PR"
  ]
 },
 {
  "title": "2. Remember where views came from",
  "files": [
   "crates/drift-core/src/models.rs",
   "crates/drift-core/src/lib.rs",
   "crates/drift-core/src/document/models.rs",
   "crates/drift-core/src/document/mod.rs",
   "crates/drift-core/src/document/journal.rs",
   "crates/drift-io/src/models.rs",
   "crates/drift-io/src/lib.rs",
   "crates/drift-io/src/model/mod.rs",
   "crates/drift-io/tests/format_fixtures.rs",
   "crates/drift-io/tests/fixtures/v54.1.drift",
   "docs/file-format.md",
   "crates/drift-app/src/app/model_ui.rs"
  ],
  "work": "Add ModelSource and ModelView: journal keys and records, undo, equality, ids reserved with the letter d, and the two tables with their reading checks. Make add_to_document bring in one view at a time and record what each made (created_in_transaction before and after), reading shapes back from the document. The importer writes the records. Tier: gated, and the heavy matrix (drift-core). If main has moved past 54, use its next fixture number.",
  "doneWhen": [
   "Every existing model test passes, including the one that holds the preview page equal to the sheet made",
   "Round trip and fixture tests pass; a drawing with no model saves byte for byte as before",
   "Test: deleting a model curve, saving and opening gives a null entry, and a new line never gets the old id",
   "Hostile-file tests: missing curve, wrong kind, two owners, missing view, bad turn, NaN",
   "A test in the style of newer_files.rs: an older reader's edit around the tables leaves a file this build repairs",
   "Undo of the import removes the records; a whole-sketch option keeps its own",
   "The bracket's file with ten views grows by no more than 40 % (estimated 30 %)"
  ]
 },
 {
  "title": "3. Apply an update in the editor",
  "files": [
   "crates/drift-edit/src/model_views.rs",
   "crates/drift-edit/src/model_views_tests.rs",
   "crates/drift-edit/src/lib.rs",
   "crates/drift-core/src/document/layers.rs"
  ],
  "work": "plan() on a cloned document and apply() on the real one (design section 5), with the report. Nothing in the app calls it yet. Reuse commit_import unchanged, so editor/solve.rs (solver tier) isn't touched; if a change there proves necessary, make it a PR of its own. Tier: auto, with the heavy matrix because of drift-core.",
  "doneWhen": [
   "Test: a changed bracket keeps the ids of a model dimension, a sheet dimension, a note leader, a hatch, a parallel relation, a group and a linked guide, and each reads or sits right afterwards",
   "Test: undo restores the drawing exactly (Document equality) and redo gives the updated one",
   "Test: what plan() reports is what apply() did, for every case here",
   "Test: an edited curve is kept where the model didn't change and overwritten, and named, where it did; a deleted curve stays deleted; color and layer changes stay",
   "Test: a view dragged elsewhere updates there; a rotated view, and one made into a block, are skipped and named",
   "Test: a driving dimension on the model stops driving and is named; a user's line dimensioned from a model edge moves and the model doesn't",
   "Test: with the model's layers locked it still updates",
   "Test: a refused solve leaves the drawing unchanged and set_constants cleared",
   "Property test: after random vertex edits the views' visible linework equals a fresh import's, for untouched views"
  ]
 },
 {
  "title": "4. Update 3D views… on the desktop and the web",
  "files": [
   "crates/drift-app/src/app/model_update.rs",
   "crates/drift-app/src/app/source_files.rs",
   "crates/drift-app/src/app/model_ui.rs",
   "crates/drift-app/src/app/import_ui.rs",
   "crates/drift-app/src/app/document.rs",
   "crates/drift-app/src/app/sheets_ui.rs",
   "crates/drift-app/src/app/mod.rs",
   "crates/drift-app/src/commands.rs",
   "crates/drift-app/src/lib.rs",
   "crates/drift-app/src/ui_tests/model_views.rs",
   "FEATURES.md",
   "docs/model-views-design.md",
   "docs/guide"
  ],
  "work": "The command, the dialog with its lists, the missing-file step, and the local list of paths. Pass the path from FileEvent::Opened and from drops through begin_import. Add a Picking kind for the model file, Update its views in the import dialog, and a title of its own for the report window. Tier: gated (document.rs, import_ui.rs).",
  "doneWhen": [
   "UI test: import the bracket, dimension it on its sheet, change the file on disk, run the command: the dialog names what changed, and Update views keeps the dimension, with one undo",
   "UI test: Cancel, a file that can't be read and a file that isn't a model all change nothing and say so",
   "UI test: a moved file asks for it, and once found is remembered; no path is in the saved .drift text",
   "UI test: the command is absent without a model record or with the experiment off",
   "The buttons are in reach at 480 × 360, as the import dialog's test checks",
   "cargo clippy --target wasm32-unknown-unknown -p drift-web is clean, and the command opens the picker in a web build",
   "FEATURES.md, the design note and the guide say what is kept and what isn't"
  ]
 },
 {
  "title": "5. Say when the file has changed",
  "files": [
   "crates/drift-app/src/app/source_files.rs",
   "crates/drift-app/src/app/model_update.rs",
   "crates/drift-app/src/app/panels.rs",
   "crates/drift-app/src/lib.rs",
   "crates/drift-app/src/ui_tests/model_views.rs"
  ],
  "work": "Look at known files' size and modified time on a thread, wait for the file to settle, compare hashes, and show the notice in the status bar. Desktop only. Tier: auto.",
  "doneWhen": [
   "Test with a fake clock: a rewritten file gives the notice after two equal looks, and a file still growing gives none",
   "Test: a file touched but unchanged gives no notice; a closed notice stays closed until the next change",
   "Test: nothing in the drawing changes until Update views is chosen",
   "A drawing with no model asks for no extra repaints and reads no file",
   "The wasm build has no watcher"
  ]
 },
 {
  "title": "6. Later: the live link from Blender",
  "files": [
   "integrations/blender",
   "crates/drift-io/src/model/mesh.rs",
   "crates/drift-app/src/app/model_update.rs"
  ],
  "work": "Brief only. On save, the add-on writes the chosen objects, modifiers applied, to an OBJ beside the .blend: written to a temporary file and renamed, with the unit and the way up in comment lines Drift reads. Slice 5 then notices it. Optionally, a switch to update without asking when nothing would be lost. Plan it after slices 1 to 5 have been used on real parts.",
  "doneWhen": [
   "Saving in Blender brings up the notice in Drift within a few seconds, with the unit and turn right",
   "A headless Blender test covers the writer"
  ]
 }
]

## design.risks
[
 "A wrong match reads as a right dimension. In the 20 mm widening, one hole's edge landed exactly where another hole's edge had been (55 mm) and matched as unchanged in the front view and the back view. Position alone can't tell. The dialog can't warn of it either, since the reading doesn't change. Remembering which 3D circle or edge each curve came from would fix this case; it is left out of the first version.",
 "The isometric view loses most when a part changes size, because no line keeps its place there. Dimensions there are rare, but leaders aren't.",
 "Pinning the model with set_constants goes against its own comment (tests only) and is untried with linked guides on model points. Slice 3 must test that combination. If it fails, the alternative is a proper pin option in solve.rs, which is solver tier.",
 "A curve the user cut in two keeps its id on one piece only. If the model changes there, that piece becomes the whole curve again and the other piece is left on top of it. The dialog names the curve but doesn't remove the piece.",
 "The view layout isn't redone, so a part that grows a lot can run into the next view, in the model and on the sheet. The dialog should say so when bounds overlap.",
 "Views are redrawn on the UI thread, as now. The design note gives 0.05 to 0.12 s a view at 47,160 triangles and 1 to 5 s at 1.8 million, so a large mesh will hold the window while the dialog opens.",
 "The matcher's steps 2 to 4 compare every unmatched pair. That took under 1.5 ms for the bracket, but it hasn't been timed on a sculpt with tens of thousands of curves. It needs a cap or a grid there.",
 "A drawing edited in a 54 build without this warns on saving once model curves have been deleted. Only unreleased builds are affected."
]

## design.ownerDecisions
[
 {
  "question": "If you edited a model line by hand and the model has since changed there, which wins?",
  "recommendation": "The model, with the line named in the dialog before you agree. A stale line in a drawing is worse than an edit done again. Edits stay wherever the model didn't change."
 },
 {
  "question": "Should the drawing store the model's path?",
  "recommendation": "No. Store its name and a hash of its contents, and keep the path on this computer only. A shared drawing then carries no folder names; the cost is finding the file once on another computer."
 },
 {
  "question": "Should Drift update by itself when the file changes?",
  "recommendation": "No. Show a notice and open the dialog. Consider automatic updates with the Blender link, and only when nothing would be lost."
 },
 {
  "question": "What should happen to a dimension that can't be kept?",
  "recommendation": "It goes, as when its geometry is deleted, but it is listed with its reading and sheet before you agree. Keeping a detached dimension on the page would be a new kind of thing, and a misleading one."
 },
 {
  "question": "Should driving dimensions put on the model's own curves stop driving at an update?",
  "recommendation": "Yes, and say which. Otherwise they pull the new shape back to the old size."
 },
 {
  "question": "Lock the model's layers on import (question 2 in the design note)?",
  "recommendation": "Leave them unlocked. An update tolerates hand edits, and works on locked layers too for anyone who locks them."
 }
]

## design.alternatives
- **Delete and import again, then re-tie dimensions by position.** Simpler for curves, but every kind of reference (constraints, sheet dimensions, leaders, fills, groups, links, paths) would need its own re-tying. Keeping ids gives all of them at once.
- **Match against the drawing as it is, storing only ids.** Saves about 30 % of the file, but can't tell a hand edit from a model change, or recognise a deleted curve.
- **Keep the old model in the drawing and redraw it to compare.** Exact, and would allow matching in 3D, but puts the mesh in every file and breaks "Drift keeps nothing of the model".
- **Give each curve an identity from 3D** (the circle or edge it came from). The best answer to the wrong-match risk, and it can be added later as an optional field. Not needed to start.
- **A breaking format change.** Not needed: an older build only lacks the feature.
- **Reuse `LinkedView` for the record.** It describes guides between two places in one drawing, and shares only the word "view".
- **A file-watching crate.** A new dependency; polling size and modified time is what the Blender add-on already does.

## design.measured
**Measured.** I built a throwaway matcher in a copy of the repo (release, drift-io only) and ran it on `testdata/bracket.stl`: 120 × 80 × 103 mm, all ten views, 256 curves. Edits were made by moving vertices.

| Change | Old curves lost | How the rest matched |
|---|---|---|
| Same file | 0 | 256 the same |
| Moved in its file, old middle kept | 97 | 158 as moved, 1 on the same line |
| Moved in its file, re-centered | 0 | 256 the same |
| 2 mm wider at the right | 0 | 181 the same |
| 20 mm wider | 10 | 181 the same |
| 20 mm wider, re-centered as today | 25 | only 60 the same |
| One hole moved 1 or 4 mm | 0 | 252 the same, 4 moved |
| One hole 10 % larger | 0 | 252 the same, 4 resized |
| Lug added | 0 | 240 the same |
| Lug removed | 27 (283 before, 256 after) | 240 the same |
| 1 % larger all over | 210 | needs the box-to-box alignment |
| Round plate, 64 then 65, 96 or 256 steps (56 curves) | 0 | all matched |

- **Time:** 0.05 to 1.5 ms for matching all ten views together.
- **Wrong matches, 20 mm wider:** a first version of step 4 matched a hole's hidden line to the wrong hole in the front and back views. Requiring a move of less than half the distance to any similar curve removed those. One coincidence remained in each of those two views (see risks).
- **Sections:** 10 or so section lines were off in the widening runs, because the cut plane follows the box's middle. That is why the design keeps the plane in mm.
- **What "lost 0" means:** the automatic check for wrong matches covered straight lines outside the isometric view, and only in the two widening runs with the middle kept. "Lost 0" elsewhere means every curve found a partner, not that each was checked.
- **File size:** the bracket's .drift with ten views is 50,913 bytes. The records would add about 15,000 (30 %), estimated by writing out made-up numbers of the right length.

**Only reasoned:**
- The box-to-box alignment. My run of it compared a model with itself, so it proves nothing.
- Choosing among alignments, point voting, hand edits, hatches, crops and viewports.
- Pinning with `set_constants`, undo, and all of the UI, watcher and web behavior.
- Matching was tried on the shapes the views draw, not on entities after import shares and trims them.

I read issue #872 on GitHub. The experiment's source and build were deleted.

## check.verdict
sound-with-changes

## check.problems
[
 {
  "severity": "blocking",
  "problem": "The alignment rule picks the wrong alignment when a part moved along one axis. \"Stop at the first that matches at least half the curves in steps 1 and 2\" accepts the kept middle, because views looking along the move are unchanged and lines along the move still overlap themselves. The re-centered alignment, which would match everything exactly, is then never tried. Every other view moves on the sheet and its curves go through the guessing steps 3 and 4.",
  "evidence": "Measured on testdata/bracket.stl, all ten views, with a throwaway step 1+2 matcher that required the same ink. Moved 2 mm in Z: 166 of 256 matched (65%), so (a) is accepted. Moved 10 mm in Z: 132 of 256 (52%), accepted. With only the four default sides (model/mod.rs:164), 2 mm in Z gives 63 of 119 (53%), accepted. Re-centering would match all 256. The slice 1 test moves the part by (3, 7, 11), all three axes at once, where I measured 1 of 256. That test falls through to (b) and passes, so it hides the fault.",
  "change": "Run all three alignments and take the one with the most step 1 matches. Count step 2 only to break ties, and prefer the kept middle when still equal. Do not stop early at a threshold. Replace the slice 1 test with moves of 2, 10 and 30 mm along each single axis plus the diagonal, each requiring all 256 curves to match in step 1."
 },
 {
  "severity": "blocking",
  "problem": "plan() cannot show \"exactly what will happen\" as designed. It runs steps 1-7 on a cloned Document, but much of the result comes from the editor's commit in step 8: the solve and whether it is refused, new readings of reference dimensions, offsets, linked guides, and fills that follow or are dropped. The dialog would miss a refused update, broken guides, dropped hatches and changed readings. The done-when item \"what plan() reports is what apply() did, for every case\" is not reachable.",
  "evidence": "crates/drift-edit/src/editor/solve.rs, commit(): the solve and new-conflict rollback (:678), then refresh_driven, follow_offsets, follow_paths, follow_links (which can also refuse and roll back), follow_fills and carry_hatches. follow_fills removes a fill when its area is gone (crates/drift-edit/src/fills.rs, AreaFollowed::Gone => remove_fill). All of these are Editor methods, not Document methods.",
  "change": "Make one apply(&mut Editor, ...) -> Report. Run it first on a throwaway Editor holding a clone of the document, through commit_import, then on the real one. Editor derives Default and its doc is pub (editor/mod.rs:174-176), and commit_import never defers fills (defer_follow returns false while importing). Build the report by comparing the drawing before and after commit. If the trial run is refused, the dialog says why and disables Update views."
 },
 {
  "severity": "important",
  "problem": "commit_import also switches off the locked-layer check, so an update can move the user's own geometry on a locked layer without saying so. Step 3 moves shared points before the solve, so a locked line drawn from a model corner is dragged with it. The design mentions the skipped check but treats it only as a benefit for locked model layers.",
  "evidence": "solve.rs: `if !self.importing && let Some(held) = self.doc.held_moved_in_transaction()`, and `took_locked = followed.changed && !self.importing && ...`. Both guards are skipped when importing. A user's line and a model curve share the point entity (step 3: \"A user's line drawn from a model corner follows it\").",
  "change": "In the trial run, compare every locked entity that is not a recorded model curve before and after. If one moved, list it. The simple rule is to give the user's locked line its own point there, leave it in place, and report it. Add a done-when test: a user's line on a locked layer from a model corner is unchanged after the update and is named."
 },
 {
  "severity": "important",
  "problem": "Step 6 frees only dimensions and relations \"whose geometry is all the model's\". A user's line between two model corners with a driving length, or marked horizontal, is not a model curve, but both its ends are pinned. If the corners move apart, the solve cannot meet it and the whole update is refused. It is refused again every time until the user finds and removes that dimension.",
  "evidence": "set_constants pins the curves and the points they use (crates/drift-core/src/document/layers.rs, constants_of adds e.kind.points()). A new conflict rolls the whole edit back (solve.rs:678). Horizontal and Vertical name a line, not its points (constraint.rs:52-55, 258).",
  "change": "Decide by points: a relation is \"all the model's\" when every point that sets its geometry is a point of a pinned model curve, whoever owns the curve. Turn such driving dimensions into references, drop unmet relations of that kind, and report both. Clear a dimension's expression as well when it stops driving, as Editor::set_driven does (editor/constraints.rs, set_expression(id, None)). For conflicts that remain, name the dimensions in the dialog. Add a test with a user's line dimensioned between two model corners."
 },
 {
  "severity": "important",
  "problem": "The design breaks its own rule, \"a lost dimension is reported, a wrong one isn't\", and nothing catches it. A hole's edge that lands where another hole's edge was matches in step 1 as unchanged, so a dimension quietly refers to another feature. The fix, remembering which 3D circle or edge a curve came from, is put off as \"can be added later\". Every drawing imported before then would lack it, just as today's imports lack any record.",
  "evidence": "The design's own risks section: with 20 mm of widening, one coincidence remained in the front view and one in the back. The reading does not change, so the dialog cannot warn. The 3D source is known at import: circles are recognised in space before projection (docs/model-views-design.md, step 3; model/arcs.rs) and passed to Ellipse::of(circle, ...) in lines.rs. After joining, Shape and Ink are all that is kept.",
  "change": "In slice 1, carry an optional source through project.rs and lines.rs: the 3D circle's center, axis and radius, or the edge's line, relative to the kept middle. Store it as an optional field in slice 2, even if the first matcher only uses it to veto a match whose 3D sources disagree. If that is refused, soften the promise in the guide and dialog, and list every dimension on a curve whose match is ambiguous."
 },
 {
  "severity": "important",
  "problem": "Most of slice 1's done-when items would pass on a matcher that pairs curves wrongly. \"Loses no curve\" and \"matches every curve\" only say that each curve found some partner. The one correctness item is limited to the moved-whole step, so it leaves out the wrong step 1 matches already seen. Slice 3's property test compares visible linework with a fresh import, which is right even if every id is swapped.",
  "evidence": "The design's measured section: \"'Lost 0' elsewhere means every curve found a partner, not that each was checked\". The slice 1 items for 2 mm wider, hole moved, hole enlarged and 64 to 65/96/256 steps all have that form. The 20 mm item reads \"no non-section line is matched by the moved-whole step to a place the edit didn't send it\".",
  "change": "Build the test edits so the right answer is known: move vertices by a function, apply it to the 3D source of each old curve, and require each match, from any step, to be the curve it went to. Assert zero wrong matches, with any known exception listed by name, and give the number lost as a separate limit. In slice 3, also check dimensions by which feature they measure after the edit, not just that they survive."
 },
 {
  "severity": "important",
  "problem": "Alignment (c), the old box fitted to the new one, is the design's only answer to a part scaled as a whole. It is unmeasured and has no test in any slice, so a broken version would ship.",
  "evidence": "The measured table: 1% larger all over loses 210 of 256, \"needs the box-to-box alignment\". Under \"Only reasoned\": \"My run of it compared a model with itself, so it proves nothing\". No slice 1 done-when item scales the part.",
  "change": "Add slice 1 tests for 1% and 10% larger all over, a stretch along one axis, and the same part re-exported in another unit (×1000 and ×25.4), each with the correct match checked. If non-uniform fitting gives wrong matches, cut (c) down to uniform scale about the middle."
 },
 {
  "severity": "minor",
  "problem": "The shift formula in section 3 leaves out the turn, the unit and `off`. Followed literally, views land in the wrong place for any OBJ (Y up), any file not in mm, and any slanted front.",
  "evidence": "Frame::place is turn.apply((v - middle) * unit_mm) - off (model/mod.rs, impl Frame), so `middle` is in file units and file axes. The design says to shift by camera.flat(new_middle - kept_middle). Slice 1's moved-part test names no turn or unit.",
  "change": "State it as: d = kept.place(new.middle) + new.off, then shift by camera.flat(d), with cut_mm measured from the kept frame's origin. Run the moved-part and grown-part tests with an OBJ-style turn, a non-square turn and unit 25.4."
 },
 {
  "severity": "minor",
  "problem": "Slice 3 is too large for one reviewable PR. It holds id-preserving reshaping, point voting, edit detection, hatches, relation rules, pinning, crops and viewports, and the report. The least certain part, pinning, sits on top of all the rest.",
  "evidence": "Slice 3's work item is all of section 5, steps 1-8. The design's risks call set_constants \"untried with linked guides on model points\", and its comment reads \"For tests of what a constant does ... nothing else should rely on it\" (layers.rs:384-387).",
  "change": "Split it. 3a: curves, points, edited and deleted curves, undo and the report, refusing the update when a driving relation ties model and user geometry. 3b: hatches, relations and pinning, crops and viewports. Begin 3b with the test of pinning together with linked guides, so that a needed solver-tier change is found before anything depends on it."
 },
 {
  "severity": "minor",
  "problem": "A model line the user cut in two ends up drawn twice after an update, and the dialog does not say so. The design accepts this as a risk, but the leftover piece lies along the updated line or, worse, stays at the old size.",
  "evidence": "The design's risks: \"the other piece is left on top of it. The dialog names the curve but doesn't remove the piece.\" No slice 3 done-when item covers a cut line.",
  "change": "When an edited curve is to be overwritten, look for unrecorded curves on the same layer that lie wholly along its recorded shape, and list them as \"left over from your edit\". Add a test that cuts a model line, updates, and expects the piece to be named."
 }
]

## check.confirmed
[
 "add_to_document returns only counts, with nothing tying entities to views, and it re-centers on the model's box each time (model/mod.rs, Frame::new and add_to_document)",
 "A section's plane is a fraction of the depth, so it moves with the size (model/mod.rs, views())",
 "set_entity_kind keeps the id and drops only relations and annotations that no longer fit; delete prunes constraints, measurements, emptied fills, annotations and links (document/geometry.rs)",
 "commit_import skips the locked and held check and stops area fills becoming shapes (solve.rs; fills.rs make_shapes)",
 "set_constants replaces its previous set, sits beside links' guides, is neither saved nor undone, and its comment limits it to tests (layers.rs:384-398)",
 "The letter d is free among ids; older builds reserve ids found as strings in unknown tables, so spelling curves as e12 matters (document/mod.rs reserve_ids and spelled_id; carry.rs)",
 "Two optional tables with a v54.1 fixture and no version or reader bump follow docs/file-format.md section 1, rules 1-3",
 "A deleted model curve named in an unknown table makes a 54 build without this warn on saving (carry.rs merge)",
 "created_in_transaction exists and suits recording curves view by view (journal.rs:775)",
 "drift_solver::unmet exists and is public (drift-solver/src/lib.rs:1090)",
 "drift-edit already depends on drift-io, so slice 3 needs no Cargo change (crates/drift-edit/Cargo.toml)",
 "FileEvent::Opened carries an optional path, none on the web (drift-platform/src/lib.rs)",
 "The tiers claimed for slices 1-4 match .github/tiers.txt: drift-io, document.rs and import_ui.rs are gated, and drift-core is heavy",
 "Measured: a part moved on all three axes matches almost nothing in the kept frame (1 of 256 in steps 1 and 2), so re-centering is needed as a candidate"
]
