# T0: STEP trial results

*Run 2026-12-24 in a throwaway folder: unprivileged user, clean environment, no network while building or running.
4-core cloud machine. `haecceity` 0.7.3 (default features off), `step-io` 0.4.0, `cadmpeg-codec-step` 0.7.15.*

## Verdict: no-go as it stands, go with one change

**`haecceity` is good enough to read STEP and supply exact geometry. Its mesher isn't good enough to ship.** It hangs on a ball
with a hole through it, is slow and memory-hungry on a big assembly, and misses under 1% of faces in the two large ones. Drift only needs a
mesh for deciding what is hidden, for shading and for picking, so the proposed change is that **Drift meshes the faces itself** (new item C2b).

## Against the gate

| Check | Result | |
|---|---|---|
| Builds on Rust 1.92 | No: it uses `if let` guards. Builds on 1.97. Drift's CI lints on 1.99.1 and otherwise uses stable, so Drift could raise `rust-version` | ✗ |
| Builds for wasm32 | Yes. Reader and mesher 1.0 MiB gzipped (before `wasm-opt`), no imports; limit 3 MB | ✓ |
| Licences | 36 crates, and every licence declared is on Drift's allow list. `cargo-deny` itself wasn't run | ✓ |
| Reads NIST and AP214 | 23 of 23, and 4 of 5: the fifth only points to other files | ✓ |
| Whole corpus | 153 of 156. The other two are open surfaces of an older kind (`FACE_BASED_SURFACE_MODEL`), refused by name | ✓ |
| Every face meshed | In all 153 | ✓ |
| Volume | Within 1% of exact on all but three NIST files. In the two distinct parts I looked into, loose faces outside the solid are the cause: the solids' own meshes agree within 0.01%, and the exact volume matches the one the file states | ✓ |
| Real assemblies over 10 MB | Two tried (three were asked for). 12 MB robot, 60 solids: reads, 4 of 4,121 faces fail to mesh. 15 MB buggy, 91 parts: **two parts never finish meshing**, 47 faces fail in the rest | ✗ |
| Under 5 s native for the largest | Robot 2.8 s to read, 9.5 s to mesh. Buggy 5.9 s to read, then hangs | ✗ |
| Memory | Robot: 308 MB to read (26 × the file), 1,076 MB after meshing | ✗ |
| In wasm | Robot 53 s and 896 MB; a 637-face NIST part 2.4 s and 99 MB | ✗ for big files |
| Damaged input | 169,978 inputs on 1 MB stacks: no panic, no overflow, slowest 5.6 s | ✓ |
| Spline cylinders recovered | `dm1-id-214`: yes, to 1e-12. `as1-oc-214`: **none of 70**, though its control points make true half circles. Cause not found | ✗ |
| Mixed units | **Silently wrong.** An inch part beside a mm part came out 25.4 times too big or small, depending on which came first | ✗ |
| Bad shape beside a good one | Dangling reference, unknown surface, missing curve and face without bounds each refuse the whole file, by name. An offset surface keeps the rest | as predicted |

## What was learned

- **The hang** is in meshing a sphere with two round holes: a drilled ball, as in a ball joint. Six different mesh settings all hang.
  Found on faces 20 and 43 of part 2 and 100 and 106 of part 46. `prototypes/step-trial/sphere-hang.rs.txt` reproduces it. Not reported upstream.
- **Mixed units can be caught.** `declared_length_unit()` is `None` for a file with mixed units, and for one with no unit. So: use the unit
  if it is stated; if not, look at each part's, and refuse a mix or ask.
- **Loose faces** outside any solid are normal in NIST files. They must not hide anything or be counted in a solid.
- **`haecceity`'s own hidden-line view** drew all 46 NIST views it was given, in 0.15 to 6 s. It is usable as the check in C4.
- **`cadmpeg`** read all 160 files in under a second each, kept the good part beside every bad one, and flagged the unresolved length unit. It has its own parser. Its
  geometry wasn't tested, so it is a possible second reader, not a proven one.
- `step-io` read both big assemblies in 0.3 to 0.4 s, so most of `haecceity`'s reading time is its own.

## Not done
A third large assembly, `cargo-deny`, voids and mirrored placements, and the size of today's web build after `wasm-opt` (only needed before C8).
