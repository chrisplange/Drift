# Linked 2D views: design note

*2026-12-03, against `main` at bc29560 (format 49).* Status: proposal, for the owner to decide.
No product code.

**The short version.** A drafter projects lines from a plan to draw an elevation. Drift keeps
those lines. You pick points in one drawing and they become **live guides** in another: thin
construction lines that follow their source. You draw against them with the tools you already
know. Change the plan and the elevation, its details and its sheet dimensions follow.
Links run one way, never through a 3D model, and never fail quietly.

**The test.** Type a window's new width in plan. Its elevation, the detail of it and the
dimensions on the sheet change in one undo step. If a link can't follow, Drift says which one.

---

## 1. Principles

1. **Guides, not generated elevations.** A plan has no heights and doesn't know what is hidden.
   Drift projects what you pick; you draw what it means. The same tool then serves a window, a
   bracket, a cabinet and a bottle, with no building knowledge in it.
2. **One way.** The source drives its guides. Nothing done in the target moves the source.
3. **Ordinary geometry in the target.** Only guides are special. What you draw against them is
   plain curves with plain relations.
4. **Never silently wrong.** A guide is current, or it is marked broken. It is never left at an
   old place looking current.
5. **No links, no cost.** A drawing without links behaves and performs as it does today.

Not in this: 3D, automatic elevations or hidden-line removal, two-way editing, levels or
storeys, links between files.

## 2. What you do

1. Place an elevation or section mark, as today, and choose **Draw linked view** on it. (Or
   run **Project** with no mark: pick a direction by two points.)
2. Move the pointer to say where the drawing goes and click. Drift suggests the place square to
   the source, with projection lines as a preview; any place and rotation is allowed.
3. Pick sources: points, wall ends, jambs. Each shows its guide as you hover, before you click.
   A box picks several. Picking a door or window offers both its jambs.
4. Draw. Guides snap like lines, and a snap makes the usual automatic relation.
5. Later: **Add guides** and **Remove guide** on the link. Picking a guide lights its source,
   picking a source lights its guides, and **Go to source** frames it.

For heights, run Project from one elevation to the next. It is the same command with another
direction. There is no separate "levels" feature.

Guides are construction: they follow the view's existing construction setting on sheets (off by
default). A guide that nothing is drawn on can still be seen, picked and removed.

## 3. The geometry

A link holds two frames: a source origin `S` with unit direction `u`, and a target origin `T`
with unit direction `v`. A source point `p` gives

    s = (p - S) · u
    guide: the line through T + s v, square to v

That covers any plan angle and any target rotation, at true size. Views keep their own scales,
since the model is always full size.

- With an elevation mark, `u` is the looker's right: `-look.perp()`, as `mark_crop` has it
  (`crates/drift-app/src/app/mark_views.rs`). With a section, it is `a → b`, or the reverse when
  flipped.
- The mark gives the **direction** only. Sliding a mark about the plan moves nothing in the
  elevation. Turning it changes every `s`, so it is an edit of the link and the guides follow.
- A deleted mark leaves the link with its last direction, and says so.
- Guides know nothing of depth. Two source points in line give the same `s`; they stay two
  guides with two sources, drawn as one, and picked through the pick cycle.

A view is a crop rectangle (`drift_core::View`), so reframing one must not move geometry. The
frames therefore belong to the link. A link may name the view it was made for, for listing and
navigation only.

**Moving a linked drawing.** Its guides hold it across `v`. **Move linked drawing** moves `T`
and the geometry held by its guides in one step. A plain Move of part of it obeys the relations,
as it would anywhere else.

## 4. What a source can be

| Source | Stored as | First version |
|---|---|---|
| A sketch point, line end, arc end or centre | entity id | yes |
| A jamb of an opening, at one wall face | opening id, jamb 0 or 1, face | yes |
| A wall's free end, or a corner at a face | corner key | yes |
| A line or face seen end on | its two ends | no: pick points |
| A quadrant (the edge of a circle seen square) | curve and direction | later |
| A spot on a block copy | `BlockRef` (copy, lasting curve id, spot) | later |
| Text, hatch, import underlay | — | never |

A jamb is named by its opening, not by a generated point's id. That survives joins, and a wall
run being cut in two. The generated corner's key holds a wall and a segment number, which a
cut can change.

## 5. How it fits the code

Guides follow the generated-geometry contract that walls and offsets set
(`docs/editor-split-design.md` §6): a record, a generator keyed so ids last, a follow hook,
ownership guards and a repair on load.

