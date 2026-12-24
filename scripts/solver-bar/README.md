# The solver's acceptance bar

Every solver or drag PR in `docs/solver-audit.md`'s plan is judged against the same
numbers (section 5): its seven, and the sketch corpus (#187). This folder runs them. Every PR puts its numbers next to its base's.
Build in release, and run one test per process.

| # | Item | How |
|---|---|---|
| 1 | Heavy matrix: 14 properties × seeds 1–20 | `python scripts/solver-bar/heavy.py`: builds, runs, compares with `expected.txt` |
| 2 | Similarity census | `drag_props::census::similarity_census` (below), then `analyse.py similarity DIR` |
| 3 | #377's census | `drag_props::census::drag_census` and `drag_census_seeded` per place, then `analyse.py census BASE [PR]` |
| 4 | Pins | `cargo test --release -p drift-edit --lib drag_props::seeds:: -- --include-ignored` |
| 5 | Perf baselines | `cargo test --release -p drift-edit --lib perf_drag_ -- --ignored --nocapture --test-threads=1` (`perf_drag_refused`, `perf_drag_tiles` and the other drag lines), and with `DRIFT_BIG` set to a big drawing, `cargo test --release -p drift-app --lib perf_big::perf_big -- --exact --ignored --nocapture` and the same for `perf_big::perf_big_drag`. Take perf with `-p`: `cargo test --workspace` builds every test exe with the exit counters on |
| 6 | Linux | the `Solver bar` workflow: items 1 and 4 on ubuntu, nightly and on PRs that touch the solver, drift-core, the editor or the bar |
| (PR 6) | Relation adding | `drag_props::relation_census::relation_census` (`CENSUS_N` cases, default 4,000, then `CENSUS_GAPS` gaps between concentric arcs, an eighth as many; `CENSUS_CASE` replays one, printing the drawing before and after), run on both builds, then `relations.py BASE.txt PR.txt`: relations newly refused (exit 1) or added, and per case what moved and which lengths and radii changed |
| 7 | The binding drag rule | `drag_props::held_shapes::` (in the normal run), and #377's census: drags that went while an arc's radius changed, radii grown, and in a comparison every stop -> went split by whether a radius changed |
| 8 | The sketch corpus | `python scripts/solver-bar/corpus.py run`: sweeps the drawings in `corpus/` (52 sketches: profiles, brackets, linkages, plans, patterns, every relation and dimension kind, circles and ellipses) and fails on any drag whose verdict differs from `corpus-baseline.txt`; `corpus.py diff BASE/record.txt PR/record.txt` compares two builds drag by drag (see below) |

## The sketch corpus

The censuses draw every sketch from one random generator. The corpus is drawings as people
make them ([`corpus/`](corpus/README.md)), and its sweep drags every point and curve that
can move along ten pointer paths (four short along the axes, four long on the diagonals, a
full circle, and one through the middle of the part and back), judging every frame: rows
met, no arc sweep flip, no way-round flip, held radii never grown, no jump over 50 times the
pointer's move, and a refused frame changing nothing (the checks and their letters are in
`crates/drift-edit/src/drag_props/corpus.rs`).

```bash
python scripts/solver-bar/corpus.py run --out pr      # builds, sweeps in parallel, judges
python scripts/solver-bar/corpus.py diff base/record.txt pr/record.txt
```

`run` writes `record.txt` (one line per drag: its verdict, the counts behind it, frames
refused, solves, the solver's exits, and a digest of where the dragged part ended, to the
bit) and `summary.md`, the table for a PR body. It exits with status 1 when a drag's verdict
differs from `corpus-baseline.txt` either way. A PR that changes a verdict on purpose runs
it with `--update` and commits the baseline; `corpus-baseline.linux.txt` holds the rows that
differ on Linux. `diff` is how two builds are compared: checks newly failed or passed,
frames refused, and drags that ended elsewhere.

One drag again, frame by frame:

```bash
CORPUS_ONLY=linkage-pantograph CORPUS_TARGET=e9 CORPUS_PATH=long-ne CORPUS_TRACE=1   "$exe" drag_props::corpus::corpus_sweep --exact --ignored --nocapture
```

With `DRIFT_CORPUS_PRIVATE` set to a folder of `.drift` files, those are swept too, numbered
and never named; their lines go to `private.txt` and the tables count them in aggregate.

## The heuristic ledger's ablation

`docs/solver-heuristics.md` lists every heuristic in the solve and the drag with what
breaks without it. Its numbers come from `ablate.py`, which builds both crates' tests with
the test-only `ablate` feature (`drift_solver::ablation`: a switch per heuristic, `false` at
compile time in every other build) and, for each switch, sweeps the corpus and runs the
tests with `DRIFT_ABLATE=<switch>`:

```bash
python scripts/solver-bar/ablate.py --tests --out DIR                 # every switch: hours
python scripts/solver-bar/ablate.py --tests --out DIR --only strides,fold-try
```

It isn't part of the nightly bar. Run it for the switches concerned when a heuristic is
added, changed or proposed for deletion, and bring its row in the ledger up to date. A new
heuristic gets a switch where its rule is (`ablation::off(Switch::…)`), a row and a run.

## Censuses

Each census test prints one line per drag; keep the lines and hand the files to
`analyse.py`. The cases come from the same generator and seed as #365's, #377's and the
audit's, so case numbers match theirs. In bash (Git Bash on Windows):

```bash
exe=$(cargo test --release -p drift-edit --lib --no-run --message-format=json-render-diagnostics | grep -o '"executable":"[^"]*drift_edit[^"]*"' | tail -1 | cut -d'"' -f4)
mkdir -p sim; for k in 0 1 2 3 4 5; do
  CENSUS_FROM=$((k*2000)) CENSUS_TO=$(((k+1)*2000)) "$exe" drag_props::census::similarity_census \
    --exact --ignored --test-threads=1 --nocapture 2>sim/main-$k.err | grep -o 'A [0-9].*' > sim/main-$k.txt &
done; wait
python scripts/solver-bar/analyse.py similarity sim main
```

For #377's census, one file per place, named by the place (`0`, `1m`, `3m`, `10m`, `30m`,
`100m`, `1km`, and `100km` for the seeded one). `CENSUS_SHIFT` is the shift in mm added to x
and to y, so a place d out is d/√2 (1 km: `707106.78`):

```bash
CENSUS_SHIFT=707106.78 "$exe" drag_props::census::drag_census --exact --ignored --test-threads=1 \
  --nocapture 2>random/1km.err | grep -o 'C [0-9].*' > random/1km.txt
python scripts/solver-bar/analyse.py census base/random pr/random
```

Keep the `.err` files: a census that panicked part way says so there, and `analyse.py` exits
with status 1 when a PR's census is missing places or cases its base has.

Every line also carries the solver's exit counts over the drag, from the test-only
`drift_solver::exits` counters (the `exit-counts` feature, which only drift-edit's tests turn
on).
