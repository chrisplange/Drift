
## design.summary
Do not build cavity shading as a pixel pass. I prototyped it and looked at the pictures. Over Drift's drawn edges it adds little on machined parts, and it adds nothing safe on the free-form models it would help most.

- **Ridge lightening is a net loss.** It puts a pale line beside a black one, so the edge looks embossed. On the light theme's bright faces there is almost no headroom left to lighten.
- **The plain depth pass shows facets.** It undoes the smooth normals and draws stripes on every cylinder and a grid on a torus.
- **Gating it removes the stripes but also the benefit.** Once the pass runs only between surfaces, it changes nothing on round or sculpted surfaces.
- **Crease darkening is the one useful part.** It tells an inside corner from an outside one, which the lines alone can't.

That useful part is better drawn from the mesh than from pixels. Drift already has the edge list, so it can put a soft, wide, translucent stroke under the ink on inside corners only. In the prototype this cost about 0.1 ms on the bracket, had no facet noise, and looked cleaner than the pixel version.

If anything is built, build that: one optional slice, last in the queue, dropped if the owner doesn't prefer the before/after pictures. Two flaws that were already in the drawn lines probably matter more to how the model reads: gaps in smooth outlines, and stray dashes on bumpy surfaces.

## design.current
All paths are relative to the snapshot, /tmp/claude-0/s/652631642902/scratchpad/plan-main.

**Per-pixel data.** `Shot` holds `faces` (id + 1, 0 for background), `light` (0 to 1) and a private `depth`, all by rows (crates/drift-io/src/model/solid.rs:149-156). There is no normal per pixel: normals are lit at the triangle's corners (solid.rs:193) and only the light is interpolated (solid.rs:206).

**Depth.** It is in pixels, larger is nearer, and background is -infinity (depth is filled at the top of `Shot::new`; `place` multiplies by `lens.px`). The projection is orthographic, so depth on a flat face is an exact linear function of x and y.

**Light.** `0.34 + 0.5*diffuse + 0.16*sky` in `lit`, inside `Shot::new`. Level faces therefore already sit near 1.0.

**Face ids are finer than they sound.** Each facet of a round surface has its own id. The shared surface is `Face.round` (crates/drift-io/src/model/faces.rs:29-35, joined at 139-153). A "different face" gate therefore does not stop facet noise.

**Smooth shading.** `Solid::new` averages normals over round faces, so no facets show. The test `a_round_wall_in_3d_is_smooth_with_an_outline_and_lights_up_by_sides` holds this (crates/drift-io/src/model/tests.rs:1015-1031).

**Edges.** `Solid.edges` keeps sharp edges, open borders and possible outlines, and stores normals only for smooth edges (solid.rs:30-36). `pieces` finds the visible parts using `shows` and the depth buffer (solid.rs:230 on). `strung` joins them into lines (solid.rs:226-228).

**Drawing.** crates/drift-app/src/app/model_3d.rs:
- A new `Shot` only when the lens changes (216-219).
- Lines remade with it (359).
- `colored` maps light to a theme ramp and mixes in the accent for lit faces (422-456).
- The picture is painted as a NEAREST texture (253, 365).
- 1.1 pt ink goes over it (254-264).

Hovering reruns only `colored`, not the raster.

**Resolution.** The picture is made at physical pixels, size times pixels-per-point (192, 204-207). Zoom goes from 1 to 12 (20, 329).

**Documented cost.** 12 ms a frame for the bracket and 44 ms for 500,000 triangles, at 640 x 640 (docs/model-views-design.md, "The 3D picture").

## design.design
### Recommended if anything is built: soft creases from the mesh

**Data (solid.rs).** Add `creases: Vec<Crease>` to `Solid`, with `struct Crease { a: u32, b: u32, beside: [DVec3; 2] }`.

Fill it in the existing `sides.chunk_by` loop in `Solid::new`. For an edge with exactly two triangles f and g, on different faces and with `n.dot(m) < CREASE`, where `n` is f's normal and `m` is g's already matched to f's winding:
- `far` = the corner of g that isn't on the edge
- `up = (vertex[far] - vertex[a]).dot(n).signum()`
- push `beside = [n * up, m * up]`

`beside` then points into the hollow of the fold whichever way the file is wound. Leave `Edge` and `edges` as they are. The separate list means a smooth 500k model pays nothing per frame.

**Which are shown.** A crease is an inside corner from here only if BOTH `beside` normals have `dot(toward) > 0`. Testing one normal is wrong: it also picks up outside corners with one face turned away. The prototype did exactly that, giving 6 lines instead of 2 on the stepped block.

