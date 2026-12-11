# Linked views: slice 0 proof, results

*2026-12-09, branch `claude/projected-views-proof` from `main` 449c271. Throwaway proof, not
for merge.* Design: [linked-views-design.md](linked-views-design.md).

## Verdict

The staged commit works. Slice 0's three "done when" points hold headless:

1. **The demo.** A 970 door on a 4 m wall is typed to 1200. The jamb guide moves +115 to the
   bit. A line collinear with it moves +115, and a line held 50 from it stays 50. It is one undo
   step; undo and redo restore every coordinate bit.
2. **No links, no cost.** Drawings without links take the same path: one `links.is_empty()` in
   commit, one early return in each whole-drawing solve, and none in undo. An A/B against a
   release build of 449c271, run alternately on the same machine, showed no difference.
3. **Decision 1 recovers.** When the target can't follow, the plan edit stands, the guide moves,
   the target keeps its last shape, its unmet relations are listed and a notice says so. Later
   unrelated edits leave the held target alone (fix E). Deleting or retyping the relation in
   the way frees it.

## How it is built

- `crates/drift-edit/src/editor/links.rs`: links live in the Editor, not saved. `follow_links`,
  then `follow_links_staged` after offsets and before paths.
- **Pinning:** the guide sits on a locked "Guides" layer (option A). There is no solver change.
- **Stage 4:** solve each part held by a moved guide (`solve_commit_in`). A part whose solve
  fails, or moves a guide, is put back.
- **Check F:** a part that holds wall geometry, or its own link's source, is refused and not
  solved.
- **Fix E:** while a target is held, whole-drawing solves leave out held parts the edit didn't
  touch, through relations included (`constraint_entities_touched_in_transaction` in
  drift-core, a read-only journal reader).

## Tests

All are in `links_proof_tests.rs`: 20 run, plus 3 ignored (the known gap below, the heavy
proptest, and the perf baseline).

- The proptest checks every guide is at its formula or broken, every target follows its guide
  unless it is listed as unmet, the plan matches a no-link editor bit for bit, and undo restores
  everything. Light: 16 cases. Heavy: 300 cases, which passed in release.
- Mutation checks confirmed the key tests fail when their code is removed.

## Perf, with links

1,000-door floor, 100 jamb links each with a collinear target, width commit medians, release:

| Case | Time |
|---|---|
| no links | 18.95 ms |
| unlinked door, 100 links | 19.38 ms |
| linked door, 100 links | 38.80 ms (worst 43.84) |

## What it settled for the design

- **§11, scope closure:** pinned lines are cheap in the solver's components; `connected_parts`
  is O(document) per call.
- **§11, unmet relations:** a later whole-drawing solve would drag a held target off its last
  shape. Fix E is needed, and it must count entities touched through relations, not only moved
  points.
- **Stage 5 (chains):** a chained link follows in the next round, once check F is narrowed to
  wall geometry and a link's own source.
- **Undo:** link state that isn't journalled (`broken`, the held list) has to be rebuilt after
  undo and redo.

## Wall corners as sources (prototype)

The Project tool takes a wall's corners: a free end's two corners, and the outer and inner
corner at a face where walls meet. Hovering a wall face (or an end edge) offers both its ends
at once, previewed together and made in one undo step; ends whose guides would coincide (a cap
seen end on) give one guide. A jamb's corner is still a jamb source. A centreline curve, when
it shows, offers its two end points, which are ordinary sketch points.

**Identity.** `LinkSource::Corner(CornerAt)` is the wall's `CornerKey` with every wall id and
segment number replaced by what lasts: each end is named by its centreline curve, the
centreline point at its station (start or end), and its direction; a T by the joining wall's
end point, a crossing by the other segment's curve. The corner is found again by turning these
back into a key (curve to wall and segment through the centrelines) and looking it up in the
walls' `made.points`. Wall ids and segment numbers change with a cut; curve and point ids don't
(`reseat_openings` uses the same rule for openings). It survives moving, thickness, joins in a
T, doors added, undo and redo.

**Finding a corner again.** In order, and only while exactly one point answers (two or more
is broken, never a guess):

1. By its key, strictly: each end on the segment its curve is, at its station there.
2. Loosely: the same kind of corner, with each end in the wall its curve is in now, on any of
   that wall's segments, at the same station by its points and curves. A cut of the centreline
   (Split on the curve) moves the far end, a T or a crossing onto the new piece; this finds them
   there. Never in another wall: a different wall's corner at the same point is another corner.
