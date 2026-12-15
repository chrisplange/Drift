# Smart guides: design note

*Written 2026-12-15 against `main` at e356b5e.* For the owner's review, slice by slice. No
product code changes with this note.

**The short version.** Drift's guides are hard to trust for three reasons. They sometimes lie:
during a move a guide is drawn, but the move ignores it. They come from points you never
chose: any point the pointer brushes past becomes a source, unmarked. And they vanish near
other geometry, which is where you need them. The fix is mostly repair: make every guide that
shows be true, let you choose and see the sources, and make guides work *with* curves. After
that, guides can line up whole objects and equal gaps, as Illustrator and Figma do.

**The test.** Draw a line level with a window's corner and stopping on a wall face, without
typing, zooming or a second try. Then drag a chair until it is centred between two others.
Each time, the label says what you lined up with, and the geometry lands exactly there.

Names in this note: a **source** is a point or object that guides start from. **Reach** is the
screen distance at which something takes the pointer (8 pt today, `PICK_RADIUS`). "Guides" here
are the temporary lines under the pointer. The guides in
[linked-views-design.md](linked-views-design.md) are saved construction
geometry. In the UI, call these **Smart guides**, and retire "inference lines".

---

## 1. What Drift does today

Each frame, `make_pointer` (`crates/drift-app/src/app/view.rs:162`) does three things in order:

1. Finds the best snap: points, then perpendicular and tangent, then midpoint, quadrant and
   origin, then on curve, then grid (`crates/drift-geom/src/snap.rs`).
2. If no snap on geometry was found, looks for a level or plumb guide from up to four
   remembered points (`inference`, `view.rs:231`).
3. Lets the tool adjust the result: horizontal, vertical, axis lock, angle steps, or square and
   tangent to the line drawn on from (`steer` and `follow_guides`,
   `crates/drift-edit/src/tools/line.rs`).

Auto relations then turns a horizontal, vertical, square or tangent direction into a relation.
Lining up with a remembered point adds none.

### 1.1 Bugs

"Run" means I reproduced it with a throwaway test on this commit. "Read" means from the code
only.

| # | What happens | Where | Checked |
|---|---|---|---|
| B1 | **A move ignores the guide it shows.** With grid snap off (the default), the dashed guide is drawn during G or a mouse drag, but the geometry follows the raw pointer. A base point at a pointer 0.3 short of the guide landed 0.3 short. With grid snap on, it lands on the guide | `crates/drift-edit/src/modify/offset.rs:10` tests `p.snap`, not `p.guide` | Run |
| B2 | **Rotating shows guides that do nothing.** The turn deliberately ignores them, but they are still worked out and drawn | `tools/rotate.rs:74`, `view.rs:2441` | Read |
| B3 | **A relation can move geometry you had already drawn.** A line ending on an existing point or curve within reach of level gets Horizontal, and the solve meets it by moving both. A line from (0, 0) to an existing end 0.45 off level pulled that end 0.11 and the line's own start 0.34. Reach is in screen points, so zoomed out the shift is bigger in real units | `line.rs:344-367` | Run |
| B4 | **With Auto relations off, that same line is left slightly crooked.** It ends at the nearest place on the curve, up to 8 pt off level, not where level meets the curve | same | Run |
| B5 | **On a vertical line, the guide that sets its length isn't drawn.** The code keeps the wrong one of the two sources. Horizontal lines are right | `line.rs:395` | Run |
| B6 | **With X or Y locked, a guide still moves the point along the axis, but nothing shows why** | `line.rs:329-346` | Run |
| B7 | **Angle snap throws guides away.** At 45° steps you can't stop level with a point | `line.rs:370` | Run |
| B8 | **With grid snap on, the marker and the click disagree.** The marker sat on the grid point at 40.0; the click landed on the guide at 40.3 | `view.rs:2233` | Run |
| B9 | **With grid snap on, most guides never fire.** They are looked for from the grid point, not the pointer, so a source more than 8 pt off the grid lines can't be lined up with | `view.rs:218-221` | Run |
| B10 | **Sources outlive their geometry.** Deleting a line left its end still making guides. A moved or undone point leaves one at its old place too, since sources are bare coordinates | `lib.rs:346` | Run (delete); Read (move, undo) |

### 1.2 Surprises and gaps

- **Sources are taken by accident.** Touching a point for one frame is enough, and nothing
  marks it. The fifth pushes out the first, even one you keep returning to, so crossing a busy
  plan flushes the useful ones (`view.rs:1869-1877`). The user guide says to hover "for a
  moment"; the code has no such wait.