| Part | Linked views |
|---|---|
| Record | `drift_core::Link { frames, mark, view, guides, made }`; `Owner::Guide(LinkId)` |
| Generator | `drift_geom::links::regenerate_some` |
| Follow | `Editor::follow_links`, after walls and offsets, before paths and fills |
| Guards | guides can't be moved, trimmed, split or deleted as curves; they can be related to |
| Load | `repair_links`: make again and compare |
| Copies | see §7 |

### 5.1 Guides in the solver

This differs from offsets, whose pieces refuse relations. **A guide takes relations, as a
constant.** Dimensions to one drive the target's geometry, never the guide.

Part of it exists: `System::build_in` (`crates/drift-solver/src/system.rs`) leaves generated
entities out of the unknowns, and pins a generated point that a user's curve uses. Missing is a
relation to a generated *line*: today such a relation is filtered out as unusable. The change
is to let a guide line and its two points in, pinned. `refused_on_walls` then needs to admit
guides while still refusing offset pieces.

### 5.2 Commit order

`Editor::commit` solves first, then follows walls, then offsets. A guide is known only after
those, and the target can be solved only after the guide. So a commit gains stages:

1. Solve as today. Guides are pinned where they were.
2. Follow walls, then offsets.
3. Follow the links whose sources moved.
4. Solve only the scopes held by guides that moved.
5. Repeat from 2 for links fed by those scopes, in link order, until none moved.
6. Follow paths, fills and hatches, then close the one transaction.

Links have no cycles (§5.3), so this takes at most one round for each link in the longest chain.
A drawing with no links stops after 2.

Two traps:

- An edit of openings alone skips the solve (`only_openings_touched_in_transaction`). That is
  **the demo case**. It must still skip stage 1 and must not skip stage 4.
- `grown_held_rounds`, kept shapes and the new-conflict check judge one solve. Each stage has to
  be judged against its own start.

### 5.3 Cycles

Views are only crops, so a cycle can't be found by looking at views. It is found through
geometry: from a link's guides, to the solver scopes they hold, to any link whose source is in
those scopes, and so on. If that comes back to the first link, refuse.

The check runs when a guide is added **and** when a relation, dimension or merged point joins two
scopes. Example: an Equal between a plan line and an elevation line would make the plan depend on
guides made from it. Refuse with: *"This would tie the plan to guides that come from it."* Scopes
that meet only at fixed geometry don't count as joined, or everything tied to one fixed corner
would look like a cycle.

Variables don't cause cycles: they are evaluated before any solve. A variable shared by a plan
and an elevation stays the right way to share a size that isn't a position.

### 5.4 Walls (#313)

#313's rule is that Build Geometry solves only against itself, and it is on hold. Links add no
solver path from sketch to walls. A wall or opening is read after it is made, as a constant, so
nothing solves back. The links should be recorded on #313 as allowed, whichever way its other
questions go. What is drawn in the first version of a target is sketch geometry: **drawing walls
against guides is refused** until #313 is settled.

### 5.5 File

A `links` table, with guides kept as ordinary construction lines recorded by key. I recommend a
**breaking bump**. An older build would treat guides as free lines and could move the target
drawing off them, so an additive table can't meet rule 3 of `docs/file-format.md` without
re-solving the drawing on open.

## 6. When a link can't follow

| What happens | What Drift does |
|---|---|
| Source point moves | guides and target follow |
| Source trimmed or filleted, its point survives | follows |
| Source split | ids keep to the piece they are on; the point stays the source |
| Two points merged | the source becomes the one kept |
| Corner becomes a fillet | follows the kept corner point if there is one, else breaks |
| Wall joined, or opening moved | follows by key or opening |
| Source deleted | the guide stays where it was, **broken**; undo mends it |
| Block or group ungrouped or exploded | follows where the new geometry is known, else broken |
| Source moved so the target can't be solved | see decision 1 |
| Mark turned until a jamb is seen end on | guides come together; nothing breaks |

A broken guide is dashed in the warning color, stays in place and keeps its relations. It is
counted in the status bar (click to pick them), listed on the link, and named by a warning before
print or export. **Reconnect** picks a new source and keeps everything drawn on the guide.
**Make plain** turns it into an ordinary construction line. A guide is never reconnected to
whatever happens to be near.

Deleting a source with guides asks nothing. It is done, the notice gives the number of guides
broken, and undo is one step.

## 7. Everything else it meets