3. By the face it stops: a corner is where one wall end's face stops (`Pair(a, b)` stops `a`'s
   counter-clockwise face and `b`'s clockwise one, `Own(e, ccw)` stops `e`'s face on that
   side). When a join changes how a face stops, the face's new stop is the same corner: a free
   end continued into an L moves its cap guides onto the L's outer and inner corners (design §6,
   "wall joined: follows by key"), and a T whose stem gets another poché (it butts, then joins
   again) keeps its corner guides.

Split wall on a run, and opening a ring, keep every guide on its corner. A corner that is gone
breaks its guide, as a deleted source does (dashed red, the pill, the notice, "Broken: its
source is gone" in the Inspector; undo mends): deleting the wall, or deleting the piece of a
centreline that ended at the corner, even when another wall's corner sits at the same point.

**Taken.** Whether a source already has a guide in the view is judged by the point it is now,
not by its stored name: after a cut or a join one corner can have a second name, and is still
not offered again.

**Picking.** A face's pick lights that face alone and markers on its two ends (drawn by the
tool), not the whole wall and its centreline. Zoomed out, a point within reach that isn't one
of the face's ends, and is farther than the face under the pointer, loses to the face. The
view's frame is drawn faint and under the drawing (`frame_rgb`), so a guide on its edge (a
face's outer corners are the plan's ends) shows over it, in preview and once made.

**Cost.** The centreline index is built once per make-up of the drawing (`Document::make_up`)
and shared, so a drag frame or a follow round reads it once, not once per link. With 150 walls
and 20 corner guides (debug build): 20 follows 0.8 ms in all (was 261 ms), 20 drag frames of
source lookups 0.3 ms (was 268 ms).

**Decision 11.** Wall corners are fixed, so the solver's parts never hold them; the tie check
now also refuses a guide-held part with a curve on a plan point or a relation (not a reference
dimension) to plan geometry. A dimension to a wall corner is a reference already, and allowed.

## Drawing curves and offsets as sources

The Project tool also takes the user's own drawing (block copies, text, hatches and underlays
never).

**Lines and pen segments.** Hovering a line's body offers both its ends at once, one click and
one undo step, as a wall face does; seen end on it gives one guide. On a pen path the hovered
segment's two nodes are offered, not the whole path's ends: the path is many segments, and the
one under the pointer is what the user means.

