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