- **Only ends, loose points and centres can be sources.** Midpoints, quadrants and the origin
  can't (`SnapKind::is_point`).
- **Any curve within reach switches guides off.** "On curve" counts as an exact snap, so
  crossing a wall makes the guide blink out. The point you want, where the guide meets the wall
  face, can't be had.
- **There is no intersection snap** at all, and no guide along the extension of a line.
- **Guides flicker.** Snaps hold a little while moving (`SNAP_HOLD`, #498); guides don't.
- **Guides help some tools more than others.** Line, Wall and the section and elevation marks
  get level and plumb from their own start. Pen, Slot, Measure, 3-point arc and
  Mirror's axis don't. X and Y lock the first group and moves, but not the second. When placing a
  block, X mirrors it.
- **Moves line up one point only.** You can't line up a chair's side or middle except by
  grabbing it there. Nothing offers equal gaps. Sheet views already do edges and middles
  (`view_align.rs`), in their own code.
- **You can't turn level and plumb guides off.** The snap pie has no place for them. In the
  Illustrator keys, Ctrl+U (Smart Guides there) runs Perpendicular & tangent.
- **The "place freely" key changes.** Alt on the canvas; Ctrl for sheet views
  (`sheets_ui.rs:2954`) and dimension labels (`view.rs:704`).
- **The label is silent on the common case.** Off a snap, only a relation's glyph shows, and
  for lining up, nothing says with what. Canvas guides are green, label guides orange, and
  sheet guides blue or magenta.

## 2. What the best tools do

| | Where guides come from | Locking | Becomes a relation? |
|---|---|---|---|
| **AutoCAD** | Moving over a snap point acquires it, marked with a small +. Up to 7 at once in the version that gives a number. Level and plumb by default, polar angles as an option | Shift can stop or require acquiring | No |
| **SketchUp** | Pausing over a point makes it the preferred source. Colour by axis; magenta for parallel and perpendicular | Shift holds the current direction. Arrows pick an axis; Down is parallel or perpendicular to an edge | No |
| **Onshape** | Nearing an entity "wakes up" the inference | Shift turns inference off while held | Yes: horizontal, vertical, parallel and others |
| **SolidWorks** | Dashed lines from nearby geometry | — | By colour: **yellow becomes a relation, blue is only for lining up** |
| **Fusion** | Not confirmed | Ctrl stops automatic constraints (reported by users and an Autodesk tip) | Yes |
| **Illustrator** | Every nearby object's edges and middles; construction guides at chosen angles; adjustable tolerance | Shift constrains to 45° steps (from memory) | No |
| **Affinity** | A candidate list: hovering an object adds it, the oldest drops out, and they can be highlighted. Matches gaps and sizes, shown by arrows | Shift constrains (from memory) | No |
| **Figma** | Nearby objects while dragging, and equal spacing. Alt-hover shows red distances | — | No |

**What to take.** Two families, and Drift needs both. While *drawing*, the CAD family: you
choose a few points, they are marked, and lines run from them. While *moving an object*, the
graphics family: neighbours offer themselves, with no choosing. From SolidWorks, the colour
rule. From SketchUp, holding the direction that shows. From Affinity, a list you can see.

**What not to take.** Colour by axis: Drift's drawings already use blue, black and red for how
defined geometry is. Figma's Alt-hover distances: Alt means "place freely" here, and Measure
(Ctrl+D) and the temporary dimensions already answer it.

## 3. The design

### Rules

1. **A guide that shows is true.** The geometry lands on it, or it isn't drawn.
2. **You can see where a guide comes from and what it will do**, before you click.
3. **Guides work with geometry.** Where a guide crosses something is the best target of all.
4. **A guide never changes what was already drawn.**
5. **Calm.** At most two guides and one label at a time.

### 3.1 Getting and dropping sources

**While drawing,** a point becomes a source three ways:

- **Rest on it** for about a quarter of a second. A small + appears. Passing over does nothing.
- **Use it.** A point you click on counts at once.
- **It belongs to what you're drawing.** The last point and the chain's start are always
  sources, and don't use up the list.

Any point snap can be a source: ends, centres, midpoints, quadrants, the origin, block and
underlay points.

**Sources go** when you finish or cancel, change tools, or delete or hide their geometry. Rest
on a + again to drop it. The list holds five; the one unused longest goes first. A source
scrolled out of view still works, so you can pick a far point, then zoom to where it matters.

A source remembers the entity, not the coordinate, so it follows edits and undo. Block and
underlay points have no entity; those are checked by finding the same snap again at the same
spot, as the snap hold already does.

**While moving or placing,** you choose nothing: neighbours offer themselves (§3.5).

### 3.2 Which one wins

One function decides, for every tool and for moves, in place of today's three steps:

1. **A locked direction** always holds. Everything below then only sets how far along it.
2. **Points:** ends, centres, intersections, midpoints, quadrants, and perpendicular and
   tangent feet, in today's order.
3. **Crossings:** a guide with a curve, with another guide, or with an angle step.
4. **One guide alone.** With grid snap on, the grid still sets the distance along it.
5. **On curve.**
6. **Grid.**

Guides are looked for from the pointer itself, never from the grid point. Within a level the
nearest wins; on a tie, your own start beats a source, and a newer source beats an older one.

**Holding.** The current guide keeps the pointer until it is 1.25 times the reach away, the
same rule as snaps. A single guide takes the pointer at 5 pt rather than 8, so guides feel
lighter than points.

### 3.3 What it looks like

Colour answers one question: *will this become a relation?*

| | Colour | Line | At the source | Label |
|---|---|---|---|---|
| **Becomes a relation:** level, plumb, square, tangent, parallel | The green of today's relation preview | 1 pt dashed | — | Glyph and name: "Horizontal" |
| **Lines up only:** points, extensions, object edges and middles | Magenta, softened, as sheets use for drawings in line | 1 pt dashed | Small + | "Level with midpoint · 4'-0"" |
| **Equal gaps** | Magenta | 1 pt solid bars with end ticks, one per gap | — | The gap, once: "= 2'-6"" |
| **Locked direction** | Red for X and green for Y as today; the guide's own colour otherwise | 1 pt **solid**, the width of the canvas | — | Adds "· locked" |
| **Where it lands** | Orange snap marker, as today | — | — | The snap's name |

- **Why magenta.** Blue means "can still move", red "conflict" and orange "snap". Magenta is
  free on the canvas, and dimension labels and sheet views can use it too, so a guide looks the
  same everywhere.
- **Dashes mean suggested, solid means held.** This also works without colour.
- A guide runs from its source to 16 pt past the pointer, not across the canvas. For an object,
  the edge it lines up with is lit too.
- The label stays in the existing cursor label and gives the distance from the source, so you
  can often skip measuring. No glow, blur or bouncing in. All sizes are in points, checked at
  3440x1440 and 4K.

### 3.4 Locking and keys

**Hold Shift to keep the direction you're on.** If a guide shows, Shift holds it. If none does,
Shift holds the nearest 45°. That joins SketchUp's habit and Illustrator's. While held, hover
any point to go level with it along the line; Drift already does this for X and Y.

| Key | While drawing or moving |
|---|---|
| Shift (hold) | Keep this direction, or the nearest 45° |
| X, Y | Lock an axis, as today, now in every two-point tool |
| Alt (hold) | Place freely: no snaps, no guides |
| Ctrl (hold) | Flip Auto merge, as today |
| Typed length | Goes along the guide or the lock |

Shift keeps its own meaning where it has one: adding to a selection, scaling in proportion,
chain dimensions, sheet notes' extra leaders. Arrow keys stay with nudging. X still mirrors a
block being placed, so Shift is the lock there.

### 3.5 Moving and placing: objects and gaps

**Lining up.** What moves offers its base point first, then its box: left, middle, right, top,
middle, bottom. Nearby objects offer the same. An object here is a block copy, a group, or a
closed shape. Straight level or plumb edges, such as a wall face, count by themselves. The base
point wins ties, because you chose it.

**Equal gaps.** When the moving object sits in a row with two others, it stops where the gaps
match: between them, or the same distance beyond. Same for columns. The neighbours must overlap
it across the row.

**Only nearby objects in view count:** the closest 24. That keeps it calm as well as fast.

If relations stop the geometry short of a guide, the guide isn't drawn (rule 1). Line up, then
let go: **a move never adds a relation.**

### 3.6 When a guide becomes a relation

| Guide | Relation, with Auto relations on |
|---|---|
| Level or plumb from your own start | Horizontal or Vertical |
| Square or tangent to the curve you drew on from | Perpendicular or Tangent |
| Parallel to a line you rested on (new) | Parallel |
| Stopped on a curve, where a guide crosses it | The direction's relation, and On curve |
| Level with another point, extension, object edge, equal gap, 45° | **None** |
| Anything during a move or block placement | **None** |

**The change to make: a relation may not move geometry that was already there.** When a segment
ends on an existing point of *other* geometry, it gets Horizontal only if it is already exactly
level. The label then says "Endpoint · Horizontal", or just "Endpoint". Closing your own loop
keeps today's forgiving behaviour (#204), since all of it was just drawn. Curves no longer need
forgiving, because the end goes where level truly meets the curve.

### 3.7 Speed

Nothing here searches the drawing for sources; five are known. Curves come from the index query
the snap already makes. For moves, neighbours' edges are gathered when the move starts or the
view changes, sorted, and then looked up.

- **Budget:** guides add under 0.5 ms a frame on the 10,000-curve test sketch, in a new ignored
  baseline (`perf_guides`).
- **Watch:** block snapping already walks every copy each frame (`blocks.rs:206`). Slice 8 must
  share that work, not repeat it.
- Guides change only *where* a drag asks to go, never how it is solved. #253's slow drags on
  big drawings are a separate matter.

### 3.8 Preferences

One **Smart guides** switch on the status bar, next to Snap kinds, on by default. Its menu has
three checks: **Points and directions**, **Objects**, **Equal gaps**. They are app preferences,
kept like the snap kinds. Keys: none by default; F11 in the AutoCAD keys; Ctrl+U in the
Illustrator keys, taking over from Perpendicular & tangent.

No sliders for reach or waiting time to begin with. If the defaults feel wrong in the dev build,
fix the defaults.

## 4. Slices

Ranked by value against risk, and best built in this order. Tiers are from `scripts/tier.py`
on the files each slice should touch; the PR's real paths decide. **No slice touches a solver
file.** Those marked **drag** change what a drag aims for, so they run the perf baselines
(`cargo test -- --ignored`) and put the numbers in the PR, as CLAUDE.md asks. Any slice that
edits `crates/drift-edit/src/editor/` also runs the heavy drag matrix.

| # | Slice | Done when | Value | Risk | Tier |
|---|---|---|---|---|---|
| 1 | **Moves land on their guides** (B1, B2). A guide is drawn only if the geometry reached it, and never while rotating | `a_move_lands_on_the_guide_it_shows` (G and mouse drag, grid on and off); `a_move_stopped_short_shows_no_guide`; `rotating_shows_no_alignment_guide` | High | Low | auto, **drag** |
| 2 | **Drawing guides tell the truth** (B5, B6, B8). Both sources drawn; marker where the click lands | `a_vertical_line_shows_the_guide_that_sets_its_length`; `a_locked_line_shows_what_it_is_level_with`; `the_marker_is_where_the_click_lands_with_grid_snap` | High | Low | auto |
| 3 | **Chosen, visible sources** (B10, §3.1). Rest to add, + marker, live entities, the list's rules. Correct the user guide | `passing_over_a_point_adds_no_source`; `resting_adds_a_marked_source`; `a_deleted_source_makes_no_guide`; `undo_moves_a_source_back` | High | Low | auto |
| 4 | **Guides work with geometry** (B4, B7, B9, §3.2). One deciding function, crossings, holding | `a_level_line_stops_where_it_meets_a_wall_face`; `a_45_degree_line_stops_level_with_a_source`; `a_guide_holds_on_small_moves`; `an_off_grid_source_still_guides_with_grid_snap`; today's snap tests pass, or the PR lists each change | High | Medium | auto, **drag** |
| 5 | **Relations never move what was there** (B3, §3.6) | `a_relation_never_moves_the_geometry_it_lands_on`; `closing_your_own_loop_keeps_its_horizontal`; the #204 and #306 tests pass | High | Medium | auto |
| 6 | **One look, one label** (§3.3), dimension labels included | At 3440x1440 and 4K, light and dark: each row of the §3.3 table built so far matches, by screenshot in the PR; `the_label_names_what_it_is_level_with` | Medium | Low | auto |
| 7 | **Shift holds the direction; X and Y everywhere** (§3.4) | `shift_holds_the_guide_that_shows`; `shift_without_a_guide_holds_45_degrees`; X and Y lock Pen, Slot, Measure and Mirror's axis; Shift still adds to a selection | High | Medium | auto, **drag** |
| 8 | **Line up whole objects** when moving or placing (§3.5) | `a_copy_lines_up_its_middle_with_anothers`; `a_groups_edge_lines_up_with_a_wall_face`; `nothing_moving_is_a_source`; `perf_guides` within budget | High | Medium | auto, **drag** |
| 9 | **The switch and its menu** (§3.8) | Off, no smart guide shows in any tool; the setting survives a restart; F11 and Ctrl+U work in their key sets | Medium | Low | **gated** (`document.rs` stores preferences) |
| 10 | **Equal gaps** (§3.5) | `a_third_copy_stops_at_an_equal_gap`; `a_copy_stops_centred_between_two`; both gaps drawn with their size | Medium | Medium | auto, **drag** |
| 11 | **Intersection snap, parallel and extension guides** | `two_crossing_lines_snap_where_they_cross`; resting on a line then drawing beside it gives a Parallel guide and relation; resting on an end offers its line's extension, no relation | Medium | Medium | auto |
| 12 | **Sheets use the same guides.** Same look, and Alt places freely (Ctrl still works there) | Sheet views and dimension labels place freely with Alt; one drawing function for all guides | Low | Low | auto |

**If you approve only a few: 1 to 4.** They fix the trust problem, add no new ideas to learn,
and can stop there. Slices 5 and 7 are the next most worthwhile. Slices 1, 2, 3, 5 and 9 don't
depend on each other, but most share `view.rs` or `line.rs`, so run them one after another. 10
needs 8; 12 needs 6. If 9 comes before 8 and 10, its menu shows only what exists.

Slices 8, 10 and 11 go furthest past repair. This note counts them as making guides complete rather than
a new feature area, but that is the owner's call (decision 5).

## 5. Decisions for the owner

| # | Question | Recommendation |
|---|---|---|
| 1 | Rest to add a source, or touch, as AutoCAD does? | **Rest,** about 250 ms. Touching is what fills the list by accident. Tune it in the dev build |
| 2 | Should a relation be refused when it would move existing geometry? It narrows #204 | **Yes,** except closing your own loop |
| 3 | Should lining up with a point add a relation? The solver has level and plumb relations between two points, and Onshape infers them | **No.** Most alignments are passing. SolidWorks makes the same split |
| 4 | Shift to hold a direction, knowing Onshape uses Shift to switch guides *off*? | **Yes.** Alt already does that here, and Shift matches SketchUp and Illustrator |
| 5 | Do slices 8, 10 and 11 fit the usability and bugs focus? | **8 yes,** it is what people expect of smart guides. 10 and 11 after trying 1 to 8 |
| 6 | Magenta for lining up? | **Yes,** judged on screen in slice 6 |

## 6. Risks

- **Muscle memory.** Slice 4 changes what wins near curves. Its PR lists every changed case, and
  it should get a day in the dev build before the owner merges or lets it merge.
- **Auto-tier PRs merge themselves.** Open 4, 5 and 7 as drafts so they wait to be tried.
- **Resting may feel slow** to a fast user. Clicked points count at once, which covers most
  chains.
- **Clutter near dense furniture.** Held down by two guides, one label and the 24-object limit.
- **Shift in a mouse drag** means "add to the selection" at the press. Only Shift pressed *after*
  the drag starts should lock.

## 7. Not checked

- I did not use Drift by hand, so the feel (reach, waiting time, colours) is proposed, not tried.
- B2 is from reading only. B3's numbers are one case each in a tiny sketch.
- Fusion's hover guides weren't confirmed. Illustrator's and SolidWorks' own help pages couldn't
  be read; those rows rest on search summaries of them and on reseller blogs.
- No timings were taken. The 0.5 ms budget is a target.

## Sources

AutoCAD: [tracking points, 2024](https://help.autodesk.com/cloudhelp/2024/ENU/AutoCAD-LT/files/GUID-665DC37F-8C3E-414A-9369-72A13C0BE07A.htm),
[2015 Mac (the limit of seven)](https://help.autodesk.com/cloudhelp/2015/ENU/AutoCAD-MAC-Core/files/GUID-665DC37F-8C3E-414A-9369-72A13C0BE07A.htm) ·
SketchUp: [drawing basics](https://help.sketchup.com/en/sketchup/introducing-drawing-basics-and-concepts) ·
Onshape: [automatic inferencing](https://cad.onshape.com/help/Content/Sketch/automatic_inferencing.htm) ·
SolidWorks: [Hawk Ridge](https://hawkridgesys.com/blog/sketching-basics-in-solidworks),
[CATI](https://www.cati.com/?p=120362) ·
Fusion: [Autodesk quick tip](https://www.autodesk.com/products/fusion-360/blog/?p=5703) ·
Illustrator: [Smart Guides options](https://helpx.adobe.com/lv/illustrator/desktop/measure-and-align/grids-and-guides/smart-guides-options.html) ·
Affinity: [snapping (V1)](https://affinity.help/designer/en-US.lproj/pages/DesignAids/snapping.html) ·
Figma: [measuring distances](https://help.figma.com/hc/en-us/articles/360039956974)
