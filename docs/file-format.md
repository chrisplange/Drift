# The `.drift` file format: versions and stability

*2026-10-24, against `main` at 6a625ec (format 42, reader 42); format 43, reader 43 since 2026-10-27; format 44, reader 44 since 2026-10-29; Beta 1.6 ships format 44; format 45, reader 45 since 2026-11-15; Beta 1.7 ships format 45; format 46, reader 46 since 2026-11-22; Beta 1.8 ships format 46; format 47 (reader 46) since 2026-11-28; format 48, reader 48 since 2026-12-03; format 49, reader 49 since 2026-12-03; Beta 1.9 ships format 49; format 50, reader 50 since 2026-12-10; Beta 2.0 ships format 50; Beta 2.0.1 ships format 50; Beta 2.0.2 ships format 50; Beta 2.0.3 ships format 50; Beta 2.0.4 ships format 50; Beta 2.0.5 ships format 50; format 51 (reader 50) since 2026-12-21; Beta 2.0.6 ships format 51; format 52, reader 52 since 2026-12-23; format 53, reader 53 since 2026-12-23; format 54, reader 54 since 2026-12-23; Beta 2.0.7 ships format 54.*

A `.drift` file is UTF-8 JSON with one entity, constraint or record per line, so drawings
diff and merge cleanly. The reader and writer are in `crates/drift-io/src/lib.rs`; the
current version is `drift_io::FORMAT_VERSION`, and the oldest version that reads what this
build writes is `drift_io::READER_VERSION`. Coordinates are always millimetres
(`meta.units` is `"mm"`), whatever the display units.

Drift is heading for a paid release, and people will keep drawings for years. The format went
from 38 to 41 in two days in October 2026; this document sets the rules that keep that safe.

```json
{
  "format": "drift",
  "version": 54,
  "reader": 54,
  "meta": {"title":"Bracket","units":"mm","generator":"Drift 0.1.0"},
  ...
}
```

- **`version`** is the format of the build that wrote the file.
- **`reader`** (from 42) is the oldest format that reads the file correctly: the last breaking
  change. A build refuses a file only when its `reader` is above the build's own
  `FORMAT_VERSION`. A file without `reader` (everything before 42) counts its `version`, so
  those behave as before.

## 1. The policy

1. **Changes are additive by default.** A new feature adds an optional table (`"paths": [...]`)
   or an optional field on a record (`"order": -1`). Every new field is
   `#[serde(default, skip_serializing_if = ...)]`, so a drawing that doesn't use the feature
   writes exactly what it wrote before, and a file without the field reads as before.
2. **An addition doesn't bump anything.** Builds from 42 on pass over fields and tables they
   don't know, and keep them for saving (section 4). So an addition needs neither a
   `FORMAT_VERSION` nor a `reader` bump, only:
   - a fixture (`vNN.M.drift`, section 2) and the test of what it holds,
   - a line in the additions table in section 3.

   (`version` *may* still be bumped with an addition, to mark a release; `reader` must not
   be.)
3. **An addition must survive an older build's edits.** An older build keeps a newer field on
   a record it changes, and a newer table when it changes the drawing around it. So the newer
   reader must check what it added against the drawing, and drop or repair what no longer
   fits (a reference to a curve that was deleted, a count that no longer matches). If it
   can't, the change is breaking.
4. **Breaking changes bump `FORMAT_VERSION` and `READER_VERSION` together.** A change is
   breaking when an older build would read a newer file *wrongly*, rather than just without
   the new thing:
   - a field whose absence now means something different, or a value whose meaning changed;
   - a new kind of record in an existing table (a new entity `type`, a new relation, a new
     annotation kind) or a new value of an existing field: older builds refuse these (they
     can't place a record they don't know) and would rather say "please update Drift";
   - a renamed, retyped or removed table or field (as `variants` became `options` in 41);
   - a migration that must run;
   - an addition that can't meet rule 3.
5. **Nothing is renamed, retyped or removed in place.** If a table's meaning has to change, the
   new name is new, and `migrate` turns the old one into it (a breaking change, rule 4).
6. **Every breaking change comes with**
   - a line in the histories on `FORMAT_VERSION` and `READER_VERSION` (and in section 3),
   - the migration in `drift_io::migrate` (or a note there that none is needed),
   - a migration test: an old file opens, says what it should, and saves as the new version,
   - a fixture: `crates/drift-io/tests/fixtures/vNN.drift` (see section 2).
7. **Old fixtures are never edited.** They are what real builds wrote. If one stops opening,
   the reader is wrong, not the fixture.
8. **Readers check, writers don't guess.** Ids, references, numbers (finite, in range) and
   names are validated when a file is read; a bad file is refused with a message, never
   half-loaded. A file that Drift wrote must always open again.
9. **The layout is part of the format.** Top-level entries one per line, lists with one record
   per line, records written compactly by `serde_json` in a fixed field order: the typed
   `FileOut` in `crates/drift-io/src/lib.rs`, written through the one formatter in
   `crates/drift-io/src/layout.rs` (carrying data through lays merged files out with it too).
   The fixtures hold it byte for byte. A newer writer should keep it: carrying through
   (section 4) still works if it doesn't, since what this build compares is only ever its own
   writing, but records that an older build changes come back in this layout.

## 2. Fixtures and the tests that guard them

`crates/drift-io/tests/fixtures/` holds one small drawing (a room: walls drawn as one filled
shape, a hatched column, a door swing, an ellipse, a Bézier, dimensions driven by variables,
a measurement, a chair block placed twice with a filled seat, a parametric table block with two types, a copy of one of them and own values that
change it, a group, a note, a centre mark,
a text, an embedded font, a sheet with a view and a detail of it and lines, filled areas, symbols, a table and revision clouds on its paper, a project, a PDF underlay with a picture, the
drawing rules, an option of values and a whole-sketch option, a linked view with a guide for each kind of source) as each format version wrote it.

- `vNN.drift` is the drawing as format NN wrote it.
- `vNN.M.drift` (from 42 on) is the drawing after the M-th addition made at format NN, which
  didn't bump the version.