**Visible parts.** Move the body of the loop in `pieces` that walks from a to b with `shows` into a helper `seen_along(a, b, &mut out)`. Use it from both `pieces` and the new method:

`pub fn creases(&self, mesh, solid, lens) -> Vec<Vec<DVec2>>`

It strings the pieces with `strung`, then drops any line shorter than 6 px in total. (The prototype left dots on outlines where a hidden crease leaked through by a pixel or two.) Keep the `MANY_LINES` cap. `lines()` is unchanged, so its callers and tests are too.

**Drawing (model_3d.rs).** Add `creases` to `Drawn`, made beside `lines` at line 359 and reused in the same cases. In `show`, after `painter.image` and before the ink, draw each crease three times: widths 10, 6 and 3 points, each `Color32::from_black_alpha(23)` (9%). That builds to about 25% darker at the corner and fades to nothing 5 points away.

**How it behaves in each case:**
- **Silhouettes and background:** an inside corner has both faces towards the looker, so it lies inside the shape and never outlines it. A crease that ends at an outline can spill up to 5 pt past it. That was barely visible; accept it.
- **Facet noise:** none. Joints under 31° never enter the list.
- **Themes:** the same black alpha on both. It multiplies what is there, so there is no headroom problem and no second set of constants.
- **Zoom and pixels-per-point:** widths are in points, so the band is constant on screen, and egui smooths its edges.
- **Lit faces:** the stroke is over the accent as well, so a lit face darkens by the same share and keeps its hue. Hover still reruns only `colored`.
- **Swing and drag:** it moves with the ink, from the same visibility test, so it can't flicker separately.
- **Web:** plain egui strokes, no new dependency, no unsafe.

### The pixel pass, for the record (not recommended)

Run it once after `Shot::new`, on `light`, with `r = round(4 * ppp)` for both signs or `8 * ppp` for creases only.

For each model pixel k, and for each axis step d in {1, w}, with i = k - r*d and j = k + r*d:
1. Skip the axis if i or j is background.
2. Skip it if i, j and k are all on one surface, meaning the same `Face.round.unwrap_or(face)`.
3. Skip it if any one-pixel depth step from i to j is over 4 px. That is an occlusion, not a fold.
4. Otherwise `bend += (z[i] + z[j] - 2*z[k]) / r`.

Then `much = clamp(|bend| - 0.15, 0, 1)`. Multiply light by `1 - 0.35*much` for a crease (bend > 0) or `1 + 0.25*much` for a ridge.

Why it works: with orthographic depth the second difference is exactly zero on a flat face. At a fold it equals the change in slope, falling off linearly over r. It doesn't depend on zoom.

Why not: it needs three gates to be clean, the crease-only version still leaves tails past corners, it costs 1 to 2 ms at 1x and several times that at 2x, and it does nothing on round surfaces.

## design.slices
[
 {
  "title": "Optional, last: soft shading in inside corners of the 3D preview",
  "files": [
   "crates/drift-io/src/model/solid.rs",
   "crates/drift-io/src/model/tests.rs",
   "crates/drift-app/src/app/model_3d.rs",
   "docs/model-views-design.md",
   "FEATURES.md"
  ],
  "work": "Add Solid.creases, the shared seen_along helper and Shot::creases in solid.rs. Keep them in Drawn and paint three translucent strokes under the ink in model_3d.rs. Add one line to the design note under 'The 3D picture', and under 'Turned down' say why a pixel cavity pass was rejected (facet stripes; double lines beside the ink; no effect on round surfaces once gated). Touching crates/drift-io makes the PR gated in tiers.txt, so the owner merges it. Put before/after pictures in both themes in the PR body.",
  "doneWhen": [
   "New test in tests.rs: a box, looked at from the isometric view, has 9 lines (as now) and no creases.",
   "New test: an L-shaped or stepped solid has exactly its visible inside corners as creases, with total length within 5% of the projected length.",
   "New test: the same solid with every triangle wound the other way gives the same creases.",
   "New test: a 32-sided shaft made with shaft() has no creases; a shaft with a step does have them, only at the inside corner of the step.",
   "The existing tests a_box_in_3d_shows_three_faces_and_nine_edges and a_round_wall_in_3d_is_smooth_with_an_outline_and_lights_up_by_sides pass unchanged.",
   "Release build, 640x640: Shot::creases takes under 0.5 ms on bracket.stl and under 0.5 ms on a smooth 500,000-triangle model (numbers in the PR body, not a wall-clock assert).",
   "The pictures saved by the_model_is_turned_about_in_3d_and_a_face_clicked_there, in both themes, show darkening where the bracket's rib and upright meet the plate, none along outside edges or facets, and no dots on outlines.",
   "cargo clippy --target wasm32-unknown-unknown -p drift-web is clean.",
   "The owner has compared the before and after pictures and prefers the after; otherwise the PR is closed."
  ]
 }
]

