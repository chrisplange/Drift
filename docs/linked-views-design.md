# Linked views: design note

*Written 2026-12-03 against `main` at bc29560 (format 49). Revised 2026-12-10 after the slice 0
proof (2026-12-09) and the clickable prototype (2026-12-10).* For the owner's design review.
No product code on `main`.

**Status.** The slice 0 proof and a clickable prototype live on the local branch
`claude/projected-views-proof` (commits e1daa0b..88616bc). They are not for merge. What they
showed:

- **The staged commit works.** A 970 door on a 4 m wall typed to 1200 moves its jamb guide
  +115 to the bit, the target follows in the same undo step, and undo and redo restore every
  coordinate bit. A 300-case property test passed in release.
- **No links, no cost.** An A/B against a release build of `main` showed no difference.
- **With links it costs.** On a 1,000-door floor with 100 jamb links, a linked door's width
  commit takes 38.8 ms against 19.0 ms with no links, because the parts its guides hold are
  solved (stages 4-5). An unlinked door on the same floor takes 19.4 ms. Separately, once any
  guide exists, every ordinary (non-opening) commit pays a whole-drawing stage-1 solve, about
  9 ms there, because of locked-layer pinning; slice 1 removes that. A view range with
  automatic guides adds 4 to 9 ms (release) to a commit on a 7,230-entity plan, and nothing
  per frame.
- **The owner tried the prototype in a dev build.** Every source kind marked proven in §4 has
  automated tests.
- **Can't ship as built.** Views are stored in the guides layer's name, which DXF export writes
  out. Slice 2 gives them a real record (§5.5).

Slice 1 still waits on three things: the owner's review of this note, the owner's A/B test
(not yet specified: see decision 6), and the freeze call (decision 5).

**The short version.** A drafter projects lines from a plan to draw an elevation. Drift keeps
those lines. A linked view's **guides** are thin construction lines in the target that follow
their sources in the plan. You pick the sources, or the view range picks what the view sees.
You draw against the guides with the tools you already know. Change the plan and the
elevation, its details and its sheet dimensions follow. Links run one way, never through a 3D
model, and never fail quietly.

**The test.** Type a window's new width in plan. Its elevation, the detail of it and the
dimensions on the sheet change in one undo step. If a link can't follow, Drift says which one.

---

## 1. Principles

1. **Guides, not generated elevations.** A plan has no heights. Drift projects points; you draw
   what they mean. The same tool serves a window, a bracket, a cabinet and a bottle, with no
   building knowledge in the guide itself. The view range only chooses *which* points.
2. **One way.** The source drives its guides. Nothing done in the target moves the source.
3. **Ordinary geometry in the target.** Only guides are special. What you draw against them is
   plain curves with plain relations.
4. **Never silently wrong.** A guide is current, or it is marked broken with a reason. It is
   never left at an old place looking current, and it never jumps to a new source.
5. **No links, no cost.** A drawing without links behaves and performs as it does today.

Not in this: 3D, generated elevation geometry, hidden-line guides (for now), two-way editing,
levels or storeys, links between files.

## 2. What you do

