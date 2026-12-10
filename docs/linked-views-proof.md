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