## design.risks
[
 "The gain is small. The three faces of a square part already differ clearly in tone and every edge is inked, so the owner may reasonably see no difference worth the code.",
 "It does nothing for sculpted or free-form models, where there are few lines and shape is hardest to read. Helping those needs curvature from smoothed normals, which is a separate and larger job.",
 "A hidden crease can leak through for a pixel or two at an outline because `shows` is tolerant. The 6 px minimum length should remove the dots, but I did not test that filter.",
 "Translucent strokes overlap where three creases meet, or where strung() breaks a line at a corner, so the darkening doubles in a small spot. Not objectionable in the pictures.",
 "Parts that pass through each other without being joined in the modeller have no shared edge, so they get no crease shading, just as they get no line today.",
 "On a small preview or a finely detailed part, a 10 pt band can cover a whole small face. If that shows in drift_ui_model_3d_small.png, cap the width at a third of the crease's length.",
 "The strokes were judged in still pictures composited in Python, not in egui and not in motion."
]

## design.ownerDecisions
[
 {
  "question": "Is cavity shading worth doing at all, given the edges are already drawn?",
  "recommendation": "Not as a pixel pass. Skip it, or take the small crease-only version last, after the other 3D preview work."
 },
 {
  "question": "Should outside edges (ridges) be lightened as well?",
  "recommendation": "No. Beside the ink it reads as a double, embossed line, and the light theme has almost no room left to lighten."
 },
 {
  "question": "Would you rather spend this effort on the drawn lines themselves?",
  "recommendation": "Yes, first. The rendered lines show gaps along the bracket's cylinder outline and the torus outline, and stray short dashes on a bumpy surface. Those are more noticeable than missing crease shading. I saw them but did not trace the cause; `Shot::shows` and the short-piece rule in `pieces` are where to look."
 }
]

## design.alternatives
- **Depth second difference with no gate, or gated by face id.** Prototyped, rejected. Both gave the same picture, because each facet is its own face id: stripes on the boss and bore, a grid on the torus.
- **Gated by surface, both signs, r = 4 px.** Prototyped. Clean on round walls, but the light ridge lines look embossed.
- **Gated by surface, creases only, r = 8 px.** Prototyped. The best pixel version, close to the stroke version, but it leaves small tails and costs more.
- **Pass on interpolated normals.** Reasoned only. It would avoid facet noise and could help free-form shapes. It needs two more f32 buffers written in the raster's inner loop, and still needs gating at depth steps and between surfaces. Worth reopening only if sculpted models turn out to matter.
- **Ambient occlusion.** Reasoned only. Many samples per pixel on the CPU, noise or blur to manage, and too dear beside a 7 to 12 ms frame.
- **Do nothing.** A perfectly good choice here.

## design.measured
**Measured.** Release build in my own copy, on a 4-core cloud machine; medians of 21 runs. The machine was noisy, up to about 1.5x between runs, so read these as sizes, not exact values. The documented 12 and 44 ms were not taken on my models or view. My 500k model was a bumpy torus I generated.

| Model | Shot::new 640 | lines 640 | pixel pass, by surface, 640 (r 4 / r 8) | same at 1280 (r 8 / r 16) | crease strokes 640 |
|---|---|---|---|---|---|
| bracket.stl (1,528 triangles) | 6.6-9.3 ms | 0.3-0.4 ms | 0.96 / 1.7-2.2 ms | 7.5 / 12-23 ms | 0.09 ms |
| stepped block (36) | 2.4-3.5 ms | 0.1 ms | 0.87 / 1.1-2.3 ms | 5.7 / 7.5-8 ms | 0.02 ms |
| bumpy torus (500,000) | 33-43 ms | 11-17 ms | 3.7 / 2.9-3.3 ms | 12.6 / 9-12 ms | 3.4-4.7 ms |

- Against the documented budget, the pixel pass at 640 is roughly +8 to 18% on the bracket's 12 ms and +7 to 8% on the 44 ms.
- At 2 pixels per point the raster also grows (bracket 23-36 ms), and the pass adds 7 to 23 ms more.
- The crease strokes' 3.4-4.7 ms at 500k came from rescanning every edge to find none. The separate crease list should bring that near zero; that is reasoned, not measured.
- The simple 4-tap pass, not gated by surface, changed 24% of the bracket's pixels and 69% of a smooth 48x24 torus's pixels by more than 0.01, nearly all of it facet noise on the torus. Gated by surface, it changed 0 on that torus and 0 on a 20,480-triangle bumpy one.
- Lines found as creases: bracket 15, stepped block 2, torus 0.