1. Place an elevation or section mark, as today, and choose **Draw linked view** on it. (Or run
   **Project** with no mark, from the Section mark flyout or the palette: two points give the
   direction, as a section's cut does.)
2. Move the pointer to say where the drawing goes and click. It snaps square to the source
   within about 12 px; **R** turns it 90°; any other place is allowed.
3. From a mark, placing records the **view** with a default range and makes its **automatic
   guides** for what the view sees, in one undo step. A mark inside a room gets the room's
   range (crop between the side walls, depth to the farthest face ahead); otherwise the plan's
   span and reach, rounded out. A section's crop is its cut line.
4. Pick more sources by hand: points, line ends, arc and circle edges, offset corners, wall
   corners, jambs. Each shows its guide as you hover. A wall face or a line's body gives both
   ends at once; a door or window gives both jambs on the face the looker sees.
5. Draw. Guides snap on the curve only, and a snap makes the usual automatic relation.
6. Later: pick the mark or a guide to edit the range. Five handles (depth, and the crop's
   ends) drag it; the Inspector's **Linked view** section has Depth, Crop left, Crop right,
   **Automatic guides** on or off, and the guide count. Each change is one undo step, and the
   guide set follows. **Add guides**, **Remove guide** and **Zoom to source** are on a guide's
   menu.

For heights, run Project from one elevation to the next; there is no "levels" feature. Guides
are construction: on sheets they follow the view's construction setting (off by default).

## 3. The geometry

A link holds two frames: a source origin `S` with unit direction `u`, and a target origin `T`
with unit direction `v`. A source point `p` gives

    s = (p - S) · u
    guide: the line through T + s v, square to v

That covers any plan angle and any target rotation, at true size. Views keep their own scales.

- With an elevation mark, `u` is the looker's right: `-look.perp()`, as `mark_crop` has it
  (`crates/drift-app/src/app/mark_views.rs`). With a section, `a → b`, reversed when flipped.
  With two points, first to second.
- The view range works in the same frame: `s` along `u`, and `d = (p - S) · look`, the depth
  from `S`. The near plane is at `d = near` (0 by default: through `S`); the far plane is at
  `d = near + depth`. The crop is `[lo, hi]` in `s`.
- Guides know nothing of depth. Two sources in line give the same `s`. By hand they stay two
  guides; the view range gives one guide per place (0.1 mm), preferring a wall corner or jamb,
  then a point, then an edge, and of two alike the nearer.
- Guides have a finite length: a band about as deep as the plan, centred on the target's
  baseline and not reaching back over the plan.

The frame belongs to the link, not to the sheet view's crop (`drift_core::View`), so reframing
a sheet view moves no geometry. **Move linked drawing** moves `T` and the geometry its guides
hold in one step; a plain Move of part of it obeys the relations.

## 4. What a source can be

Each source is named by what lasts, never by a generated id that a cut or join changes. "Proven"
means built and tested in the prototype.

| Source | Stored as | Proven | Plan |
|---|---|---|---|
| Sketch point, line end, arc end or centre, lone point | entity id | yes | first version |
| Line or pen segment body | its two end points (two links, one step); one guide if seen end on | yes | first version |
| Jamb of an opening, at one face | opening id, jamb 0 or 1, face | yes | first version |
| Wall corner: a free end's corners, a face's outer and inner corner at a join, a T or a crossing | `Corner(CornerAt)`: each wall end as its centreline curve, the centreline point at its station, and its direction; a T by the joining end's point, a crossing by the other curve | yes | first version |
| Wall face body | its two corners | yes | first version |
| Silhouette edge of a circle, ellipse, arc or elliptical arc | `Edge { curve, toward }`: the curve's point furthest along `u` or `-u`, worked out on every follow | yes | first version |
| Offset vertex | `OffsetVertex { offset, at, leaving }`: the offset, the source chain's point it stands opposite, and start of the piece leaving or end of the piece arriving | yes | first version |
| A face's crossing with the crop edge or a section cut | new kind | no | later (§7) |
| Silhouette of a curved wall's face | `Edge` on a wall-made arc | no | later |
| A copy an array makes | array, place, source point | no | later: refused for now (§5.8) |
| A spot on a block copy | `BlockRef` (copy, lasting curve id, spot) | no | later |
| Points along a fitted offset curve; handles; Bézier silhouettes | — | no | never in v1 (Béziers give their ends) |
| A showing wall centreline's two end points | entity id (plain sketch points) | yes | first version, by hand only |
| Text, hatch, import underlay; centrelines in the view range | — | — | never |

Rules the prototype settled:

- **Corners survive cuts.** Wall ids and segment numbers change with a cut; curve and point ids
  don't. A corner is found strictly by its key, then in the same wall on any segment, then by
  the face it stops, and only while exactly one point answers: break, never guess.
- **Arc edges.** Offered only where the sweep reaches. An extreme on an arc end (a quarter arc,
  a door swing) is that end, a plain point. An edge breaks when the sweep shrinks off it.
- **Offsets** resolve from the offset's record and source chain on every follow. A name that
  stops resolving breaks; it never moves onto the offset's new end.
- **Taken** is judged by where a source is now, so nothing is offered twice in one view.

## 5. How it fits the code

Guides follow the generated-geometry contract that walls and offsets set
(`docs/editor-split-design.md` §6): a record, a generator keyed so ids last, a follow hook,
ownership guards and a repair on load.

| Part | Linked views |
|---|---|
| Record | `drift_core::Link { frame, source, view, auto, made }`; `drift_core::LinkedView` (§5.5); `Owner::Guide(LinkId)` |
| Generator | `drift_geom::links::regenerate_some` |
| Follow | in `Editor::commit`: walls, offsets, then automatic guides, then links; then paths and fills |
| Guards | guides can't be moved, trimmed, split, offset or deleted as curves; they can be related to |
| Load | `repair_links`: make again and compare |
| Copies | see §7 |

### 5.1 Guides in the solver

A guide takes relations, as a constant. Dimensions to one drive the target, never the guide.

The proof pinned guides by putting them on a locked layer (`locked_entities` in
`System::build_in`), with no solver change. It works, with two costs: any guide makes every
ordinary commit run a whole-drawing stage-1 solve (about 9 ms on the big floor; opening-only
commits skip stage 1 anyway, §5.2), and a merging relation
on a guide (Vertical, Horizontal, Coincident between guides) lets the solver move it, because a
merged group skips later pins with constraint id 0, the locked layer's (the "cid-0 gap"). The
editor refuses those as redundant, so they come only from files or scripts. Slice 1
replaces the locked layer: let a guide line and its two points into the system, pinned in
`stay`. `refused_on_walls` then admits guides while still refusing offset pieces.

**Slice 1 as built:** `Document::constants` is the guides and the points they use now; a
constant outranks every other pin. A relation that would make one of two constants, or of a
constant and a locked point, is a conflict by its own id and moves nothing; where two constants
agree already, to a rounding error, it is redundant. A constant's point can't be merged into
another (a drop, a weld, the checker), which would put the guide there.

Guides alone give a commit nothing to solve. **What is drawn against them does,** as any relation
in a drawing does today, and that is what guides are for: so most of the 9 ms stays until the
solve of only the parts a commit touched (§5.2's `solve_commit_in`, slice 3).

Left for later slices:

- **Slice 2 derives the constants from the link records** (done, §5.7), as walls and offsets
  derive what they own. `set_constants` stays for tests only.
- **An edit that would move a guide is undone,** whatever command made it, as one that would
  change a locked layer's geometry is: both are *held* (`Document::held_entities`). Drag,
  rotate and scale stretch what shares a guide's end instead. What slice 3 needs of it, for the
  steps of §5.2 that move guides after their sources:
  - **The guides follow after the check,** or it undoes them. Locked geometry then needs **a
    second check after they have**: a line on a locked layer can share a guide's end, and the
    guide would take it along unseen.
  - **A drag's preview** can't leave guides moved: the check compares with the start of the
    edit, so it would undo the whole drag on release. Put them back before the commit, or tell
    the check which guides were meant to move.
  - **Paths follow again** after the links; today they follow before the check.
  - **An edit that moves guides on purpose** (a view's frame) needs its own way past the check,
    as calibrating an import has.
- **A guide's end dropped on something** stays, but the drop can still add a relation that pulls
  the other thing to it: a Coincident with a point on another layer (a line jumped 30 mm; guides
  on their own layer will make this the usual case), or a point on a line. Slice 4's guards
  should keep a guide's points from being picked up at all.

### 5.2 Commit order

1. Solve as today. Guides are pinned where they were.
2. Follow walls, then offsets.
3. Update automatic guides: each auto view's sight gives its wanted set (§6.2).
4. Follow the links whose sources moved.
5. Solve only the parts held by guides that moved (`solve_commit_in`). A part whose solve fails,
   or moves a guide, is put back.
6. Repeat from 4 for links fed by those parts, until none moved.
7. Follow paths, fills and hatches, then close the one transaction.

With no links and no views it stops after 2 (one `links.is_empty()`, one guides-layer check).
An opening-only edit (the demo case) still skips stage 1 and not stage 5. While a target is held (decision 1),
whole-drawing solves leave out held parts the edit didn't touch, counting parts touched through
relations (`constraint_entities_touched_in_transaction`). `grown_held_rounds` per stage is not
yet covered (arcs in targets).

### 5.3 Cycles and ties

A link's source may get its place through a curve or an offset, so cycles are judged by the
source's **roots**: the point; an edge's curve and its points; an offset's source curves and
points, through offsets of offsets. A part holding a link's guide and any root of its source is
refused.

**The tie rule (decision 11), as the prototype built it.** (Slice 3 judges it by view, which is
simpler and refuses more: §5.8.) The proof found that a target refused at commit could
still drag the plan on a later edit (the centreline moved about 110 mm, with no notice). So the
tie is refused when it is made: a commit whose edit puts a curve of a guide-held part on a plan
point, or a relation (not a reference dimension) to plan geometry, is rolled back with *"This
would tie the plan to guides that come from it."* A dimension to a wall corner is a reference
already, and allowed. The Project tool also refuses anything drawn on the view's own guides, or
offset from it (*"This is drawn on this view's guides: it can't be projected into it"*), and a
guide can't be offset.

Chains of links follow round by round. Longer cycles were caught only by a round cap in the
prototype; slice 3 walks the parts instead (§5.8). Variables don't cause cycles: they are
evaluated before any solve.

### 5.4 Walls (#313)

Links add no solver path from sketch to walls: a wall or opening is read after it is made, as a
constant. Record this on #313 as allowed, whichever way its other questions go. **Drawing walls
against guides is refused** until #313 is settled.

### 5.5 The view record

    LinkedView { id, frame: (S, u, T, v, reach), mark,
                 range: { near, depth, crop: [lo, hi] }, auto }

`near` is a distance along the look from `S` (the mark, a section's cut line, or a two-point
view's first point): 0 by default, settable in code and tested, with no UI yet (the Inspector
has Depth, Crop left and Crop right). Far = near + depth. A link gains `view` (its view's id), `auto` (made by the range) and,
at run time only, `unseen` (an automatic guide its view no longer sees, and why), rebuilt from
the drawing after undo and redo.

Why a real record, in the file: a range is not geometry, yet **Change view range** must be its
own undo step even when no guide changes. The prototype got that by writing each view into the
locked guides layer's *name* (after a `\u{1}`, floats as hex bits), so every range change is a
journalled layer change. DXF export writes that name as is, and no other tool should have to
parse it. It cannot ship. Slice 2 gives views a document record, journalled like any other.

A mark has one view. Deleting the mark takes its view in the same step (§6.2). Per-view layer
visibility (Revit's VG) and a per-view list of hidden guides would belong to this record later
(decisions 12 and 14).

### 5.6 File

A `links` table and a `linked_views` table; guides kept as ordinary construction lines recorded
by key; every source kind stored by its lasting name (§4). I still recommend a **breaking
bump**: an older build would treat guides as free lines and could move the target off them, so
an additive table can't meet rule 3 of `docs/file-format.md` without re-solving on open. The
guides layer is found by its id, never by its name: a user's own layer called "Projection
guides" stays theirs.

### 5.7 Slice 2 as built

The records are in `drift_core::links`, the resolvers and the generator in `drift_geom::links`,
the file tables in `drift_io::links` (format 54, reader 54; `docs/file-format.md`). Nothing in
the app makes a view yet, and **no edit makes guides follow yet**: that is slice 3. Until then
only opening a drawing brings them up to date. (Slice 3: §5.8.)

Where it differs from the sections above, which are the plan it was built from (the owner agreed
to the view's frame, the first layer and the hedges on 2026-12-23):

- **A link has no frame of its own;** it takes its view's. Every link is in a view, a two-point
  view too, so moving a view's end is one change, and no link can disagree with its view. A
  view whose mark is deleted loses the mark, not its record, so that its tied guides can go on
  following (§6.2). Turning its automatic guides off then is slice 6's.
- **An edge is named `{ curve, right }`,** not by a direction, which would go stale when its
  view is turned.
- **Guides are on the drawing's first layer,** not one of their own. The layer was there to lock
  them, and links do that now; without it there is nothing to hide from the Layers panel or to
  keep out of an export. A layer of their own can still be added in slice 4 if hiding the first
  layer turns out to hide too much.
- **Owned, but not as walls' faces are.** Guides are not in `generated_entities`, which the
  solver leaves out: they must be in it, as constants. `Document::link_of_guide` says whose a
  guide is, and there is no `Owner::Guide`.
- **A source's id is never handed out again,** across a save too: the drawing reserves it on
  opening. Else a broken guide would come back to life on whatever was drawn next.
- **Two merged points:** a link follows the one kept, in the same step. A merge that would put
  a source on a guide's end is refused: the guide would follow itself.
- **A guide joined to geometry on a locked layer** stays where it is, broken, rather than take
  that geometry along. This is a reason §6.2's table doesn't have yet.
- **A block copy's points are refused as sources** until slice 8 gives them a lasting name: their
  ids last only while a dimension measures them.
- **Crossings are the weakest name.** A wall crossing has no point of its own, only its number
  among those of two curves. After a cut it is looked for on pieces made since the link was,
  and never elsewhere on the same walls. One case can still jump: a curved wall crossed twice by
  one wall, trimmed past the first crossing, makes the second one the first. Settle it before
  slice 5 offers wall corners.
- **On opening,** what is drawn on a guide that moved is solved along with it, view after view.
- **The §10 hedges.** The first is in: a view's two ends are places (`at`, `along`) that can
  gain an axis. The other two would cost the same later as now, so they are left out: another
  kind of link would be a breaking change to the file whether or not links had a `kind`, and a
  source's depth is `LinkedView::local(p).y`, worked out from the source whenever it is wanted.

### 5.8 Slice 3 as built

In `drift-edit/src/editor/links.rs`, called from `Editor::commit`. Two rules replace §5.2's
rounds:

- **What is drawn on guides (a *target*) is solved after its guides have moved, never before.**
  Solved first, against guides still where they were, an edit that a target can follow was
  refused: a variable that sizes a plan and its elevation both. So a commit solves the plan, and
  the edited targets whose guides stay; then the guides move and the targets on them are solved.
- **In an order worked out from what follows what, each once.** The drawing is cut into parts at
  what no solve moves (guides, locked and generated geometry: `drift_solver::parts_cut_at`). A
  view follows the parts its sources are in; a part follows the views whose guides it is on. That
  order bounds chains with no cap on rounds, and what has no place in it is a tie.

What follows from them:

- **Targets on one guide are apart.** One that can't follow doesn't stop its neighbours, and
  isn't touched by their drags.
- **A target that can't follow** is put back to the bit and stays there through later edits, undo
  and saving, until an edit reaches it or its guides move again. Nothing about it is saved: its
  unmet relations are found by the drawing's analysis, as any conflict is.
- **A size a target can't take, its guides staying, is refused** as anywhere else; so is one that
  a target which already can't follow can't take, rather than accepted to no effect.
- **Sizes in the way of a target are put right one at a time:** a size it needs is taken while
  others still stop it, with word that it can't follow yet.
- **A line across two guides that change sides turns over with them.** Kept pointing as it did, as
  an edit keeps lines, its ends could only run far up and down the guides. A line across two
  guides may also turn where keeping its direction leaves the solve unfinished. (Not where a
  chain of lines goes across: its lines each keep their direction.)
- **What walls and offsets make is taken to be moving** in a commit that touches a wall, an
  opening or the offset, until it has been made again; what is drawn on its guides waits for that.
- **A held target stands in the way of nothing else.** A solve of the whole drawing puts it back
  where it was, and what it doesn't meet is no conflict of an edit that relates nothing to it.
- **Nor can it be dragged off its guides** (the owner's decision, 2026-12-29): dragged or moved, it
  goes back where it was unless it can meet its relations there, and a notice says why. What was
  moved with it moves. Where the same edit moves its guides too, it stays where it was moved to.
- **Ties are judged by view, not by link** (§5.3 has them by link): nothing drawn on a view's
  guides may be joined or related to anything the view follows. That also refuses projecting a
  part of an elevation into itself. Geometry on a locked layer ties nothing.
- **What an offset or an array makes counts as what it is made from:** the offset's source; the
  array's source, the points it is tied to and the path it goes along. So joining the plan to a
  copy of what is drawn on its guides, or to a copy that such a thing places, is a tie.
- **A corner that a fillet or chamfer rounds away is kept for the guide that follows it,** where
  its sides cross, as it is for a dimension.

Known limits:

- **A view can't follow a copy an array makes** (the owner's decision, 2026-12-29), as it can't
  follow a block copy: a count that goes down and up again gives another copy. It may follow the
  array's original. A link that names a copy all the same (a file's, or a source merged into one)
  is broken, and says why. Lifting this needs a lasting name for a copy, by array, place and source
  point.
- **A slider and a drag show the plan moving, not its guides;** the guides, and what is drawn on
  them, follow on release (§7).
- **A relation to plan geometry that *no* link follows is allowed:** nothing marks it as plan.
- **A tie already in a file** leaves its view's guides where they are, broken (*its view follows
  what is drawn on its own guides*), and those of views that follow it; no later edit is refused
  for it.
- **The check for guides moved by hand stays before the guides follow;** a second one after it
  looks at locked geometry alone.
- **A chain of lines across two guides that change sides** doesn't turn over with them: each line
  keeps its direction, and the chain may be held where a single line would follow.
- **An array that can't be made of what a view has become is left as it was,** with a notice; the
  edit of the plan stands. (Without links between, the edit is refused.)

Left out: §6.1's rows for a trim with the tool, for blocks and groups exploded, and for a mark
that moves (nothing to do: the view has its own places) have no test of their own. What is joined
to an offset of a target follows on the next edit, as anything joined to an offset does.

## 6. When a link can't follow

### 6.1 Edits to sources

| What happens | What Drift does | Proven |
|---|---|---|
| Source point moves | guides and target follow | yes |
| Source trimmed or filleted, its point survives | follows | no |
| Source split | ids keep to their piece; the point stays the source | yes (corners, offsets) |
| Two points merged | the source becomes the one kept | no |
| Wall cut, split, ring opened | corner and jamb guides stay on their corners | yes |
| Free end joined into an L; T re-joined | cap guides move to the L's corners; T guides stay | yes |
| Arc sweep shrinks off an edge | broken: "its arc no longer reaches that edge" | yes |
| Source deleted, or a corner no longer found once | broken where it was: "its source is gone"; undo mends | yes |
| Offset name stops resolving | broken; never moves onto the new end | yes |
| Block or group exploded | follows where the new geometry is known, else broken | no |
| Source moved so the target can't be solved | decision 1: the plan edit stands, the target holds | yes |
| Mark moved or turned | the view stays as it was (open, §7) | no (read from code) |

### 6.2 Automatic guides

On every commit each auto view's sight lists what it wants. A guide is **tied** when a relation
or dimension names it, or another curve's defining point is one of its points; otherwise it is
**untied**. Matching, in order:

1. Each wanted source keeps its own guide.
2. A wanted source with no guide at its place gets one, unless a guide that follows is there
   already (hand-picked, or another source's automatic guide).
3. An automatic guide whose source is **still seen** but no longer wanted (another source now
   stands for its place) keeps following if it is tied or alone at its place; else it goes.
4. An automatic guide whose source is **not seen** goes if untied, in that edit's step; if tied
   it is kept broken where it was, with its reason. When its source is seen again it follows.

Hand-picked guides are never touched by the range.

| Reason shown | When |
|---|---|
| its source is gone | the source was deleted or can't be found once |
| its arc no longer reaches that edge | an edge left the arc's sweep |
| its face is hidden from this view / it is hidden behind a wall in this view | a wall curve on a shown layer crosses its line of sight |
| it is outside the view range | beyond the crop or the far plane |
| its layer is hidden | its layer, or its wall's, is hidden (layers are global) |
| it is construction geometry now | made construction |
| it is drawn on this view's guides | it now feeds the view (§5.3) |
| the view range no longer counts it | any other reason it left the wanted set |

**Automatic guides off**, or **deleting the mark** (which takes its view): untied automatic
guides go, tied ones stay and follow like hand-picked ones. On again makes the set afresh. A
guide the range still wants can't be removed by hand (it would come back), and a hand pick where
an automatic guide follows is refused.

### 6.3 How broken looks

A broken guide is dashed in the theme's error red, stays in place and keeps its relations. It is
counted in a status pill (click to pick them), named in the Inspector's Status, and announced by
a notice. A target held by decision 1 keeps the guide's normal look; its unmet relations go red.
Still to build: **Reconnect** (pick a new source, keep what is drawn), **Make plain** (an
ordinary construction line), the warning before print or export. A guide is never reconnected
to whatever is near.

## 7. Everything else it meets

**Settled by the prototype**

- **Visibility.** Only walls on shown layers hide: every curve a wall made. A curve never hides
  at its own ends, so a corner is not hidden by the faces meeting there. A face seen end on
  hides nothing. Where the seen surface steps from a nearer face to a farther one, the nearer
  face's corner is seen and gives the guide.
- **Openings.** A door or window is a gap in its wall's outline. Its leaf, swing and sill don't
  hide: what is behind a door shows through it.
- **Poché, T and crossing.** Corners are found by the face they stop, so a T that butts and joins
  again keeps its guides; crossings are named by the other segment's curve.
- **Undo.** Plan, guides, guide set and range are one step, restored to the bit; `broken`, the
  held list and `unseen` are rebuilt after undo and redo. **Cost:** indexes are built once per
  make-up, not per link or frame (20 corner follows: 0.8 ms, debug).

**Left open by the prototype**

- A face that runs out of the crop, or a wall a section's cut passes through, has no corner
  there and so no guide. Revit draws both. Needs a crossing source (§4).
- A curved wall's silhouette makes no guide.
- Moving or turning a mark doesn't move its view, and editing the view doesn't move the mark.
- Doors don't hide what is behind their leaf (an open door in elevation is a judgement).
- Dragging a range handle previews the range only; guides follow on release.
- The room range is found by rays from the mark, so an L-shaped room wider ahead is cropped at
  the mark's side walls. A room region of wall faces would do it properly.

**Unchanged from the first note (not exercised).** A drag moves neither guides nor targets until
release (§5.8; #253's budget). Guides alone aren't copied; a target copied without its link loses
its relations to guides; **Duplicate view** gives the copy a link of its own; in another drawing
guides arrive as plain construction lines, with a notice. A mirrored target is plain. No links
into or out of a block's sketch. Options re-evaluate or carry links like any edit. Export treats
guides as construction; DXF and DWG carry no links. AI link and script tools (list, make,
reconnect, report broken in `analyze`) can follow the first release.

## 8. Slices

Each is sized to be reviewed and merged on its own. Tiers from `scripts/tier.py`. Anything
under `crates/drift-edit/src/editor/` or `crates/drift-core/` also runs the heavy drag matrix.

| # | What | Done when | Tier |
|---|---|---|---|
| 0 | **Proof and prototype, not merged.** Done 2026-12-09 and 2026-12-10 | the demo headless; no-link perf unchanged; decision 1 recoverable | — |
| 1 | Solver: relations to constant lines, pinned in `stay`. Replaces locked-layer pinning, closes the cid-0 gap, and removes the ~9 ms stage-1 solve for guides nothing is drawn against (the rest with slice 3) | a merging relation on a guide (Vertical, Horizontal, Coincident) can't move it; a commit with guides runs no whole-drawing stage-1 solve (perf baselines in the PR body); a drawing with no guides solves bit for bit as on `main`; unit and property tests | solver |
| 2 | **Built 2026-12-23 (§5.7).** Records and file: `Link`, `LinkedView`, every source kind's lasting name (§4), generator, repair on load, undo; breaking bump; the §10 hedges if decision 16 says so | round trip, hostile files, fixture; a view range change is its own undo step; nothing view-related in DXF output | gated |
| 3 | **Built 2026-12-23 (§5.8).** Staged commit, the roots cycle walk, the tie rule, failures. Leaves the stage for automatic guides in `commit` | every row of §6.1 has a test; the property test in CI, heavy in release | solver |
| 4 | Project tool from two points and from a mark, guides on the canvas, entry points, broken state, with sketch, curve, edge and offset sources; no view range, no automatic guides | §2 steps 1, 2, 4 (sketch sources only) and 5, from smoke tests; a mark's view gets no automatic guides yet | auto |
| 5 | Openings, wall corners and faces as sources | the demo, from a smoke test | auto |
| 6 | View range and automatic guides: sight, matching, range handles, Inspector section, mark deletion | §2 steps 3 and 6 and every row of §6.2 have a test; no cost with no views | auto if slice 3 left the hook; solver if it touches `editor/solve.rs` |
| 7 | Duplicate view, Move linked drawing, Reconnect, Make plain, print and export warning | a real set is edited without a broken link going unnoticed | gated (`crates/drift-app/src/output.rs`) |
| 8 | Elevation to elevation, crop and cut crossings, curved-wall silhouettes, block copies, hidden-line guides, AI tools | by need | by path (AI tools gated) |

**What carries over from the prototype.** Reusable with tidying: the source kinds and their
resolvers in `editor/links.rs` (`CornerAt`, `Edge`, `OffsetVertex`, `source_roots`,
`link_source_label`), the sight and matching in `editor/view_range.rs`, the Project tool's
stages in `tools/project.rs`, and the tests (`links_proof_tests.rs`, `project_tests.rs`,
`project_curve_tests.rs`, `view_range_tests.rs`, the `project` smoke tests) as specs. To
rewrite: locked-layer pinning (slice 1), editor-held links and views in the layer name (slice
2), check F and the round cap (slice 3), and `drift-app/src/app/project_ui.rs`, which grew as a
prototype.

**Tests that matter most.** The property test: random edits to random source and target
sketches; after each, every guide is at its formula or broken, no target edit changes a source
coordinate by a bit, the plan matches a no-link editor bit for bit, and undo restores every bit.
Plus a 100-guide link and a 600-guide view in a big drawing as ignored baselines.

## 9. Decisions

Status: **Decided** (by the owner, with date), **Prototype** (built that way, to confirm), or
**Open**. Numbers here are this note's. The prototype's code comments use its own: its
"decision 3" (the view's frame drawn as lines) and "decision 5" (Remove guide) and "decision 6"
(a whole door) are rows of decision 7 below; its "decision 1" and "decision 11" match 1 and 11.
Slices 4-6 fix those comments.

1. **A source edit its target can't follow.** *Decided 2026-12-23.* The plan edit stands, its guides
   move, the target keeps its last shape, its unmet relations go red, and a notice says so.
   Proven in the proof. The alternative is to refuse and name the relation in the way.
2. **Heights.** *Open.* Recommended: from an elevation with the same command, and by shared
   variables. Not from an opening's `height`: that is the first step to generated elevations.
3. **Automatic guides.** *Decided, reversed, 2026-12-10.* The first note said none. The owner
   chose a Revit-style view range with automatic guides: **live** (the set follows every
   commit); what counts is wall faces and door and window jambs seen first, plus lines, arcs,
   circles and offsets not hidden behind a wall; **visible only** (no hidden-line guides yet).
4. **Name.** *Prototype.* The UI says **linked view** throughout, **guide** for the line,
   **relations** for constraints, **Project** and **Draw linked view** for the commands. With
   view records, "linked view" now names a real thing. To confirm.
5. **The freeze.** *Open.* This is a new feature area. Starting slice 1 is the owner's call.
   Recommended: start slice 1 only. It is a solver-only change with no UI and no file change,
   and it commits to nothing beyond itself; slices 2 onward wait for a second call.
6. **The owner's A/B test.** *Open.* Which builds, which drawings and what result clears it
   hasn't been said. The proof's perf A/B is a different thing. Recommended: a release build of
   `main` against the slice 1 branch, on the 1,000-door floor and the 7,230-entity rooms bench
   (both already fixtures). It passes when a commit with no links is within noise of `main`,
   and a commit with guides runs no whole-drawing stage-1 solve.
7. **Prototype defaults.** *Prototype* (owner tested; none pushed back so far):

   | Default | As built |
   |---|---|
   | Two-point direction | first to second, like a section cut |
   | Placement | free; snaps square within ~12 px; R turns 90° |
   | Guide length | a finite band about the plan's depth |
   | Colors | Drift theme tokens: a teal guide token; broken guides dashed in error red; held guides keep their look |
   | Remove guide | drops the relations on it; undo brings both back |
   | A whole door | both jambs on the face the looker sees |
   | Picking guides | pickable in Select, below real geometry |
   | Snapping to guides | on the curve only; no intersection snap |
   | Entry points | Section mark flyout, palette "Project", mark menu "Draw linked view" |
   | Guides layer | hidden from the Layers panel; found by its id, not its name |

8. **Where views live.** *Built in slice 2 as recommended, to confirm:* a document record and a
   breaking bump (§5.5, §5.6).
9. **Hidden-line guides.** *Open.* Later, dashed, from the same sweep? Recommended: yes, in
   slice 8, off by default, so the owner's "visible only" stays the default.
10. **Two-point views and automatic guides.** *Prototype: off.* A two-point view gets its record
    with its first hand pick, Automatic guides off, to be turned on in the Inspector. Should it
    start on? Recommended: keep off. Hand picking stays as it was, and there is no extra undo
    step.
11. **The tie rule.** *Decided 2026-12-23.* Refuse a tie when it is made (§5.3), rather than leave a
    refused target's guide where it was. Settles the proof's "refused target drags the plan".
12. **Removing a wanted automatic guide.** *Open.* Refused today. Allow it with a per-view list
    of hidden guides (Revit's "hide in view")? Recommended: yes, with the list in the view
    record (slice 2 leaves room; built in slice 6).
13. **A circle's body pick.** *Open.* Gives the two edges only. Should it also offer the centre?
    Recommended: no; the centre stays its own pick, so a body pick never makes a guide the user
    didn't point at.
14. **Layer visibility per view.** *Open.* Layers are global, so hiding one hides it in every
    linked view and drops its untied automatic guides. Recommended: per-view visibility later
    (slice 8), with room for it in the view record now.
15. **Mark and view.** *Open.* Should moving or turning a mark move its view (§7)? Recommended:
    yes, as Revit does: the mark and its view are one thing; the guides follow the new frame in
    the same step, and tied guides that can't follow break with a reason.
16. **The §10 hedges.** *Decided 2026-12-23:* the first only, built in slice 2. The recommendation was 1
    and 2, and 3 at the cost of a float per link; building it showed that 2 and 3 cost no less
    now than later (§5.7).

## 10. Toward true projected views

*Proposals, held from 2026-12-09 for this review (decision 16; they would land in slice 2).*
Three hedges keep a 3D path open without building any of it: (1) **frames stored as a
placement that can grow to 3D**, an origin and axes, not 2D vectors baked into the formula;
(2) **the generator chosen per link kind**, so a later kind is a new generator, not a change to
every link; (3) **depth along the view kept per source**, not thrown away once `s` is known.
The view range already is per-view depth: near, far and crop are what a 3D view would clip by.

Carries over: the link record, the staged commit, broken states and reasons, the cycle check,
the view record and its range. Doesn't: depth beyond a plan's one plane, heights and surfaces
need a 3D model; hiding by walls alone is no substitute.

## 11. Risks

- **Trust.** One wrong guide that looks right costs more than the feature is worth. Hence one
  way, break never jump, reasons on every broken guide, and the property test before the UI.
  Automatic guides raise the stakes: the range now decides what appears.
- **The commit path.** Staging touches `editor/solve.rs`, the most protected code. The no-links
  path is proven the same in the proof; slice 3 must keep it so.
- **Cost on commit.** A linked door's commit doubles on the big floor; a 600-guide view's commit
  is 11 ms (release). Fine on commits; must stay off drag frames.
- **Clutter.** A range can make hundreds of guides. Light the picked or hovered ones, fade the rest.
- **Expectation.** "Linked view" plus automatic guides may be read as automatic elevations.
  Show guides being drawn against in every demo.

## 12. Not checked

Run: the staged commit and decision 1, the property test, perf with and without links, the
sources marked proven, the range's sight and matching, undo to the bit, the UI in a dev build.
Only read from code: trimming, filleting and merging a source point; which fillets keep a
corner point; groups and blocks exploded; drag with links live; copy, paste and Duplicate view;
options; print and export; walls against guides (#313); arcs in targets (`grown_held_rounds` per
stage); and whether any expression can read a driven dimension, another way round to a cycle.
Whether competing tools for precision drawing do this was not researched; nothing here claims
they don't.