**Circles, arcs, ellipses.** A new source, `LinkSource::Edge { curve, toward }`: the point of
the curve furthest along `toward` (the link's `u` for the right edge as the view sees it, `-u`
for the left), worked out from the curve on every follow. It is no point in the drawing, so it
follows radius, centre and sweep edits. A circle or ellipse offers its two edges. An arc or
elliptical arc offers an edge only where its sweep reaches it; else the end point that lies
furthest that way (a plain point source). An extreme that falls on an end (a quarter arc,
a half arc, a door's swing) is offered as that end, a point: an edge there would break on the
least inward turn of the end, though the end is still the extreme. The two kinds then behave
differently on purpose: an edge guide breaks when the sweep shrinks off it; an end guide stays
on its end even when the sweep later grows past the edge (it was picked as that point). The
centre is not offered by the body: it is picked
at the centre point itself ("Circle e3, centre"), as a line's body gives its ends and not its
middle; three guides through every circle picked would be noise. Pen curves (Béziers) give
their ends only. When an edge leaves an arc's sweep, or the curve is deleted, the guide breaks
where it was (dashed red, pill, notice); undo mends it. An edge whose arc is still there
says so ("its arc no longer reaches that edge") rather than that its source is gone.

**Picking.** A body under the pointer beats a point within reach that is farther away, isn't
one of its ends and doesn't lie on it: zoomed out, a small circle's outline gives its two edges,
not its centre (a tee's end lying on the hovered line still wins). A source counts as taken in
a view when an existing guide's source is the same, is the same point, or is in the same place:
an edge on another curve's point is guided once. A point two lines share is named by the line
whose body was picked (the link keeps that curve, `ProofLink::on`). The view's band takes in
circles', arcs' and ellipses' edges, not just their centres.

**Offsets.** An offset's points were refused. Now each is named by what lasts:
`LinkSource::OffsetVertex { offset, at, leaving }`, the offset, the source chain's point it
stands opposite, and whether it is the start of the piece leaving that point or the end of the
piece arriving there (one point unless the corner opened a gap; at a chain end, the one there
is). The name is resolved from the offset's record and its source chain in travel order on
every follow, so a guide follows the offset distance, the source's edits and a rebuild after a
cut between old curves. A name that stops resolving (the source point left the chain: a cut of
the last curve, whose far piece the offset never adopts; the source point deleted) breaks the
guide; it never moves onto the offset's new end. An offset curve's body offers its ends; an
offset circle or arc offers edges (an offset piece keeps its entity id while its key lasts).
Points along a fitted offset curve and handles stay refused.

**Words.** The Inspector names each kind by one point: "Line e12, start", "Arc e7, right
edge", "Circle e3, centre", "Offset of e5, end" (also "start", "corner"), as before "Door o1,
first jamb" and "Wall w1, corner". The words come from `Editor::link_source_label`.

**Cycles (decision 11).** A source's place may come through a curve or an offset, so the cycle
check now looks at its roots (`source_roots`: the point, an edge's curve and points, an
offset's source curves and points, through offsets of offsets): a part holding a link's guide
and any root of its source is refused. The tool also refuses, with a note, anything drawn on
the view's own guides, or offset from what is ("This is drawn on this view's guides: it can't
be projected into it"), and `add_proof_links` refuses it too. Geometry offset from a guide-held
part may still be projected into another view; a relation that would then make that view's
guide hold the offset's source is refused as a tie. A guide can't be offset (its offset would
land on the locked guides layer and follow the guide; draw a line on it and offset that), and a
source whose roots include one of the view's own guides is refused in that view.

**Cost.** The parts the guides hold, by view, are found once per make-up (`guide_held`, keyed
with the link count), so a hover reads a cached set. Edges and offset names are worked out
from a few records per follow; nothing is rebuilt per frame.

## View range and automatic guides

*2026-12-10.* The owner asked for a Revit-style view range whose guides are made for what the
view sees. Code: `crates/drift-edit/src/editor/view_range.rs`; tests `view_range_tests.rs`;
smoke `smoke_view_range_auto_guides`.

**Model.** A placed linked view keeps a `ProofView`: its id, its `LinkFrame` (as its links
have it), the mark it came from, a `ViewRange { near, depth, crop: [lo, hi] }` in the frame's
terms (`s` along `u`, `d` along the look from `S`) and `auto` (Automatic guides). The near
plane is through `S`: the elevation mark, a section's cut line, or a two-point Project's first
point. Far = near + depth. A link gains `auto` (made by the range), `view` (its view's id) and
`unseen` (an automatic guide its view no longer sees, kept, and why).

- **Draw linked view → Place** records the view with the default range and makes its guides,
  one undo step ("Draw linked view"). Default: an **elevation mark inside a room** (walls met
  straight ahead, behind and to both sides of it) gets the room's range, as Revit crops an
  interior elevation: the crop between the side walls' faces, the depth to the deepest face
  met ahead across it (+1 mm). Otherwise the crop is the plan's span along `u` ahead of the
  near plane and the depth the plan's reach ahead, each 2% more and rounded out to a round
  length (a hundredth of the plan's size, in display units: 100 mm on a 12 m plan); a
  section's crop is exactly its cut line's span. Guides are left out of the plan's extent.
  A mark has one view: placing again from it is refused, and its menu then says "Add guides
  to linked view". **Deleting the mark takes its view** in the same step: untied automatic
  guides go with it, tied ones stay as guides that follow their sources (the notice says the
  view went). Undo brings it all back.
- **Two-point Project, and a mark's view with automatic guides off,** get their record with
  the first guide picked by hand (in that guide's step), automatic guides **off**. The plan
  said two-point views get a record; it didn't say auto. Off keeps hand picking as it was
  (every Project test picks by hand) and avoids an extra undo step; turn it on in the
  Inspector.

**Where views are kept (differs from the plan).** The plan kept them in the editor like links.
Links can be, because everything about a link that changes is journalled geometry; a view's
range is not geometry, and "Change view range" has to be its own undo step even when no guide
changes. So views are written into the locked guides layer's name (after a `\u{1}`, each float
as its bits in hex), which no panel shows. Every range change is a journalled layer change in
the edit's own step, and undo/redo give the range back exactly, with no editor-side history.
Read once per make-up (`proof_views`). Slice 2 gives views a document record of their own.

**Visibility rule.** Only walls on shown layers hide: every curve a wall made (faces, ends,
seams; lines and arcs, arcs exactly). Candidates inside the range (edges included, 1e-6):

- every wall corner and jamb on a shown layer (jambs named by their opening and the face
  they're on);
- the user's drawing: line and pen-curve ends, circle and ellipse silhouette edges, arc edges
  or end points (as the Project tool offers them), offset corners, lone points. Never wall
  centrelines, guides, construction curves, hidden layers, text, hatches, underlays, block
  copies, or anything drawn on this view's own guides (`follows_view`, decision 11).

A candidate is seen when no wall curve crosses its line of sight (at its `s`, from the near
plane to it) strictly between the two. A curve never hides at its own ends: a corner is not
hidden by the faces that meet there, and the line of sight that grazes a corner passes. A face
seen end on (along the look) hides nothing. Where what is seen passes from one face to a
farther one, the nearer face's corner is seen, so its guide marks the change, as the plan
said. Seen candidates within 0.1 mm along `u` (`SAME_PLACE`) give one guide: a wall corner or jamb first, then
a point, then an edge; of two alike, the nearer. So a face seen end on gives one guide.

**Openings.** A door or window is a gap in its wall's made outline (the faces stop at the
jambs, the jamb returns run along the look), and opening-made geometry (leaf, swing, sill) is
not an occluder: what is behind a door shows through it. Tested.

**Live update and undo.** In `commit`, after walls and offsets follow and before
`follow_links_staged` (`update_auto_views`, only when a guides layer exists). Views whose
mark is gone are dropped first. For each auto view, `view_sight` gives the wanted set and,
for every source it looked at, seen or why not. Matching (`apply_wanted`):

1. each wanted source keeps **its own** guide (same source, found by place along `u`);
2. an automatic guide whose source is still seen but not wanted (another source stands for
   its place, e.g. two corners snapped into line) keeps following if tied, or if no other
   guide is at its place; else, untied, it goes;
3. a wanted source without a guide gets one, unless a guide that follows (hand-picked, or
   kept by 2) is at its place already;
4. any other automatic guide: untied, deleted; tied, kept broken where it was (`unseen`), with
   the true reason: "its face is hidden from this view" / "it is hidden behind a wall in this
   view", "it is outside the view range", "its layer is hidden", "it is construction geometry
   now", "it is drawn on this view's guides", or "the view range no longer counts it". Shown
   dashed red, in the broken pill, the Inspector's Status, and a notice ("1 automatic guide
   with geometry drawn on it was kept, broken: …"). When its source is seen again it is
   matched again and follows.

**Hidden layers** count as not seen, walls included (a wall on a hidden layer neither guides
nor hides). Layers in Drift are global, so a hidden layer is hidden in the linked view too;
hiding one is an undo step, and its untied automatic guides go in that step (tied ones say
"its layer is hidden" and mend when it is shown).

All of it is inside the edit's transaction, so one undo restores plan and guide set to the bit,
and redo brings both back (tests compare every point's bits and the live guide set). `unseen`
isn't journalled: after undo and redo it is found again from the drawing (`refresh_unseen`, the
same matching without making or removing). Hand-picked guides are never touched; the range
never adds a second guide where one is, and a hand pick where an automatic guide already
follows is refused ("the view range has a guide there already"). A guide the range still wants can't be removed by hand
(it would come back on the next edit): Remove guide says to change the range or turn Automatic
guides off. An unseen or broken one can be removed.

**Automatic guides off** (Inspector, one step): untied automatic guides go; tied ones stay and
follow their sources as hand-picked guides do (still marked "Made by the view range"). On
again: the set is made afresh. A new wall while off makes nothing.

**Range editing.** With the select tool, when the view's mark is picked or a guide of it is
picked (`active_view`; the app sets `view_pick` from the picked guide), the range draws under
the drawing in `frame_rgb` (near plane heavier, lineweight 0.50; nothing of the range is
painted over the drawing) with five handles (transform-box squares outlined in
`guide_color`, filled with it under the pointer, with a grab cursor): the far plane's middle
(depth), its two ends and the near plane's two ends (crop). A drag previews the range
(`view_range_drag`) and commits on release as one step ("Change view range"); the pointer
snaps as other drags do. A range handle wins over other drags while the mark or a guide is
picked (the range is what is being edited then). The Project tool draws the range in the same
style while picking in a recorded view (no handles there), and Place's message says "Pick
its mark to drag the view range". The Inspector's **Linked view** section (mark or guide
picked): Depth, Crop left, Crop right (the Inspector's own value fields: Esc puts the old
value back, a text that isn't a length says so), Automatic guides, and the guide count ("4
from the view range · 1 by hand"). The mark's sheet-view row is now "Sheet view". The guide
Inspector row "Made by" says "The view range" or "Picked by hand". The Project bar counts the
guides of the view being picked in, and Undo guide is enabled only when a guide picked there
can be taken back.

**Cost.** Nothing runs without a guides layer (tested: the view cache is never read). The
first version tested every candidate with `follows_view`, which walked every link and rebuilt
the guide set per call: candidates × guides, about 100 ms per commit on a furnished plan
(review). Now the view's "fed" set is found once per sight (`view_fed`) and matching is by
sorted place along `u`. `view_range_cost_rooms`: 150 closed rooms (one wall each), 1200
furniture lines, 7230 entities; a line's commit without a view 2.1 ms release / 24 ms debug.

| view | guides | sight | place | a line's commit | undo |
|---|---|---|---|---|---|
| exterior | 16 | 1.5 ms / 12 ms | 9 ms / 68 ms | 6.7 ms / 67 ms | 9.7 ms / 88 ms |
| interior (room range) | 18 | 1.0 ms / 8.7 ms | 7.5 ms / 65 ms | 6.4 ms / 67 ms | 9.5 ms / 87 ms |
| exterior, 300 lines in front | 601 | 1.9 ms / 17 ms | 13 ms / 107 ms | 11 ms / 110 ms | 14 ms / 122 ms |

(release / debug.) The older bench (150 open walls, 40 guides): sight 0.25 ms, commit 1.3 ms
with the view against 0.31 ms without. Most of the commit difference is the locked-layer
stage-1 solve any guide brings (open 3 above), not the sight. Only on commits, undo and redo;
never per frame.

**Open questions.**

1. **Crop and section cuts make no guides.** A face that runs out of the crop, or a wall a
   section's cut line passes through, has no corner there, so no guide. Revit draws both. They
   need a new source kind (a face's crossing with the crop edge or the cut line).
2. **A curved wall's silhouette** (where an arc face turns away) makes no guide: it isn't a
   corner. Would need an `Edge` source on a wall-made arc.
3. **The mark and the view don't follow each other.** Moving or turning the mark leaves the
   view's frame and range as they were (frames are fixed for links too).
4. **Hidden-line guides** (owner: visible only) aren't made; a dashed hidden set could come from
   the same sweep.
5. **Doors don't hide** what's behind their leaf (an open door in elevation is a judgement).
6. **The views in the layer name** are a stand-in: export writes that layer's name to DXF as is.
7. **Removing a wanted automatic guide by hand** is refused; Revit-like "hide in view" would
   need a per-view exclusion list kept with the view.
8. **The room range is found by rays** from the mark (ahead, behind, both sides, and 32 rays
   ahead across the crop), not from the room's outline: an L-shaped room wider ahead than
   at the mark is cropped at the mark's side walls. A room region of wall faces only would do
   it properly.
9. **Layer visibility is global**: hiding a layer hides it from linked views too. A per-view
   visibility (Revit's VG) belongs with slice 2's view record.

## Open, for the design review

1. **A refused target later drags the plan.** After check F refuses a target tied to the plan,
   the next unrelated edit's whole-drawing solve moved the wall centreline about 110 mm and gave
   no notice. Options: leave a refused target's guide where it was, or refuse the tying relation
   when it is added (§5.3, slice 3). This breaks "one way" and "never silently wrong", so it
   needs a decision.
2. **The cid-0 gap (slice 1).** A merging relation on a guide (Vertical, Horizontal, Coincident
   between guides) lets the solver move it. The editor refuses these as redundant, so they come
   only from files or scripts. The proof catches it at stage 4 and puts the part back, but the
   target can't follow.
3. **Locked-layer pinning costs.** Once any guide exists, every commit runs a whole-drawing
   stage-1 solve, about 9 ms on the big floor. Slice 1's pin-in-`stay` should remove it.
4. **Longer cycles** are caught only by a round cap. The full §5.3 walk is slice 3.
5. **Not covered:** arcs in targets (`grown_held_rounds` per stage), walls drawn against guides
   (#313), saving (slice 2), any UI.