**Looked at.** Both themes, with ink composited over the shading in Python: /tmp/claude-0/s/652631642902/scratchpad/exp/cavity/out/a.png and b.png show the facet stripes. /tmp/claude-0/s/652631642902/scratchpad/exp/cavity/out/e.png compares today's picture, the pixel creases and the stroke creases, left to right.

**Only reasoned, not tested.** Motion and flicker, egui's own stroke rendering and its cost, lit faces, the wasm build and its speed, zoom beyond the default view, and the 6 px length filter.

The build directory has been deleted; the prototype source is still in /tmp/claude-0/s/652631642902/scratchpad/exp/cavity/repo.

## check.verdict
sound-with-changes

## check.problems
[
 {
  "severity": "blocking",
  "problem": "The crease slice shades OUTSIDE edges and spills onto the background, in views the user can easily reach. The claim that \"an inside corner has both faces towards the looker, so it ... never outlines it\" is false. `beside` points into the hollow of the fold. On an ordinary convex edge that hollow is the material itself, so a hidden back edge, whose two faces both look away, passes the \"both beside normals > 0\" test. The only thing left to reject it is `shows`, and `shows` accepts any point with 3 of its 9 neighbouring pixels at or behind p.z + 1.5 (solid.rs:268-284). Background is -infinity, so any hidden edge that falls on or near the outline is accepted along its whole length.",
  "evidence": "Measured with the design's own prototype copied to exp/check-cavity, calling Shot::creases at 320 and 640 px. I counted crease length where no pixel in the surrounding 3x3 belongs to either of the crease's own faces.\n- Plain box (12 triangles, no inside corner): 350 px of \"creases\" from directly above at 320, 181 px from square in front.\n- 300 x 200 x 1 mm sheet at the default home view, 320 px: 3 creases totalling 339 px, all false.\n- bracket.stl from directly above, 320 px: 937 px of creases, 595 px of them false.\n- Over a grid of 264 views at 320 px, 6 px or more of false crease remained after the proposed 6 px filter in 53 views of the plain box, 163 of the bracket and 253 of the 1 mm sheet.\nDirectly above is where every upward drag ends, because `above` is clamped at 90 degrees (model_3d.rs:324-325). In the composited pictures (exp/check-cavity/out/check.png, bottom row) the box and the sheet get a one-sided drop shadow on the background: 1,778 and 1,611 background pixels darkened. The counterbores on the bracket get broken half rings.",
  "change": "Drop the slice, which is the smallest plan. If it is kept, add this to the design:\n1. Store the two face ids in `Crease`. Count a step along it as visible only if the 3x3 pixels in `shot.faces` hold at least one of those two ids, as well as passing `shows`.\n2. Require each `beside.dot(toward)` to be over a real threshold (about 0.1), not just over 0.\n3. Delete the sentence that says it never outlines the shape.\nI reasoned this fix from the measurement and did not test it as a finished version."
 },
 {
  "severity": "blocking",
  "problem": "The \"done when\" list passes on this broken version. The box test looks only from the isometric view, which is one where the fault doesn't show. The picture check covers only the bracket, in views away from the square-on ones.",
  "evidence": "- The plain box gives 0 creases at the home view and 350 px from above at the same size, on the same code.\n- The 1 mm sheet fails even at home at 320 px, but no thin part is in the list.\n- `the_model_is_turned_about_in_3d_and_a_face_clicked_there` saves the home view, one drag of (170, -30) and the turned view (ui_tests/model_views.rs:647-683). None is square-on or from above.",
  "change": "If the slice is kept, replace the box item with: \"a box and a 300 x 200 x 1 sheet have no creases from any of a grid of views that includes exactly above, exactly level and 0.001 rad off each, in a 200 px picture\". Add: \"on bracket.stl over the same grid, every crease point has one of its own two faces within a pixel\". Save a picture from directly above in both themes."
 },
 {
  "severity": "important",
  "problem": "The look and the stroke widths were judged on a picture far larger than the real pane. A 10 pt band covers about twice the share of the model it did in the prototype pictures, and more in a small window.",
  "evidence": "The pane is 40% of the dialog's width, and its height is `(window.y - 480).clamp(140, 380)` points (model_ui.rs:529, 839). It is 320 pt tall in the UI tests' 1280 x 800 window. The design's pictures and widths are all at 640 px (exp/cavity/v3.py). At 320 px, 12% of the bracket's pixels are darkened at home. The counterbores fill almost entirely, so the band no longer marks a corner there.",
  "change": "Judge the before and after at 320 pt and 140 pt, not 640. If the slice is kept, set the outer width from the pane (for example 1.5% of its shorter side, at most 10 pt). State costs at the real pane size as well as at 640 x 640."
 },
 {
  "severity": "important",
  "problem": "The band is a flat screen stroke with nothing limiting it to the crease's own two faces. The only spill the design admits is at a crease's end. Where a crease runs close beside a nearer edge or the outline, it darkens the wrong face all the way along, on both sides of the step.",
  "evidence": "The strokes are painted over the image with no use of `faces` or `depth`. They reach 5 pt each side, so any step, lip or pocket whose wall projects to under 5 pt gets its raised side shaded like its floor. This is reasoned from the geometry. The check.png views from above show the band over the boss and the plate alike. It weakens the slice's one stated benefit, telling an inside corner from an outside one.",
  "change": "List this as a known fault in the risks and count it against building the slice. Do not fix it with per-pixel masking: that brings back the pixel pass the design turned down."
 },
 {
  "severity": "important",
  "problem": "The frame-cost evidence leaves out the strokes themselves. The done-when times only `Shot::creases`, and the test model is one with no creases.",
  "evidence": "`show` rebuilds every ink line as a new egui Shape on each repaint, even when `Drawn` is reused (model_3d.rs:248-264). Three wide translucent strokes per crease would add up to three times that on every repaint, hover included. The only limit is MANY_LINES = 30,000 pieces (solid.rs:17, 261). The separate list saves work on smooth models only. A scanned or faceted 500k mesh with folds over 31 degrees fills it. The design says egui's stroke cost was not tested.",
  "change": "If kept, use a much lower cap for creases (for example, none at all past 2,000 pieces). Report whole-frame time with the strokes on bracket.stl and on a rough 500,000-triangle mesh with many folds over 31 degrees, not only on a smooth one."
 },
 {
  "severity": "minor",
  "problem": "The winding test proves little. Reversing every triangle keeps the mesh consistent, so it never uses the code that matches g's normal to f's winding.",
  "evidence": "`let m = if fwd == gwd { -m } else { m }` (solid.rs:101) matters only when the two triangles beside an edge disagree.",
  "change": "Reverse every other triangle instead, and expect the same creases."
 },
 {
  "severity": "minor",
  "problem": "The owner is told to put effort \"first\" into gaps and stray dashes in the drawn lines, but no slice, reproduction or done-when is given and the cause was not traced. That leaves the most useful suggestion with nothing to build.",
  "evidence": "The design says \"I saw them but did not trace the cause\". The gaps are visible at the top left of the cylinder's outline in exp/cavity/out/e.png. The suggested places (`shows` at solid.rs:270, the short-piece rule at 253) are a guess.",
  "change": "Make it its own slice in place of the crease slice: trace first, then fix. Done when the visible outline of a shaft lying at the bracket's angle is unbroken over a grid of views, measured as drawn length against projected length, at 320 and 640 px."
 }
]

## check.confirmed
[
 "The main conclusion, not to build a pixel cavity pass, holds. The comparison picture shows a small gain over the inked edges.",
 "Shot has faces, light and a private depth, with no normal per pixel; light is interpolated from the triangle's corners (solid.rs:149-156, 193, 206).",
 "Depth is in pixels, larger is nearer, background is -infinity, and the projection is orthographic (solid.rs:121-125, 165), so it is linear across a flat face.",
 "Each facet has its own face id and the shared surface is Face.round, so gating by face id does not stop facet noise (faces.rs:139-153 as cited by the design; the joining loop reads that way).",
 "Edge keeps normals only for smooth edges (solid.rs:30-36, 102), so a crease list does need new data.",
 "The sign rule for `beside` does point into the hollow of the fold for either winding. The fault is in which creases are taken as visible, not in the sign.",
 "A new Shot is made only when the lens changes, and hovering reruns only `colored` (model_3d.rs:216-219, 355-364).",
 "At the home view the prototype finds exactly the 2 right creases on the stepped block, with none false.",
 "crates/drift-io/** is gated in .github/tiers.txt, so the owner would merge the PR.",
 "The documented 12 ms and 44 ms at 640 x 640 are quoted correctly from docs/model-views-design.md:66-67."
]