| Fixture | Written by | Shipped in |
|---|---|---|
| `v54.7.drift` | `drift-io` with two rooms (`rooms`), a tag on one and an area schedule (#805) | — |
| `v54.6.drift` | `drift-io` with a view that hides a text and a mark and has a line look its own way (`hidden_things` and `thing_looks` on a view, #805) | — |
| `v54.5.drift` | `drift-io` with `arrays` (#874) | — |
| `v54.4.drift` | `drift-io` with a section left out below a scale and labelled, an elevation way that names a placement, a detail's bubble, and a sheet note that reads a view (#805) | — |
| `v54.3.drift` | `drift-io` with a view template that a view follows (`view_templates`, and `template` on a view, #805) | — |
| `v54.2.drift` | `drift-io` with fields of the drawing's own, and a sheet in a group with a value of one (`sheet_fields`, and `set` on a sheet, #805) | — |
| `v54.1.drift` | `drift-io` with a tag on a door (`host` and `host_at` on a sheet note's leader, #805) | — |
| `v54.drift` | `drift-io` with a linked view, its links and their guides, a view's title set up, and named styles, one of them in metres, with a dimension that follows one to places and a step of its own, a view with a layer look and without text, a placement with its own crop and scale, a view locked and grouped with a note, openings with marks, a view that shows them and a schedule of the doors one by one, a placement in halftone grayscale and see-through, a sheet left out of exports and a pattern for files' names (#805) | Beta 2.0.7 |
| `v53.drift` | `drift-io` with more arrowheads and note frames, a head for each end of a dimension, a leader's `size` and `attach`, filled areas of a sheet's paper, symbols, a table and revision clouds on it, the order they are drawn in, a sheet left out of sheet indexes, the drawing's revisions with the sheet row that is one of them, and in the model a grid line, a level, coordinates, a slope, a jogged section and an elevation that looks three ways (#805) | — |
| `v52.drift` | `drift-io` with yes/no values that show or hide part of a block (#820) and lines drawn on a sheet's paper (#805) | — |
| `v51.2.drift` | `drift-io` with a viewport's `number`, and an `id` on every viewport placed | — |
| `v51.1.drift` | `drift-io` with a driving dimension on an opening's jambs (#777) | Beta 2.0.6 |
| `v51.drift` | `drift-io` with walls apart from sketch geometry (#313) | Beta 2.0.6 |
| `v50.5.drift` | `drift-io` with a sheet's title block `template` (#445) | Beta 2.0.5 |
| `v50.4.drift` | `drift-io` with a sheet dimension's `label_at` and `label_leader` (#780) | Beta 2.0.5 |
| `v50.3.drift` | `drift-io` with a dimension's `label_at` and `label_leader` (#780) | Beta 2.0.5 |
| `v50.2.drift` | `drift-io` with a parametric block's `limits` (#607) | Beta 2.0.2 |
| `v50.1.drift` | `drift-io` with the drafting style's `mark` | Beta 2.0 |
| `v50.drift` | `drift-io` with dimensions on a block copy's box middle and insertion point (#485) | Beta 2.0 |
| `v49.4.drift` | `drift-io` with a block fill's `under` | Beta 2.0 |
| `v49.3.drift` | `drift-io` with `display.text_size` (#645) | Beta 2.0 |
| `v49.2.drift` | `drift-io` with a block curve's `under` and a fill's `paper` | Beta 1.9 |
| `v49.1.drift` | `drift-io` with a view's `detail` | Beta 1.9 |
| `v49.drift` | `drift-io` with dimensions on block copies: `block_points`, a block's `curve_ids` (#485) | Beta 1.9 |
| `v48.drift` | `drift-io` with parametric blocks: a block's `sketch` and `sets`, a copy's `set` (#607) | — |
| `v47.2.drift` | `drift-io` with a text's `bold` and `italic` (#502) | — |
| `v47.1.drift` | `drift-io` with an opening's `jamb_depth` (#421) | — |
| `v47.drift` | `drift-io` with a fill's `last` (#464) | — |
| `v46.drift` | `drift-io` with `radial_gap` dimensions | Beta 1.8 |
| `v45.1.drift` | `drift-io` with `figures` (#439) | Beta 1.7 |
| `v45.drift` | `drift-io` with a sheet's own `annotations` (#432) | Beta 1.7 |
| `v44.2.drift` | `drift-io` with a dimension's `paper_label` | — |
| `v44.1.drift` | `drift-io` with `offsets` (#247) | Beta 1.6 |
| `v44.drift` | `drift-io` with `corner`, `midpoint_of` and `equal_distance` (#238) | — |
| `v43.1.drift` | `drift-io` with an underlay's `glyphs` (#205) | — |
| `v43.drift` | `drift-io` with `fix_x` and `fix_y` (#203) | — |
| `v42.2.drift` | `drift-io` with openings (W3) | — |
| `v42.1.drift` | `drift-io` with walls (W1) | — |
| `v42.drift` | `drift-io` with `reader` (tolerant reading) | — |
| `v41.drift` | `main` (b0a24e4, batch 3) | — |
| `v40.drift` – `v34.drift` | the last commit at each version | — |
| `v33.drift` | 55d9ee0 | Beta 1.4 and 1.5 |
| `v32.drift` | 9bdde61 | Beta 1.3 |
| `v31.drift` | 3365138 | Beta 1.2 |
| `v30.drift` | 7d333c9 | — |
| `v29.drift` | 77f492a | Beta 1.1 |

The newest fixture is made by `write_current_fixture` in
`crates/drift-io/tests/format_fixtures.rs` from `fixture_drawing()`. Each fixture up to 41 was
written by the Drift build of its day: that build loaded the next newer fixture, with that
version's additions taken out, and saved it. (Its strict reader refused anything it didn't
know, which checked the downgrade.) Versions before 29 never shipped; unit tests in `lib.rs`
still cover the migrations from 1, 17, 23–26.

`format_fixtures.rs` checks, for every fixture:

- it opens, with no notes, and with nothing carried through (this build knows all of it);
- the counts and key properties survive: entities, constraints, layers, variables and their
  expressions, fills (the hatch pattern, the solid colour, which fills follow a path), paths,
  rules, stack order, options and whole-sketch options, blocks and their fills, instances,
  groups, texts, annotations, sheets, views, underlays and their pictures, the font, the
  project, measurements, each from the version that added it;
- saving writes the current version, reads back equal, and saves again byte for byte; the
  current version's fixture saves exactly as it was read.

It also checks that:

- a fixture exists for the current `FORMAT_VERSION` (a breaking change without one fails CI
  with what to do);
- the newest fixture's `reader` is `READER_VERSION` (so raising `reader` needs a fixture);
- every fixture's name matches the `version` inside it, files from 42 on have a `reader` no
  higher than their version, and older ones have none;
- the newest fixture is exactly what the writer produces for `fixture_drawing()`. An addition
  that `fixture_drawing()` uses changes that, so it fails until the addition has its own
  fixture. An addition the drawing doesn't use passes, so **add every addition to
  `fixture_drawing()`**.

**When you add to the format** (rule 2): extend `fixture_drawing()` with the addition, run

```bash
cargo test -p drift-io --test format_fixtures write_current_fixture -- --ignored
```

which writes `vNN.M.drift` (the next M) beside the others, commit it, and add the addition's
check (gated on the fixture) to `every_fixture_opens_keeps_its_contents_and_saves_as_current`.

**When you make a breaking change** (rule 4): bump `FORMAT_VERSION` and `READER_VERSION`, run
the same command (which then writes `vNN.drift`), and add the migration test.

`tests/newer_files.rs` checks the other direction: a file from a newer Drift (the current
fixture with unknown tables and fields added on many kinds of record, nested ones too) opens,
saves unchanged byte for byte, keeps its unknown fields on an edited record, warns when a
record that had some is deleted, warns when unknown data names a record that was deleted and
never hands that id out again, lays out an unknown table written another way as files are
laid out, and is refused when its `reader` is newer.

## 3. What each version added

From the history on `FORMAT_VERSION` and `migrate` in `crates/drift-io/src/lib.rs`. Unless a
migration is named, the change was additive and older files read unchanged.

| Version | Added |
|---|---|
| 1 | Entities only (M1). |
| 2 | `constraints` (M2). Migration: a v1 file gets an empty `constraints`. |
| 3 | Diameter, horizontal/vertical and point–line distances; a dimension's `label` offset (M3). |
| 4 | Tangent, concentric, coradial, collinear, point-on-curve and symmetric relations; `driven` dimensions (M4). A `driven` dimension's `value` is what it last measured, and never 0 for a length: every build refuses a file with one. One that measures 0 keeps its last value, so a reader wanting the reading measures the geometry. |
| 5 | `display` units, `variables`, a dimension's `expr`, `measurements` and `variants` (M5). |
| 6 | `layers`, `current_layer`, and an entity's `layer`, `color`, `weight` (mm) and `linetype` (M6). The first layer is `l0`: what has no `layer` is on it, and a file that doesn't list it has it as layer "0" (a drawing with nothing but a plain layer 0 writes no `layers`). Since #423 a new drawing's `l0` is named "Layer 1" and is listed; no version change, as a layer's name was always free. |
| 7 | `drafting` (the dimension style), `fills` (solid and hatch), `annotations` (notes, centre marks, callouts, ordinates), a dimension's `prefix`, `suffix` and `tol` (M7). |
| 8 | `sheets` (paper, scale, view, title block, revisions) (M8). |
| 9 | `groups`. |
| 10 | `blocks` and `instances`. |
| 11 | A layer's `fill` colour. |
| 12 | `underlays` (M8.5). |
| 13 | `ellipse` entities. |
| 14 | `bezier` curves and `smooth` relations. |
| 15 | `texts` (M9). |
| 16 | The `modern` title block. |
| 17 | Sheet flags. |
| 18 | A sheet's `views` (before, a sheet had one view in its own fields; read as such). |
| 19 | `fonts`, and a text's `align`, `spacing` and `wrap`. |
| 20 | The drafting style's `color`. |
| 21 | `shown` (where dimensions and annotations show), a dimension's `below` and `text`. |
| 22 | A block's `fills`. |
| 23 | A layer's `snap`; layers are listed in draw order. |
| 24 | Notes have any number of `leaders` (with a `bend` or `bulge` and a shoulder) and a text style. |
| 25 | A sheet's `colours` (greyscale, black & white). |
| 26 | `styles` (a dimension's or annotation's own settings over the drafting style). |
| 27 | `views` are the model's (a named crop at a scale), placed on sheets by `viewports`. Migration on read: a sheet's own views become model views. |
| 28 | A view's `hidden_layers`. |
| 29 | A section or elevation mark's `view`. *(Beta 1.1)* |
| 30 | The `project` the sheets share, a sheet's `status`. Migration on read: a title or company every sheet shares becomes the project's. |
| 31 | A `shown` entry's `views` (drawn in those views only). *(Beta 1.2)* |
| 32 | A view's `construction`. *(Beta 1.3)* |
| 33 | An underlay's `images` (pictures from a PDF page). *(Beta 1.4, 1.5)* |
| 34 | A dimension's `ext` (extension line starts set by hand). |
| 35 | A sheet's `title_block` can be `blank`; `none` stays the border without a title block. |
| 36 | A block's `profile` flag (for the Blender profiles file). |
| 37 | A fill's `divided` (an edit left it covering more than one area). |
| 38 | `paths` (curves drawn as one shape) and a fill's `path`. |
| 39 | `rules` (how closed areas and fills behave, the gap tolerance). Migration: an older file reads with the defaults, and `Metadata::older_rules` tells the app to apply its own preferences, which is where the rules lived before. |
| 40 | `stack` (where curves stack among their layer's fills) and an underlay's `layer` and `order`. |
| 41 | `variants` become `options`, holding values or a whole `sketch` (a Drift file of its own, leaving out the sections it has the `same` as the drawing); a block fill's `"path": "shape"`. Migration: `variants` are renamed `options`. |
| 42 | `reader` (the oldest version that reads the file). Reading passes over what it doesn't know and keeps it for saving (section 4). No migration. Older builds refuse 42 files with "please update Drift" (they were strict, so they couldn't read a `reader` field anyway). |
| 43 | `fix_x` and `fix_y` relations: a point's x or y alone held where it is (what Fix pins of a point something else partly holds, #203). Breaking (a new relation type), so `reader` is 43 too. No migration. |
| 44 | Three relations a fillet or chamfer uses to keep what was measured to its corner and along its sides (#238): `corner` (`point`, curves `a` and `b`: the point held where the two lines, or circles of arcs, cross; the sharp corner the fillet or chamfer cut off, kept as a construction point), `midpoint_of` (`point` midway between points `a` and `b`: a midpoint relation on a side that was cut short, still from corner to corner) and `equal_distance` (the distance from `a` to `b` equal to the one from `c` to `d`: an equal-length relation on such a side). When both of a `corner`'s curves are deleted, the point goes with them, as a sharp corner's point goes with its curves, along with what was measured to it. When only one is deleted, the relation goes and the point stays only if something else names it. Breaking (new relation types), so `reader` is 44 too. No migration. *(Beta 1.6)* |
| 45 | A sheet's own `annotations` (#432): notes, leaders and dimensions placed on the sheet in paper mm, shown nowhere else, and a viewport's `id` (`r5`: what those annotations name it by; a sheet can hold the same view twice, so the view's id isn't enough; written only once something is tied to it). A `note` has its `text`, `at` (the text's middle on the paper), the text style fields a model note has, and `leaders`: each a model note's `leader` record plus an optional `port`. With a `port` the leader's `to` means what it means in the model (`point`, `curve` and `t`, or `at` as a fixed model point), seen through that viewport; without one, `at` is a paper point. A `dimension` has its `port`, a `measure` (a dimension's `type` and the entities it is on, as a constraint names them, with no value: the label shows what the geometry measures), its `label` (offset from its anchor in paper mm) and the `prefix`, `suffix`, `tol`, `below` and `text` a model dimension has. Either may have a `style` (its own settings over the drafting style, as a `styles` record without `of`). It is never among `constraints`, so nothing solves for it. **Breaking, so `reader` is 45 too.** The fields themselves are additions a 44 build would pass over and keep, but the addition can't meet rule 3: a 44 build knows viewports only by their place in the list, so after it takes one view off a sheet and puts another on, the `id` it kept sits on the other view, and the sheet's dimensions and leaders are tied through the wrong view with nothing for the reader to tell (found in review with a real 44 build); reordering sheets in a 44 build would also leave a sheet's notes on another sheet. So a 44 build refuses a 45 file with "please update Drift". Reading still checks each annotation against the drawing, as the app itself keeps them: one naming a viewport the sheet doesn't have (or whose id two viewports share: the later loses it), an entity that isn't there, or geometry of a kind it can't measure (a radius of a line) is repaired (a dimension goes, a note keeps its text and loses that leader), the reader says so in its notes, and the next save writes the sheet repaired. A malformed record (an unknown `type` or `measure`, a non-finite number, a place more than 100 m from the paper's origin, a leader to geometry without a `port`, an id used twice) is refused. No migration: older files have neither field. *(Beta 1.7)* |
| 46 | `radial_gap` dimensions: the gap between two concentric circles or arcs, `b`'s radius less `a`'s (always positive), in `value`. `a` is the inner one and `b` the outer: when the dimension is added (or read), the smaller as drawn becomes `a`, whichever was picked first. Drift adds a `concentric` relation with it when nothing yet holds the two centres together. A sheet's own dimension can measure one too (`"measure":{"type":"radial_gap",…}`). Breaking (a new relation type, which a 45 build refuses), so `reader` is 46 too. No migration. *(Beta 1.8)* |
| 47 | A fill's `last` (#464): the shape a lost fill (one whose outline an edit opened) last had, so it shows the same, marked lost, once the drawing is opened again; before, it showed only until the drawing was closed. `outer` is its outline (counter-clockwise) and `holes` the loops inside it (clockwise), each a list of edges: a line `[ax, ay, bx, by]` or an arc `[cx, cy, radius, start, sweep]`, its angles in radians (a kept shape, read back bit for bit, not an angle the user typed). `curves` are the curves that moved with it, `crossed` says it was kept whole across curves that cross it, and `parts` is how many areas a `divided` fill covered (both left out when false or 0). Written only for a fill that is lost when the drawing is saved (for a shape's fill shown closed across its gap, the shape it had when last closed, which it shows if the outline opens in a second place); a fill found again drops it at the next save. The editor that opens the drawing takes it out of the drawing and keeps it itself, so copies, blocks, options and the clipboard never carry it. Reading refuses an edge that isn't 4 or 5 finite numbers, an arc whose radius isn't positive, or an empty loop. An addition (rule 2): an older 46 build passes over it and keeps it, so `reader` stays 46; the version is bumped to mark it. Rule 3: reading lets go of `curves` an older build deleted. An older build that finds the fill's area again leaves the field, which then goes unused (a fill that is found shows its area) and is dropped at the next save; one that edits the fill's curves while it stays lost leaves the last shape this build saved, which is still the shape it last had when this build looked. Deleting one of its `curves` in a 46 build makes that build's save warn (unknown data naming a deleted record, section 4). No migration. |
| 48 | Parametric blocks (#607). A block's `sketch`: how it was drawn, as a Drift file of its own (as a whole-sketch option's is), holding only its curves as entities in block coordinates, the relations and dimensions among them, and the variables their formulas use. The block's `items` are that sketch's curves, in entity order (each curve, and each point no curve stands on). A block's `sets`: the block drawn with other values, each `{id, name, base, order, values, items, fills, failed}`. `id` is a number from 1 (0 means the block as drawn and is never written). A set with a `name` is a **type** (a bed's "Queen"): `values` (a variable id of the sketch → its expression) says each variable it sets, which is every one that is a plain value in the sketch, so the block as drawn can change without it; `order` is its place in the block's list of types (left out for 0; ties by id). A set without a `name` is one copy's **own values**: `base` is the id of the type they change (left out: the block as drawn) and `values` only those that differ from it. `items` and `fills` are the block's curves and fills with the values the set is drawn with (its type's and its own), one for one with the block's `items`. `failed` is why the sketch couldn't take those values when it or they last changed (left out when it could); `items` are then the last that could be drawn. A copy's `set`: the id of the set it shows (left out: the block as drawn). Sets are solved when they are made or the block is edited, and kept: opening a file solves nothing. Reading passes over `sets` on a block without a `sketch`, a value of a variable the sketch doesn't have, a `base` on a type or one that isn't a type of the block (the values change the block as drawn), and a copy's `set` its block doesn't have (the copy shows the block as drawn). **Breaking** (rule 4, an addition that can't meet rule 3): a 47 build would keep `sketch` and `sets` on a block whose curves it edits, leaving a sketch that is no longer the block drawn and sets drawn from it, with nothing to tell; so `reader` is 48. No migration: a block without a `sketch` is a block as before. |
| 49 | Dimensions on block copies (#485). `block_points`: the ids dimensions (the model's, pinned measurements, and sheets') name a copy's geometry by, each `{id, copy, curve, spot}`. `id` is an entity id that no entity has; `copy` is the placed copy; `curve` is the lasting id of a curve of its block; `spot` is `curve` (the curve itself, or a lone point), `start`, `end`, `centre`, `major`, `minor`, `handle1` or `handle2` (a point of it, as the block is drawn: a mirrored copy's arc keeps which end is which). Only those something measures are written, with the points of the curves among them. A block's `curve_ids`: each curve's lasting id, one for one with `items` (left out while each is its place in the list), kept when the block is edited so that what is measured stays what it was; a curve new to the block gets an id none had. Reading passes over `curve_ids` that don't fit the curves. A dimension on these is always driven, whatever the file says; one whose copy or curve isn't there (or can't be measured so) is dropped with a note, and the file opens. **Breaking**: a 48 build refuses a dimension on an id that is no entity; so `reader` is 49. No migration: a block without `curve_ids` has its curves' places as their ids. *(Beta 1.9)* |
| 50 | Dimensions on a block copy's box and insertion point (#485). A `block_points` record can name a point of the copy itself, with no `curve`: `spot` `corner1` to `corner4` (its box's corners: lower left, lower right, upper right, upper left), `side1` to `side4` (the middles of its sides: bottom, right, top, left), `box_centre`, or `insert` (the copy's insertion point). The box is the extent of the copy's curves as placed, square to the drawing (the box snapping offers), so it follows the copy, its block and its turn. A `curve` given with one of these is passed over; a curve's `spot` with no `curve` is refused. **Breaking**: a 49 build refuses a `spot` it doesn't know; so `reader` is 50. No migration. |
| 51 | Walls and openings solve only with each other (#313). A wall end's `against` (the sketch curve it stopped on) is gone: read from an older file it is passed over with a note, and the end stays where it is. No point is used by both a wall's centreline and sketch geometry, and no driving relation or dimension names both: opening a drawing (any version, since an older build can tie them again) splits shared points in place, removes such relations and makes such dimensions references, and says how many. Nothing in the layout changed, and an older build reads the file as it is, so `reader` stays 50. |
| 52 | Yes/no values that show or hide part of a parametric block (#820). A variable's `kind` can be `yes_no` (its expression `1` or `0`, or a formula: anything but zero is yes). `shown_when` (a table beside `stack`) lists the curves a yes/no variable shows in a block made of them: `{"id": "e7", "variable": "v2"}`, with `"not": true` for a curve shown while the variable says no. A block's sketch has it for the block's curves; in a drawing it says what a block made of those curves will do, and does nothing there. A block's fill has `shown_when` of its own (`variable`, `not`), naming a variable of the block's sketch. A block's curve (an `items` record, the block's own or a set's) or fill that the values hide is `hidden`: it keeps its place, so `items` stay curve for curve with the sketch, and is not drawn, picked, snapped to, printed or exported; a hidden curve bounds no fill, and a fill whose outline has a hidden curve is hidden with it. Hiding comes after the solve: a set's curves are where the sketch puts them whatever is hidden. A condition by a variable the file doesn't have is passed over, and so is `hidden` in a block without a sketch (rule 3). **Breaking**: a 51 build would draw and export what is hidden, read a `yes_no` variable as a length, and write a block's sketch again without `shown_when` when the block is edited; so `reader` is 52. No migration: a block from before has no yes/no values and hides nothing. **Also in 52: lines drawn on a sheet's paper (#805)**: a new kind in a sheet's `annotations`, `"type": "line"`, all in paper mm and tied to nothing in the model. Its shape is one of: `points` (two or more `[x, y]`, with `closed` when the last joins the first; three or more to close), or `center` and `radius` (a circle), or those with `from` and `to` (an arc: its angles in radians, anticlockwise from `from` to `to`, y up; each within ±1000; `from` equal to `to` is a whole turn). Its pen: `weight` (mm, read to the nearest weight Drift has, as a layer's), `linetype` (as a layer's; absent: continuous; `none` is refused), `color` (`#rrggbb`; absent: the ink's own). `start` and `end` are the heads at its first and last end (`arrow`, `open`, `dot`, as a leader's `end`; absent: none), kept only on a shape with two ends. A record that mixes two shapes, has too few points, more than 10,000 points or points all in one place, an arc angle beyond ±1000 radians, a radius that isn't above zero, or a number that isn't finite or is more than 100 m from the paper's origin is refused. **Breaking**: a 51 build refuses a kind of sheet annotation it doesn't know; so `reader` is 52. No migration: no older file has one. (The rest of issue 805's sheet work is in 53.) |
| 53 | The sheet work of #805 that shares one number; what else it adds is listed here as it lands. More heads and frames: `arrow` (in `drafting`, a `styles` record and a sheet annotation's `style`) can be `heavy_tick`, `open_dot`, `box`, `triangle`, `loop` or `none`; a leader's `end` and a sheet line's `start` and `end` can be `tick`, `heavy_tick`, `open_dot`, `box`, `triangle` or `loop`; a note's `frame` can be `circle`, `hexagon`, `slot` or `triangle`. A style record's `arrow_far` is the head at a dimension's second end, left out where it is the first one's (never in `drafting`). A leader's `size` is how big its end is (paper mm, above 0; left out: the note's arrow size), and `attach` is where it meets the text: `middle`, `bottom` or `underline` (left out: the first line's middle). Filled areas of a sheet's paper: a new kind in a sheet's `annotations`, `"type": "region"`, all in paper mm. Its shape is `points` (three or more, always closed, not all on one line) or `center` and `radius`; `fill` is a record of its own with a `type` (`solid`, `paper`, which hides what is under it, or `hatch`) and, each left out at its usual value, `pattern`, `scale`, `angle`, `origin`, `background`, `color`, `opacity` and `weight`, as a wall's poché has them (a `model` flag is passed over: a pattern has one size on paper); `outline`, if its edge is drawn, has `weight`, `linetype` and `color` as a sheet line's. Without a `color` a solid is grey and a hatch the ink's. An unknown fill type, a scale that isn't above zero, a negative weight, or a place more than 100 m from the paper's origin is refused; an opacity is brought within 0 to 1. Symbols on a sheet's paper: `"type": "symbol"` in a sheet's `annotations`, with a `kind`, `at` (paper mm), `angle` (degrees anticlockwise, left out at 0) and what that kind has: `north_arrow` its `size`; `scale_bar` the `port` whose view's scale it shows and its `length` (the longest it may be: its divisions are worked out, not written); `break_line` its `length`; `block` the `block` it draws and its `scale` (paper mm to a mm of the block). A kind that is unknown, lacks what it has or has another's is refused, as is a size, length or scale that isn't above zero. A scale bar whose viewport is gone, or a symbol whose block is, is dropped with a note. Tables on a sheet's paper: a kind `"type": "table"`, `at` its top left corner with its title (paper mm). `source` is always written: `typed`, or `sheets` (a sheet index), `revisions` or `views`, whose rows are worked out from the drawing and never written. `columns` (1 to 40) are left to right, each a `width` (2 to 1000 mm), the `key` of what it shows (left out in a typed table, where a column has none) and a `title` where its heading isn't the source's own. `rows` (up to 1000) are the typed ones, each a text for every column: all of a typed table, and after the drawing's in the others. `title`, `rows` and `height` (the text's, 0.5 to 100 mm) are left out when empty or unset, and `header` is written only when false. **Kept, not refused**: a build that reads 53 keeps the sources `openings`, `blocks`, `areas`, `keynotes`, `patterns`, `line_types`, `layers` and `block_types`, which are set aside for later, drawing "Needs a newer Drift" in place of their rows, and keeps a column `key` it doesn't know, drawing it empty; so rows for one of those sources, or a new column key, can come later without a breaking change. Any other `source` is refused, as is a table with no columns, a row not as long as `columns`, a number out of range, a text over 2000 characters, or in a table that isn't typed a column with no key or a key twice. `columns` has no ids: a build that reads 53 carries the fields it doesn't know on a column by the column's `key`, wherever it is moved to, and by its place in a typed table, whose columns have none; there, one that adds or takes out a column loses them, and says so on saving (section 4). On the sheet itself, `"listed": false` leaves it out of those lists; it is written only when false. Revision clouds: a kind `"type": "cloud"` in a sheet's `annotations`. `points` (3 to 1000) are its corners in order: model mm seen through the viewport `port`, or paper mm without one. `issue` is the drawing's revision it is for (left out for none), `tag` the middle of its tag, in paper mm from the first corner as that lies on the paper (left out for none), and `arc` how long its scallops are (1 to 100 mm). Corners all in one place, a number out of range or not finite, or a paper corner or tag more than 100 m out is refused; a cloud whose viewport is gone goes, and one whose revision is gone stays without it, both with a note. A sheet shows a row for the revision of each cloud on it: that is worked out, never written. The drawing's revisions: `issues`, first to last, one record each: `id` (`j40`), `rev`, and `date`, `description`, `by`, `to` (who it was issued to), `issued` (its text and clouds are locked in Drift) and `clouds` (how much of its clouds the sheets draw: `tag`, or `hidden`; any other value is refused), each left out when empty, false, or while its clouds are drawn whole. A row of a sheet's `revisions` that is one of them has its `issue` (the entry's `id`); its own text is still written in full, and is the entry's. A row whose text isn't its entry's (a build that doesn't know the list changed it), or whose entry isn't there, is read as the sheet's own with the text it has, and the file says so. A title block or a sheet note may name the fields `{rev_date}` and `{rev_description}`: a build that doesn't know them prints them as written. A sheet's `order` lists its annotations in the order they are drawn, the undermost first, written only when it isn't the usual one (regions, then tables, then lines, symbols and clouds, then notes and dimensions, each in the order made). An id that isn't on the sheet, or is there twice, is let go; one it doesn't list goes just under the lowest of a kind usually drawn over its own. Marks in the model: a new kind in `annotations`, `"type": "grid"`, makes a line a grid line: `line` (a line; anything else is refused), its `name`, `heads` (two flags: a bubble past the line's first end, and its second) and `shift` (how far each bubble is set to one side, in paper mm to the left of the line's direction, up to 500 either way; left out when neither is). `"type": "spot"` is a level, coordinates or a slope: `at` where it is, as a leader's `to` is; `reads` (`level`, `coordinates` or `slope`; any other is refused); `from`, the point the first two are measured from (left out: the drawing's origin; not a point: refused); `show`, how a slope is written (`percent` or `degrees`; left out: a ratio); `label`, where its text stands from there in paper mm, up to 10,000 each way; and `prefix`, `suffix` and `text`, which is written in place of the value. The value is worked out, never written. A slope on anything but a line is refused. A `section` mark can have `via`, the corners its cutting line goes through from `a` to `b` (up to 50 model points), and an `elevation` mark `more`, the other ways it looks (up to 3), each a record of its own with the mark's `angle`, `label`, `sheet` and `view`; both are left out when empty, more than that is refused, and a `view` that isn't there is let go, as the mark's own is. **Breaking**: a 52 build refuses a head, a frame or a kind of annotation it doesn't know, on a sheet or in the model; so `reader` is 53. No migration: a leader or a note without them is drawn as it was. |
| 54 | Linked views ([linked-views-design.md](linked-views-design.md)). `linked_views`: a drawing made against another part of the drawing, each `{id, from, to, reach, mark, near, depth, crop, auto}`. `from` is where its source is looked at from (`at`, and `along`, the unit direction of the looker's right); `to` is where that point is drawn and the way its right runs there; `reach` is where a guide starts and ends, from the line through `to` along it, to its left; `mark` is the section or elevation mark it was made from, if any; `near`, `depth` and `crop` are its range, from `from` along the look and along `along`; `auto` says that the range makes guides of its own. `links`: what in a view follows what, each `{id, view, source, auto, guide}`. `source` names what is followed by what lasts, as a string: `point:e12`; `jamb:o2.1.left`; `edge:e5.right` (the edge of a circle, arc or ellipse to the looker's right); `vertex:x3.e4>` (the point offset x3 made opposite point e4 of its source); or a wall's corner, spelled as in `walls` but with each end named by its centreline curve and point, `pair:e7@start:e1>\|e8@end:e2<` (the grammar is in `crates/drift-io/src/links.rs`). `guide` is its line, then the line's points at the start and end of `reach`: ordinary construction geometry, which nothing but the link moves. A `source` that names something deleted is no fault: its guide stays where it was, broken, and that id is never handed out again. A `guide` with a part missing is made again on opening; one that isn't a line between its two points, or is something else's, is refused. A viewport's title, set up (optional fields on a `viewports` record, additions by rule 2 that share 54 as it isn't out yet): `title_offset`, how far it is from its usual spot in paper mm; `title_text`, shown in place of the view's name; `title_rule`, the rule's length (above 0 to 1000 mm; left out: it fits the text); `title_bar`, a scale bar; and `title_references`, the sheets that refer to the view, which are worked out and never written. Each is left out at its usual value. An offset more than 100 m or a length out of range is refused. Named styles (additions by rule 2 that share 54 as it isn't out yet): a list `named_styles`, each with an `id` (`h…`), a `name`, a `look` (what it sets over `drafting`, spelled as a `styles` record's settings are) and, for a style for notes and only for one, a `note` (`align`, `frame`, `mask`, `bold`, `italic`, `height`, spelled as a note's); and `named` in a `styles` record or a sheet annotation's `style`, the style it follows. What follows a style has its settings written out all the same, so a build that passes the style over draws it as it is; one named that isn't in the file, or is for the other kind, is let go of. How a value is written (additions by rule 2 that share 54 likewise), in a `styles` record, a named style's `look` and a sheet annotation's `style`: `unit` (spelled as `alt_units` is), `decimals` (0 to 8; of an angle too, or of its seconds), `round` (the step in mm a length is written to, above 0) and `angles` (`decimal` or `dms`: degrees, minutes and seconds). Left out, the drawing's units say, and a build that passes them over writes the value so; one that can't be read is passed over. How a view has layers look (additions by rule 2 that share 54 likewise), in a `views` record: `layer_looks`, each with its `layer` and any of `color`, `weight`, `linetype` (spelled as a layer's own; never `none`) and `halftone`, for what is not as the layer has it; and `fills` and `texts`, written `false` where the view leaves out fills and hatches, or the model's text. A look for a layer that isn't in the file is let go of. A build that passes them over draws the layers as they are, and everything. A placement's own crop and scale (an addition by rule 2 that shares 54 likewise): `framing` on a sheet's `viewports` record, with `scale`, `center`, `size`, `dimensions` and `notes`, and `view`, the view it was made for. A build that passes it over shows the view's own crop and scale; if it has put another view in that place, the framing no longer names it and is let go of. A scale or size that isn't a positive number is refused. What is locked and grouped on a sheet (additions by rule 2 that share 54 likewise): `locked`, a list of ids, and `groups`, a list of such lists, on the sheet, naming its viewports (`r5`) and annotations (`a7`). What names nothing on the sheet, or is in a second group, is let go of, and so is a group of fewer than two. A build that passes them over moves everything by itself. Openings' marks and schedules (additions by rule 2 that share 54 likewise): `mark` on an opening (at most 16 characters; one that is blank or longer is let go of with a note, and two may be the same), `opening_marks`, written `true` on a view that shows them, and on an `openings` table `only` (`doors` or `windows`; left out for all, and one not known lists all) and `each`. Tables of `openings` and `blocks`, reserved in 53, are filled. A build that passes the marks over makes openings without one, which get theirs when marks are next shown. How a placement prints (additions by rule 2 that share 54 likewise), on a sheet's `viewports` record: `colours` (a sheet's own keys, for one that isn't as its sheet; one not known is refused, as a sheet's is), `halftone` and `clear`, each written only when set. A build that passes them over prints the view in the sheet's colours, on paper of its own. What is exported (additions by rule 2 that share 54 likewise): `exported`, written `false` on a sheet left out of exports, and `file_names` in `project`, the pattern files of single sheets are named by (left out for `{number} {name}`). A build that passes them over exports every sheet. Linked views are what is breaking (`reader` is 54): a 53 build would take a guide for a free line and could move it, and what is drawn on it, off its source. No migration. |

### Additions without a bump (from 42)

Additions made since 42 (rule 2), each with its `vNN.M.drift` fixture. Older builds from 42 on
read these files, pass over the addition, and keep it when they save.

| Fixture | Added |
|---|---|
| `v42.1.drift` | `walls` (runs of wall: centreline path, thickness and expression, justification, poché, layer, ends with their joins, and what each made, by key) and `property_dims` (a wall's thickness dimension). The faces, corners, outline paths and pochés walls make are ordinary `entities`, `paths` and `fills`, so an older 42 build shows them as plain geometry and keeps the tables when it saves; opening the file again repairs what it edited (`docs/walls-design.md` §2.6). |
| `v42.2.drift` | `openings` (doors, windows and cased openings in walls: the wall and segment, `from` and `offset` (or centred), width and its expression, leaf, height, the symbol's library family and type, hand, facing, layer, and the symbol's `curves` and `points` by key) and `rules.size_set` (the drawing's door and window size set; unset: by its units). The cut is the wall's own faces (keyed by the new station spelling `jamb:o2.0` and part `J`), and the symbol is ordinary entities, so an older 42 build shows both as plain geometry. A 42 build from before openings that has walls refuses a `walls` table naming a jamb key (no release before Beta 1.6 reads walls). |
| `v43.1.drift` | An underlay's `glyphs`: its text as the closed outlines of its letters, in the underlay's own coordinates like `prims` (#205). Drawn with the underlay's curves, not snapped to. An older 43 build passes over it (the underlay shows without its text) and keeps it when it saves. |
| `v44.1.drift` | `offsets` (#247): an offset as one object: its `source` (the chain's curves in travel order), `side` (`left` or `right` of travel; for a whole circle or ellipse `left` is outward), `distance` and its expression, and what it made by key (`curves`: `e12.0` the first offset curve of source curve e12, `bridge:e12` the bridge across the corner after it; `points`: `start:`, `end:`, `h0:`, `h1:` of a piece). Its pieces are ordinary `entities`, so an older 44 build shows them as plain geometry and keeps the table when it saves; opening the file again repairs what it edited (as walls, `docs/walls-design.md` §2.6). A `property_dims` record may now show an offset's distance (`of: "distance"`, naming the `offset`; a wall's names its `wall` as before). A build from before this addition would refuse such a record, as a 42 build from before openings refuses a jamb key. No release before Beta 1.6 reads `property_dims` at all: Beta 1.5 (v0.1.0-beta.1.5, 2026-10-20) writes format 33 and refuses any newer file outright; `walls` and `property_dims` came with #176 (2026-10-26, fixture `v42.1`) and the tolerant reader with #166 (2026-10-25), both after it. So no released reader refuses it; Beta 1.6, the first release with any of these, reads it. |
| `v44.2.drift` | A dimension's `paper_label`: its label's offset from its anchor in paper mm, as it is now kept, so the label sits the same distance from what it measures on every sheet whatever the view's scale. `label` is still written beside it, in world mm at the drawing scale (`paper_label` × the drafting `scale`), as older builds read it. Reading, `paper_label` is used when `label` agrees with it (within 1e-6 mm); otherwise, or without `paper_label`, the file was written (or the label since moved) by an older build, and `label` is read at the scale its sheets print it at: that of the first view placed on a sheet (in sheet order, then the sheet's own order) that draws it (it shows dimensions, the dimension is shown on sheets and in that view, not every curve it is on is on a layer the view hides, and a point it measures is inside the crop), else the drawing scale. So an older drawing's sheets look as they did. An older 44 build reads `label` as before and keeps `paper_label` when it saves. |
| `v45.1.drift` | `figures` (#439): which shape, as it was drawn, each curve with two ends (line, arc, elliptical arc, pen curve) is in, one record per figure: its `id` (`d3`, below 2³¹) and its `curves`. Tab chains curves joined end to end only within one figure, so shapes drawn separately stay separate where snapping made them share corners. A drawing operation makes a figure of the new curves joined end to end; it joins an existing shape only where it meets one of that shape's open ends (a path continued from its end). Pieces of a curve (split, the far side of a trim) stay in its figure; a fillet or chamfer joins the two curves' figures; a trim joins the trimmed curve's figure with a cutting curve's only where the trimmed end takes that curve's end point; merging two open ends into one point joins their figures. Curves in no figure (every curve of an older file, and curves an older 45 build draws) count as one figure together: they chain with each other as Tab did before, and not with curves in a figure, so an older drawing behaves as it always did; a new shape that continues one of their chains from its open end takes that chain into its figure. Applying a whole-sketch option puts its curves back in the figures they had. Reading passes over a curve that is no longer there or no longer has two ends (an older 45 build deleted or changed it: rule 3); a malformed or too large id, a figure id used twice or a curve in two figures is refused. An older 45 build passes over the table and keeps it when it saves. What it draws meanwhile is in no figure, so it chains with the drawing's other figureless curves; what it trims or splits keeps the figures it had, so the remains of two shapes it trims against each other stay two shapes, and a piece it splits off is figureless and chains apart from the rest of its shape. Nothing is read wrongly; Tab just chains differently there until those curves are redrawn or joined. |
| `v47.1.drift` | An opening's `jamb_width` and `jamb_depth` (#421): a door's frame at each side of the cut, its face width along the wall and its depth across it, in mm, each written only when set in the Inspector (absent: the face fills the space between the cut and the leaf, and the depth is the wall's thickness). The frame is drawn with the door's symbol, as the symbol's own curves (`curves` and `points`), so a file opens without regenerating; doors saved before this get their frames when their symbol is next regenerated. Reading refuses a value that isn't finite or is below 0. Rule 3: an older build passes over both and keeps them; if it regenerates the door's symbol it draws it without frames, and this build draws them again the next time it regenerates the symbol. No migration. |
| `v47.2.drift` | A text's `bold` and `italic` (#502): the whole text set bold (the font's bold face where the drawing or this computer has one, else its own letters drawn heavier) and slanted (an oblique of its letters). Each is written only when true; a text without them reads as upright and regular, as before. An older 47 build passes over both and keeps them on a text it edits, showing the text regular and upright meanwhile; nothing names another record, so rule 3 has nothing to repair. |
| `v49.1.drift` | A view's `detail`: what makes it a detail of another view. `parent` (the view it was called out from; absent: that view is gone and the detail has no callout), `label` (its letter), `shape` (`rectangle`, or absent for a circle) and `angle` (where the letter sits round the outline, radians counter-clockwise from +x). The callout on the parent isn't written: it is worked out from the detail's crop, and drawn where the detail is on a sheet. An older 49 build passes over it (the detail is a plain rectangular view with no callout) and keeps it when it saves. Rule 3: if that build deleted the parent, or a view names itself, reading clears `parent` and the detail stays; a circle whose crop it made other than square is read as the square of its shorter side. |
| `v49.2.drift` | A block curve's `under` (in a block's `items` and its sets'): the curve is drawn beneath the block's fills and bounds none of them (a chair tucked under a table top). And a fill's `paper`: a `solid` fill that is opaque and in the paper's own colour (the canvas's background on screen, white in print), hiding what it covers. Each is written only when true. An older 49 build passes over both and keeps them (a block item's field while the block's list of curves keeps its length): it draws the curve over the fill, and the fill as a translucent solid one. Rule 3: neither names another record, so there is nothing to repair; an older build that reordered a block's curves without changing their number would leave `under` at its old places (Drift writes them in sketch order, which Edit block keeps). |
| `v49.3.drift` | `display.text_size` (#645): the unit the drawing's paper text sizes (drafting text height, a note's size, the Text tool's height) are shown and typed in: `in`, `mm` or `pt`. Absent, it follows the drawing's length unit (inches for an imperial drawing, millimetres for a metric one), so an older file needs no migration. The sizes themselves are still paper mm. A value this build doesn't know is read as absent. An older 49 build passes over it and keeps it when it saves; it names no other record, so rule 3 has nothing to repair. |
| `v49.4.drift` | A block fill's `under` (in a block's `fills` and its sets'): it fills an area of the block's curves that are `under` (found among those alone) and is drawn beneath them, so the curves under a block's other fills are opaque too where they show past them (a chair's seat at a table, part of it tucked under the top). Written only when true, and only in a block. An older 49 build passes over it and keeps it: it looks for the fill's area among the block's other curves, finds none, and leaves the fill out (or, where its seed lies inside one of those areas, draws a second paper fill there, which looks the same). Rule 3: it names no other record; a fill marked so in a drawing's own `fills` is read as not under. |
| `v50.1.drift` | The drafting style's `mark`: how section and elevation marks are drawn, `ring` (a ring with a solid wedge, the label over a rule over the sheet) or `caption` (a ring with a solid wedge holding the label, the sheet beside it). Absent: the solid teardrop (the circle and wedge one solid shape, the text cut out), which is also what a file from before it shows, the older flag having been retired. Written only when not the solid teardrop (and so only in a `drafting` record, which is written in full when the style isn't the default). A value this build doesn't know is read as absent. An older 50 build passes over it and keeps it when it saves, drawing its marks its own way meanwhile; it names no other record, so rule 3 has nothing to repair. |
| `v50.2.drift` | A parametric block's `limits` (#607): what each of its sketch's variables may be, one record a variable: `variable` (`v1`) and any of `min`, `max` and `step`, in the variable's stored unit (mm for a length, degrees for an angle, plain for a number). A value is on the step when it is a whole number of steps from `min` (from zero without one). Written only for a block with a sketch, and only for a variable that has one. They don't change what is drawn: a type or copy whose values break them keeps its curves (Drift refuses new values that break them, and Check types lists the old). An older 50 build passes over them and keeps them when it saves, and lets any value be typed meanwhile. Rule 3: a record for a variable the sketch no longer has is passed over (that build may have edited the block); a `min` above `max` is read as neither, a `step` that isn't above zero as none, a number that isn't finite as none. |
| `v50.3.drift` | A dimension's `label_at` and `label_leader` (#780): a linear dimension's label dragged off its line, as paper mm from the middle of the dimension line, along it (toward its second end) and across it (a quarter turn counter-clockwise from along, in the model), so the label follows the dimension as its geometry and line move. `label_leader` is written only when `false` (no leader back to the line); absent, a leader is drawn. Without `label_at` the label is on its line, placed by `label` / `paper_label` as before, so an older file needs no migration. A `label_at` that isn't two finite numbers is read as absent. An older 50 build passes over both and keeps them when it saves, drawing the label on its line meanwhile; they name no other record, so rule 3 has nothing to repair. |
| `v50.4.drift` | A sheet's own dimension's `label_at` and `label_leader` (in a sheet's `annotations`), as a model dimension's from 50.3: a linear one's label dragged off its line, paper mm from the middle of its dimension line, along it and across it; `label_leader` written only when `false`. Absent, the label is on its line, placed by `label` as before. A `label_at` that isn't two finite numbers is read as absent. An older 50 build passes over both and keeps them on a sheet dimension it doesn't edit; they name no other record, so rule 3 has nothing to repair. |
| `v50.5.drift` | A sheet's `template` (#445): a title block template the sheet is drawn with instead of its built-in `title_block`. `name`; `border` (`left` and `margin` in mm, `marks` for centring marks, `pen` (absent: 0.7 mm), `color`; absent: blank paper less the printer's margin); `size` (the block's width and height in mm; zero: no block); `stretch` (the block spans the border's whole width, a strip, and `size`'s width is the width it was laid out at; absent: a block of that width in the border's bottom-right corner); `items`, each with a `type`: `line` (`a`, `b`, `pen` width in mm, `color`), `rect` (`min`, `max`, `pen`, `color`), `fill` (`min`, `max`, `color`: a solid box), `text` (`at`, `height`, `align` `center` or `right` (absent: left), `bold`, `caps`, `tracking` (extra space after each letter as a fraction of its height), `color`, `width` (set smaller, then cut short, to fit it), `text`), `field` (`at`, `label`, `value`, `size`, `width`, the text's look and `label_color`: a small tracked capital label over a fitted value, no box), `cell` (`min`, `max`, `label`, `value`, `size`: a boxed cell, the label small at its top left), `spot` (`field`, `min`, `max`, `at`, `height`: a place a click types a field, drawing nothing) and `logo` (`min`, `max`, `left`: the drawing's logo, as large as fits, against the right side or the left). Any item may have `pin` (`right`, `stretch` or `scale`; absent: `left`: how it keeps its place in a strip wider or narrower than laid out), `min_width` and `max_width` (drawn only where the block is at least the one and narrower than the other) and `logo` (drawn only when the drawing has a logo, `true`, or has none). `revisions`: the revision table, `caps` (boxed, headings in capitals) or `hairline` (the modern sheet's); absent: boxed. Colours are `#rrggbb`. Places are mm from the block's bottom-left corner. Texts, labels and values hold `{tokens}` filled in from the sheet (`title`, `name`, `number`, `company`, `author`, `checked`, `date`, `material`, `status`, `project`, `project_number`, `client`, `address`, `rev`, `scale`, `sheet`, `sheet_no`, `sheets`, `size`, `paper`); `{company|Title}` gives `Title` when the field is empty; a token Drift doesn't know is shown as written. The sheet's `title_block` is written as the template's fallback: `none` (border only) for a template with a border, `blank` without. An older 50 build passes over `template` and draws the fallback. Rule 3: reading keeps the template only while `title_block` is still its fallback, so one an older build replaced by choosing another title block is let go. An item `type` this build doesn't know is passed over (and not written back). Reading refuses a non-finite number or a place more than 10 m from the block's corner, a negative `size` or width, a text height or size that isn't positive, a pen over 10 mm, tracking outside -1 to 2, and an unknown `align`, `pin`, `revisions` or colour. The same record, with `format` `drift-title-block`, `version` 1 and an optional `logo` (SVG text), is a `.drifttb` title block file. No migration. |
| `v51.1.drift` | A driving dimension on an opening's jambs (#777). Nothing in the layout is new: it is a `distance`, `horizontal_distance`, `vertical_distance` or `point_line_distance` constraint, not `driven`, that names a jamb's corner or edge (a point or curve an opening's wall made at a `jamb:` station), with its value and, if it has one, its expression, as any dimension. What is new is what it means. From a jamb to another wall's face, a wall's end or corner, or another opening's jamb, it holds the opening that far from it; across one opening's two jambs it holds the opening's `width`. The solver has no part in it (a relation on a corner is lowered to nothing, as before): the opening's own `from`, `offset` and `width` are worked out from the dimension whenever walls are made again, so the opening's record still says where it is, and `from` is the end of its segment that what it is held from lies toward (which also says which side of it the opening is on). A width dimension's expression is written on the opening's `width_expr` too. Between two openings it holds the one it names first. One dimension holds an opening's place and one its width, the oldest first; a driving one that can't (a second, one that goes round, one in a curved wall, one square to the wall, one the wall has no room for) becomes `driven` at the next edit, with a notice. Files before this have no such dimension: a build made one `driven` when it was added. An older 51 build reads the file as it is and shows the dimension as driving, but holds nothing by it: an opening slid there no longer agrees with the dimension's value, and the next edit in a build with this puts it back where the dimension says (rule 3: the dimension is checked against the drawing, not the other way). |
| `v51.2.drift` | A viewport's `number` (in a sheet's `viewports`): the view's number on that sheet, as its title's ring, the section and elevation marks that point at its view and a sheet note's `{view_number}` show it. Text, not blank, at most 6 characters and none of them a control character, with no space before or after it, and no two viewports of a sheet alike. Absent: the view is numbered by its place, as every file before this is: taking the sheet's viewports in order, each without a `number` has the lowest whole number from 1 that no viewport of the sheet has as its `number` and no earlier one without a `number` took (so a sheet with none is 1, 2, 3 in order, as before). Written from the first time a build with this places, removes or reorders a view on the sheet, or a number is typed, and then on every viewport of that sheet; a sheet read and not changed that way writes none. From the same moment every viewport of the sheet has an `id` (`r5`, from 45; until now only one a sheet annotation was tied to), so the numbers stay with their viewports when an older build takes one out of the list. An older 51 build passes over `number`, numbers views by their order as it always did, and keeps the field when it saves. What it can leave is repaired on reading, with nothing refused (rule 3): a `number` that is blank, longer than 6 characters or holds a control character, or that an earlier viewport of the sheet has, is dropped and that view is numbered by its place again (space round one is trimmed); a viewport it placed has no `number` and takes the lowest free one as above, and is given an `id` and that number for good the next time the sheet is changed here. |
| `v54.1.drift` | A sheet note's leader's `host`, `host_at` and `host_spot` (#805): what the leader points at as a thing, by its id (an opening `o6`, a wall `w3`, a block copy `i2`, a fill `f7`), for the fields of the note's text to read from (`{mark}`, `{type}`, `{thickness}`, `{area}`). Only on a leader with a `port`. Beside a leader to a spot (`to.at`), `host_at` is that spot again: a build that doesn't know the two keeps them as they were when it points the leader elsewhere, so on reading a `host` whose `host_at` is missing or isn't `to.at` is dropped; for a leader on geometry, what that belongs to counts. On an opening the spot is the middle of its cut, put right on reading. `host_spot` is what the spot goes by on a block copy (the spot in the block's own coordinates) and on a fill (the fill's `seed` when last put right), so a leader follows one that an older build moved. A `host` that isn't in the drawing is dropped, and a note that says nothing but its host's fields goes with it. A kind of `host` a build doesn't know is passed over and kept. An older 54 build draws the note with its fields in braces. |
| `v54.2.drift` | `sheet_fields` (#805): the fields of the drawing's own that every sheet has, in order, each a `name` and the `value` a sheet without its own reads (left out when empty). It is a table of its own, not part of `project`: a build that doesn't know it can write a `project` where there was none. And a sheet's `set`, written when it is in a group or has values of its own: `group`, `custom` (its values by field name) and `sheet`, the number and name the sheet had when it was written. A build that doesn't know `set` leaves it with the sheet's id when it moves sheets between ids (reordering them), so on reading one whose `sheet` isn't its own sheet's goes to the sheet that has that number and name, else that name, else that number, where there is just one. If none has, it stays where it is, or goes if other sheets were moved (its sheet was deleted). A sheet index's column of a field has the key `field:` and its name. |
| `v54.3.drift` | `view_templates` (#805): settings of views under a name. Each has an `id` (`h12`, numbered with the named styles), a `name`, and any of `dimensions`, `notes`, `construction`, `fills`, `texts`, `opening_marks`, `hidden_layers` and `layer_looks`, spelled as a view's are; one that is absent is left to each view, and an empty list is set (all layers show). A view's `template` is the one it follows, and what that sets is written on the view too, so a build that doesn't know templates draws every view right. On reading, a view that hasn't all its template sets was changed by such a build: it keeps what it has, follows none, and the drawing says so. A `template` that isn't in the list is dropped; layers that are gone leave the template and the view alike. |
| `v54.4.drift` | On a section, an elevation and a view's `detail` (#805): `port`, the viewport (`r14`) of its view it reads, absent for the first; `coarsest`, the coarsest scale (`100.0` for 1 : 100) it is drawn at on sheets, absent for any; and `note`, written beside it. Each way in an elevation's `more` has a `port` of its own. A `detail`'s `bubble` is how long the leader of its bubble is (paper mm, 0 to 500), absent for a letter. A sheet note's `reads` is the view its `{view}` fields read, as `{"view":"w12","port":"r14"}`. A `port` that isn't there, or that shows another view, is dropped on reading, and what named it reads the first; a `reads` whose view is gone is dropped. A `coarsest` that is no scale, or a `bubble` out of range, is refused. 2.0.7 draws marks at every scale and details by their letter, and leaves a note's view fields in braces, or reads them from its leader's view. It keeps what it doesn't know, but putting sheets in another order there loses a note's `reads`, and changing how many ways an elevation looks loses theirs, with its warning. Taking away there what one of these names (its viewport, or the view of a `reads`) gives that warning too, though the field is written back; reading it here drops it. |
| `v54.5.drift` | `arrays` (#874): a row or ring of copies as one object that follows its source. `id` (`A3`); what is copied, `source` (curves) and `blocks` (block copies); `layout`: `linear`, with `direction` (degrees) and two of `count`, `spacing` and `length` (without a `count`, `spacing` is the most it may be), `clear` when the spacing is the gap between copies, or `circular`, with `center`, `count` and `angle`. Each number is plain, or `{value, expr}` when it comes from an expression. `base_point` (a point of the source) or `base` (how far it is from the middle of the source's box) is what the canvas sets it out by; `skip` lists places left empty. What it made is by key, the place (1 is the first copy) and the source's id: `curves`, `points`, `copies`, `fills` and `paths`, as in `"2.e12": "e40"`. All are ordinary records, so an older 54 build shows them as plain geometry and keeps the table when it saves; opening the file again puts back what it edited, as with `offsets`. Rule 3: an id that is gone is passed over, a copy that is gone is made again, and an array whose source is gone is left out with a note, its copies staying as plain geometry. |
| `v54.6.drift` | On a view (#805): `hidden_things`, the ids of the things of the model it leaves out one by one (a curve `e`, text `t`, block copy `i`, fill `f`, wall `w`, opening `o`, offset `x`, dimension `c` or annotation `n`; a wall's id here is never a view's), and `thing_looks`, how single ones look in it: `of`, the thing, with any of `color`, `weight`, `linetype` and `halftone`, spelled as in `layer_looks`. Both are absent when empty. A thing that isn't in the drawing is dropped on reading and on writing. An id of a kind the reader lacks is dropped and said: a new kind of thing here is a new value of an existing field, so it needs a new `reader`. 2.0.7 draws everything, and keeps both. |
| `v54.7.drift` | `rooms` (#805): each has an `id` (`h14`, numbered with the named styles and view templates), a `name` and a `number` (each absent when empty), `at`, the point its area is found from, and `lines`, true when drawn lines bound it as well as walls. Its area isn't written: it is what the walls round `at`, with no openings cut in them, enclose. A sheet note's leader's `host` can be a room's id, its `host_at` going by `at`; one that is no room is dropped. A table with the source `areas`, which 54 had and drew nothing for, lists them. 2.0.7 keeps the rooms, but doesn't move them when a wall is moved, so a room whose point a wall went over there is found where the point is. |

## 4. What Drift does with a file it doesn't fully know

*Checked in the code on 2026-10-24; the typed writer and ids named by unknown data on 2026-10-29 (#185).*

**A newer `reader`.** `migrate` refuses a file whose `reader` (or, without one, its
`version`) is above `FORMAT_VERSION`, and `version` 0 or anything that isn't a number, before
reading anything else, with `LoadError::UnsupportedVersion`: *"file version 45 is newer than
this version of Drift supports (44); please update Drift"* (the message names the file's
`version`). When the user opens such a file (File → Open, a drop, a recent file), the app
shows *"Could not open NAME: …"* in the status bar and keeps the drawing it had. The file isn't
touched, so nothing is lost. The same goes for the AI link (`agent/files.rs`) and for pasting
(`clipboard.rs`), which both report the error. Builds before 42 refuse every 42 file this way.

**A newer `version` this build can read, or unknown fields and tables at its own version.**
The reader passes over them: no record is `deny_unknown_fields` any more. What it passed over
is kept (`crates/drift-io/src/carry.rs`):

- When a file at this build's version or newer is opened, it is written again as this build
  would write it (the *baseline*). If the file has anything the baseline doesn't (a field or
  table anywhere), the file's text and the baseline are kept in `Metadata::carried`. Files
  from older versions carry nothing: the strict builds that wrote them wrote only what this
  build knows. (The check costs one extra write of the drawing when a current file opens; a
  file Drift itself wrote is found equal at once.)
- Saving (`save`, `save_checked`) writes the drawing, then compares it with the baseline,
  record by record (matched by `id`, or `of` for a dimension's or annotation's settings, or
  by position in a list without ids whose length didn't change):
  - **unchanged**: written as the file had it, byte for byte, newer fields and all. A file
    opened and saved unchanged is the same file, `version` and `reader` included;
  - **changed**: written as now, with the fields this build doesn't know put back after the
    field they followed. A field this build writes now wins over the same field in the file;
  - **unknown tables**: written back where they were;
  - **gone**: what it held that this build doesn't know is lost. That is a record deleted, a
    field cleared, a record replaced by one of another `type` under the same id, or a list
    without ids that changed length;
  - **naming something deleted**: unknown data (an unknown table, or an unknown field on a
    record that is still there) that names a record deleted since the file was read (a
    string in it, or a key, is the `id` of a record in one of the file's tables) is written
    back as it was, and counts as lost: the newer build drops the reference to nothing
    (rule 3), so the save warns.
- **Named ids are never reused.** When the file is read, every id the unknown data names
  (`e12`, `c3`, `f2`, … whatever kind of id it is) is reserved: nothing this build makes gets
  it, in that session or, since the reference stays in the file and is reserved again at each
  read, any later one. So a reference a newer build wrote never comes to point at something
  else.
- What this build compares is only its own writing: the baseline and what it writes now, both
  from the build that saves. How the file spelled things (spacing, key order) is copied, never
  compared, so a newer writer's layout doesn't stop anything being carried.
- The `version` and `reader` the file had are kept (they are unchanged records too), so the
  newer build still knows its additions when it opens the file again, and checks them (rule 3).

**The warning.** Only the "gone" case loses anything, so only it warns (`Saved::loses_newer_data`).
Changing a record never warns: by rule 3 the newer build copes with an older build's edits.
In the app, Save and Save As (including Save in the unsaved-changes prompt) then ask first:

> **Save NAME?** This drawing has things from a newer Drift that this version doesn't know;
> saving here may lose them. To keep the file as it is, save to a new file with Save As.
> *Cancel* / *Save anyway*

Cancel saves nothing, and whatever was to follow the save (closing, opening another drawing)
doesn't happen. After a save, the drawing compares with the file just written, so the next
save doesn't ask again about what is already gone. To see it: open a file from a newer Drift
(or one with a field added by hand to, say, a text record), delete that text, and save.

The other ways a drawing is written:

- **Autosave** (the restored session) writes with the carried data, without asking: nothing is
  overwritten that the user can't still save from.
- **The AI link** (`save_drawing`) refuses with the same sentence and saves nothing, unless it
  is called with `"anyway": true`; its description tells the assistant to ask the user first.
- **Copy and paste** (`clipboard.rs`): copied records are written by this build, and pasted
  ones are new records, so a paste from a newer Drift reads tolerantly and leaves out what this
  build doesn't know (nothing is lost from any file).

**Known limits.** A newer field that refers to something an older build deleted is dangling:
rule 3 makes the newer reader drop it (the save warns, above). Other edits to the drawing
around an unknown table never warn, for the same reason. A record deleted and a new one made
with the same id would take the old one's unknown fields, but this can't happen: ids are
handed out from counters that only grow while a drawing is open, and are reused only across a
reading, after which the old record's fields are no longer carried. (Ids the unknown data
names are reserved, above.) A file restored from the last session (the autosave) keeps its
unknown data, but the session file stores the drawing with its keys sorted, so a record saved
unchanged from it is written in that order, not byte for byte as the newer build wrote it.

**The restored session (fixed 2026-10-24).** At start the app restores the last session
from its autosave (`restore_session` in `app/document.rs`). Before this fix, if that autosave
was written by a newer build (the user tried a newer Drift, then went back), the app only
logged the failure, and the next autosave (`KEY_DOCUMENT` in `lib.rs`) overwrote the stored
text, so the unsaved work from the newer build was lost. Saved files were always safe.
From 42, an autosave whose `reader` this build knows simply opens, carrying what it doesn't
know; the rest of this applies to one it can't read.

Now (`app/recovery.rs`):

- the stored text is written, byte for byte, to `recovered-<YYYY-MM-DD-HHMMSS>.drift` (UTC)
  in Drift's data folder before anything else happens. An existing file is never replaced
  (a second one the same second gets `-2`);
- a window stays up until it is closed: *"The last session was saved by a newer Drift
  (format 45) and can't be opened here. It was kept as recovered-….drift in FOLDER. Open it
  with the Drift that saved it."* Other failures say *"The last session couldn't be opened:
  REASON."* A **Show the file** button opens Explorer or the Finder at it;
- if the file can't be written, the window says so, and Drift doesn't autosave over the
  stored session for the rest of that run;
- in the browser there is no file: the window says the session couldn't be opened and a new
  drawing was started.

Tests: `a_session_from_a_newer_drift_is_kept_as_a_file_and_said` and
`a_session_that_cant_be_kept_is_not_autosaved_over` in `drift-app/src/ui_tests.rs`.

## 5. Related safeguards

- Importers (PDF, SVG, DXF, DWG) never panic on bad input, and anything they add to a drawing
  saves and opens again: `crates/drift-io/tests/import_robustness.rs` (section 1 of the
  hardening work, 2026-10-23).
- `load` validates ids, references and numbers; `save` is deterministic and bit-exact
  (`round_trip_is_exact` in `lib.rs`).
