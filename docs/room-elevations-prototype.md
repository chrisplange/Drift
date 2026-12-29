# Room elevations from the plan: prototype note

*Written 2026-12-29 on `claude/youthful-curie-eefcz3`. A prototype, not for merging as it is. Off
until ticked in Preferences → Experimental → **Draw a room's elevations from its plan**.*

**The question.** Someone who draws plans and will never learn a modeller has to draw every
interior elevation again by hand, and again when the plan changes. Can Drift draw them from the
plan, let her draw on them loosely, and keep her work when the plan changes?

**What it does.** Pick a room → **Draw elevations** in the Inspector (or right-click an elevation
mark in a room → **Make view**). Drift asks once for heights the plan doesn't say, then draws all
four walls with their doors, windows and cabinets. After every edit of the plan they are drawn again,
in the same undo step. A click on a window or a cabinet in an elevation picks it in the plan.

## How

1. `drift_edit::room_views` reads the room out of the plan: the wall faces round the mark, stood up
   to their height; openings at their sills and heads; each block that has a `Height` value (and
   `AboveFloor`), as a box with drawn fronts. The library's cabinets have those values now.
2. `drift_io::model::rooms` draws that as a 3D model, in memory, with the hidden-line code that
   draws models from files. The model is never saved or shown.
3. Every face is named for the thing it is of (`o3/sash 1`, `i7/door 2`), so a line is known again by
   whose edge it is and which side, never by where it is.
4. The record is a `ModelSource` as a file's model has, under a file name no file can have
   (`<plan>`): no change to the file format. What is related to a line, or measures it, follows by
   `model_views`, as for a model from Blender.

## What becomes of loose linework

Curves joined to each other are a piece; so is a text, a note without a leader, and a block copy.

| The piece is | It |
|---|---|
| on a window, door or cabinet, or close round one (250 mm) | goes with it; flagged if that changed size, or if it is carried over something else |
| at one end of the wall: ceiling, floor or a side (50 mm) | goes with that end |
| right across, from one end to the other | stays; flagged if the wall's length or height changed |
| anywhere else on the wall | stays; flagged if something that moved is within 50 mm |

Flagged pieces are left as they are, said in the status bar and picked with a click there.

## What it showed

- Three alike windows moved by just their spacing stay themselves, dimensions and all. (Matched by
  position, as model views are, two of three dimensions ended on another window.)
- Following an edit takes 9 to 13 ms on the sample kitchen (release, 4-core cloud machine; 10
  cabinets and appliances, four elevations, 92 lines).
- The rules above were wrong four times before pictures showed it: a lamp left hanging 1 ft under a
  raised ceiling, tile that no longer reached the wall, a casing carried over a cabinet, flags gone at the next edit. Expect more of these
  in a real drawing. This is where the work is, not in the 3D.

## Not done

- **Lines of an elevation show as free** (blue, in the DOF count) and can be dragged; they are put back
  after. They should be constants, as a linked view's guides are: solver tier.
- **What is drawn on a window isn't hidden** by a cabinet that comes before it.
- **Resizing** never stretches a piece: it only says so.
- **Placing in an elevation** doesn't put anything in the plan yet.
- **Cabinets** are plain doors: no drawers, panels, handles or fillers. A block without a `Height`
  isn't drawn; how many is said.
- **The view through an opening** is blank. No soffits, sloped ceilings or trim (#1013).
- **Curved walls** are drawn in the code but weren't tried. Rooms bounded by drawn lines aren't done.
- Several rooms are followed on every edit, whichever it touched; not measured on a big plan.
- Older builds would offer to update these views from a file.

## To decide before building it for real

1. PLAN.md §1 rules out 3D and walls-design.md freezes walls. This needs "no 3D modelling" instead.
2. Linked views slices 5 and 6 (wall corners, automatic guides) would do the same job for buildings by
   hand. Slice 4 stays useful for details.
3. Whether loose work should follow by these rules at all, or only once it is said what it belongs to.

## Trying it

`cargo test -p drift-app room_views_demo -- --ignored` writes the sample kitchen to
`target/tmp/rooms/0-plan.drift`. `cargo run --release -p drift-edit --example room_views --
target/tmp/rooms/0-plan.drift out 2133.6 2336.8` runs the sequence of edits and draws each state.