- **Undo:** source, guides and targets are one step.
- **Drag:** v1 shows the guides moving and solves targets on release. Targets live in every frame
  would put a second solve in a drag that is already over its target on big drawings (#253).
- **Animation:** targets ease like any solved change.
- **Copy and paste, in one drawing:** guides alone aren't copied. A target copied without its link
  loses its relations to guides. With **Duplicate view**, a target gets a link of its own to the
  same source; with source and target both copied, the new link ties the copies.
- **Another drawing:** guides arrive as plain construction lines, and the notice says so.
- **Mirror:** a mirrored target is plain. (A mirrored elevation is usually a different one.)
- **Blocks:** no links into or out of a block's own sketch. Blocks placed in a target may be
  related by their insertion only as they can be today.
- **Options:** a values option re-evaluates links like any edit. A whole-sketch option carries
  its links.
- **Layers:** hiding or locking a source's layer doesn't stop its guides.
- **Export:** guides are treated as any construction geometry is in that format. DXF and DWG carry no links.
- **AI link and script:** list links, make one, reconnect, and report broken ones in `analyze`.
  This can follow the first release of the feature.

## 8. Slices

Each is sized to be reviewed and merged on its own.

| # | What | Done when | Tier |
|---|---|---|---|
| 0 | **Proof, not merged.** One hand-made guide pinned in the solver, staged commit, an opening's width typed | the demo works headless; perf baselines unchanged without links; the failure in decision 1 can be recovered from | — |
| 1 | Solver: relations to constant lines | unit and property tests; guides never move; no change without them | solver |
| 2 | Record, generator, file, repair, undo | round trip, hostile files, fixture | gated |
| 3 | Staged commit, cycles, failures | every row of §6 has a test | solver |
| 4 | Project tool, guides on the canvas, marks, broken state | the §2 steps with sketch points | auto or gated |
| 5 | Openings and wall corners as sources | the demo, from a smoke test | auto or gated |
| 6 | Duplicate view, Move linked drawing, Reconnect, print warning | a real set is edited without leaving a broken link unnoticed | auto or gated |
| 7 | Elevation to elevation, sections, block copies, AI tools | by need | by path |

Slice 0 comes first because the staged commit is the only part nobody has built here. If it can't
be made reliable, the feature should stop there and not be patched up in the interface.

**Tests that matter most.** A property test: random edits to random source and target sketches;
after each, every guide is at its formula to tolerance or is marked broken, no target edit
changes a source coordinate by a bit, and undo restores every bit. Plus: source solved alone
equals source solved with links, and a 100-guide link's cost in a big drawing as an ignored
baseline.

## 9. Decisions for the owner

1. **A source edit that its target can't follow.** Drift's rule today is to undo an edit that
   causes a new conflict. Recommended here: **the plan edit stands**, its guides move, the target
   keeps its last shape and its unmet relations go red, and the status bar says so. Otherwise an
   over-dimensioned elevation would lock the plan. Cost: a drawing may be out of step, visibly,
   until it is fixed. The alternative is to refuse and name the relation in the way.
2. **Heights.** Recommended: projected from an elevation with the same command, and by shared
   variables. An opening's record has a `height` that plan doesn't draw; using it to make head
   guides is convenient but is the first step towards generated elevations. Leave it out.
3. **Automatic guides.** Recommended: none. "Project everything in this wall" can be a box pick.
4. **Name.** *Project* for the command and *guide* for the line, rather than *linked view*, since
   a link isn't between views. The feature can still be presented as Linked views.
5. **The freeze.** This is a new feature area. Starting slice 0 is the owner's call.

## 10. Risks

- **Trust.** One wrong guide that looks right costs more than the feature is worth. Hence one way,
  broken states, and the property test before the interface.
- **The commit path.** Staging touches the most protected code. The no-links path must be provably
  the same.
- **Clutter.** Dozens of guides can bury a drawing. Light only those of the picked or hovered
  geometry, and fade the rest.
- **Expectation.** "Linked views" may be read as automatic elevations. Show guides being drawn
  against in every demo.

## 11. Not checked

Read from code, not run. Slice 0 must settle: whether the solver's scope closure treats pinned
lines cheaply; what later commits do with relations left unmet by decision 1; which fillets keep
a corner point that can be a source; how openings are re-hosted when a wall run is cut; and
whether any expression can read a driven dimension, which would be another way round to a cycle.
Whether competing 2D tools have this was not researched, so nothing here should be used as a
claim that they don't.
