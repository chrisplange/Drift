# T0: STEP trial results

*Run 2026-12-24 in a throwaway folder: unprivileged user, clean environment, no network while building or running.
4-core cloud machine. `haecceity` 0.7.3 (default features off), `step-io` 0.4.0, `cadmpeg-codec-step` 0.7.15.*

## Verdict

*Corrected after an independent review the same day. The first version blamed drilled balls for the hang, gave a unit rule that lets wrong sizes through, and asked for a new mesher on the strength of the hang alone.*

**It fails the gate as it stands. `haecceity` reads STEP well and its exact geometry is right. Its unit handling can't be trusted, and its mesher has weak spots, the worst of which a small patch fixes.**
The plan is to work out units in Drift, patch the mesher for the first release, and write Drift's own only if real files need it.

## Against the gate

| Check | Result | |
|---|---|---|
| Builds on Rust 1.92 | No: it uses `if let` guards. Builds on 1.97. Drift's CI lints on 1.99.1 and otherwise uses stable, so Drift could raise `rust-version` | ✗ |
| Builds for wasm32 | Yes. Reader and mesher 1.0 MiB gzipped (before `wasm-opt`), no imports; limit 3 MB | ✓ |
| Licences | 36 crates, and every licence declared is on Drift's allow list. `cargo-deny` itself wasn't run | ✓ |
| Reads NIST and AP214 | 23 of 23 (16 distinct: seven are duplicates), and 4 of 5: the fifth only points to other files | ✓ |
| Whole corpus | 153 of 156. The other two are open surfaces of an older kind (`FACE_BASED_SURFACE_MODEL`), refused by name | ✓ |
| Every face meshed | In all 153 | ✓ |
| Volume | Within 1% of exact on all but three NIST files. In the two distinct parts I looked into, loose faces outside the solid are the cause: the solids' own meshes agree within 0.01%, and the exact volume matches the one the file states | ✓ |
| Real assemblies over 10 MB | Two tried (three were asked for). 12 MB robot, 60 solids: reads, 4 of 4,121 faces fail to mesh. 15 MB buggy, 91 parts: **two parts never finish meshing**, 47 faces fail in the rest | ✗ |
| Under 5 s native for the largest | Robot 2.8 s to read, 9.5 s to mesh with other jobs running (about 6 s alone). Buggy 5.9 s to read, then hangs | ✗ |
| Memory | Robot: 308 MB to read (26 × the file), 1,076 MB after meshing | ✗ |
| In wasm | Robot 53 s and 896 MB; a 637-face NIST part 2.4 s and 99 MB | ✗ for big files |
| Damaged input | 169,978 inputs on 1 MB stacks: no panic, no overflow, slowest 5.6 s, all of it in the mesher. Only 16,762 were read successfully and so reached the mesher, all from small files | ✓ for reading, thin for meshing |
| Spline cylinders recovered | `dm1-id-214`: yes, to 1e-12. `as1-oc-214`: **none of 70**, though the surfaces are cylinders to 2.5e-11 mm. The library also tests each face's edges, and one per face is an approximation 2.6e-5 mm off | ✗ |
| Mixed units | **Silently wrong.** An inch part beside a mm part came out 25.4 times too big or small, depending on which came first | ✗ |
| Bad shape beside a good one | Dangling reference, unknown surface, missing curve and face without bounds each refuse the whole file, by name. An offset surface keeps the rest | as predicted |

The two large files are `KR600_R2830-4.stp` (robot) and `RC_Buggy_2_front_suspension.stp`, from
<https://github.com/tpaviot/pythonocc-demos/tree/master/assets/models>. Their licence isn't confirmed: use locally, don't commit.

## What was learned

- **The hang** is a whole ball whose only boundaries are slits: arcs walked forward and then back. Rounding gives a slit a height of about 1e-16, the mesher's scale explodes, and it compares two loops of
  200,000 points each. It would finish, but not usefully. Six mesh settings made no difference. A reviewer's patch cured all four faces, and all 91 parts then meshed in about 6 s, with 47 faces still refused.
  `prototypes/step-trial/` has the reproduction and the experiment. Not reported upstream.
- **Really drilled balls** don't hang. With the hole along the ball's axis they mesh; across it or tilted, the face is refused.
- **Units.** The library scales the whole file by the first unit it finds. `declared_length_unit()` reports the parts' unit, which may not be the one used: mm parts under an inch assembly report
  millimetres and come out 25.4 times too big. It also returns `None` for a real SolidWorks inch file, whose inch is written 0.02539999999999999897. The unit actually used isn't public. So Drift must read the units itself.
- **Loose faces** outside any solid are normal in NIST files. They must not hide anything or be counted in a solid.
- **`haecceity`'s own hidden-line view** drew all 46 NIST views it was given, in 0.15 to 6 s. It is usable as the check in C4.
- **`cadmpeg`** read all 160 files in under a second each, kept the good part beside every bad one, and flagged the unresolved length unit. It has its own parser. Its
  geometry wasn't tested, so it is a possible second reader, not a proven one.
- `step-io` read both big assemblies in 0.3 to 0.4 s, so most of `haecceity`'s reading time is its own.

## Not done
A third large assembly, `cargo-deny`, mirrored placements, checking voids (both big files have some, and they were read), and the size of today's web build after `wasm-opt` (only needed before C8).
