# Quick alignment: design note

*Written 2026-12-15 against `main` at 33d9ddb, then reviewed separately for ease of use (§8).*
For the owner's review, slice by slice. No product code changes with this note.

**The short version.** Drift can make two things flush or parallel only by relating them for
good. This note adds an **Align** tool: click what stays, then click what should line up with
it. Each click moves one thing, exactly, and stores no relation between the two. A padlock
appears afterwards for the times you do want it kept. With two things already picked, the same
is one click on the quick bar. Moves and turns then learn to follow lines you rest on, as
drawing does. No solver file changes.

**The test.** Three chairs, a table and a wall, none square to each other. Put all four flush
with the wall's face in six actions: one key and five clicks. No chair ends up in the wall, the
table keeps its shape, nothing else moves, and one undo takes back one chair.

Names in this note: the **reference** is what stays. A **target** is what moves. **Flush** means
on the same line.

---

## 1. What Drift does today

| To get | Today | Actions |
|---|---|---|
| Two edges flush, nothing kept | Pick one, Shift+click the other, click **Collinear**, then find and delete the relation | 5 or more |
| The same, kept | Pick one, Shift+click the other, click **Collinear** (the last picked stays) | 3 |
| A shape flush with a wall | Drag it until its edge lines up (smart guides) | 1 drag, if both are level or plumb |
| A block copy square to a slanted wall | R, R, pick the reference point, aim | 4 or more: copies take no relations |

What is already there to build on:

- **One-off sizes.** With Auto relations off, a size typed in the Inspector changes the geometry
  and leaves no dimension (`resize_once`, `editor/constraints.rs:1964`).
- **A padlock.** Temporary dimensions on the canvas have one that makes them permanent
  (`app/temp_dims_ui.rs`).
- **Marked lines.** Smart guides let you rest on a line to extend it or draw parallel to it
  (slice 11, PR #712, not merged when this was written).

### 1.1 What the others do

| Tool | How |
|---|---|
| **Revit** Align | Click the reference, then the target. Ctrl for several. A padlock shows until you do something else. Esc once starts a new alignment, twice leaves |
| **SketchUp** | Down arrow locks a move to the direction of an edge you point at; Shift locks the one that shows |
| **AutoCAD** ALIGN, **Rhino** Orient | Two points on the object, then the two places they go: move and turn at once |
| **Illustrator** | Pick several, click one again to make it the key object, press an align button |

Align follows Revit. The quick bar (§2.6) covers Illustrator's order: pick first, then say what.

### 1.2 Two ways to make a one-off change, tried

Throwaway tests on this commit, one small case each:

| Case | A. Add a relation, solve, delete it | B. Work out the move, make it as a drag does |
|---|---|---|
| Side of a rectangle, flush | Right | Exact, reference untouched |
| Whole rectangle, flush | Not possible: a relation holds a side | Exact, keeps its shape |
| Two unrelated wall faces, 400 apart | **Both walls tilted, and neither stayed put** | Exact, reference untouched |
| Target fixed in place | **The reference moved instead** | Didn't move: easy to detect |
| Level rectangle made parallel to a slanted line | **The reference was turned level** | Not tried: a drag doesn't turn |
| Target dimensioned 20 from the reference | Slid 20 sideways to keep the 20 | Dragged the reference along: easy to detect |
| Side of an unrelated rectangle made parallel | The rectangle came out lopsided | Not tried |

Turning a whole related rectangle with the code Rotate uses was exact, and took its four level
and plumb relations off. Way A took 130 to 175 ms on the 10,000-curve sketch.

**So Align uses B, and Rotate's code for turns.** A isn't safe for this.

---

## 2. The Align tool

### 2.1 How it goes

1. Press **Shift+A**, or click **Align** in the rail (Transform, in Mirror's flyout) or the Modify menu, or type AL. The
   hint says *Click what stays*.
2. Click an edge. It stays lit, with a small tag: **Stays**.
3. Hover the target. A ghost shows where it would land, and the label names what moves:
   *Chair moves · Flush*.
4. Click. It moves there. The reference stays, so click the next target, and the next.

| Key | Does |
|---|---|
| Esc, or right-click | Lets go of the reference. Again: leaves the tool |
| Enter | Leaves the tool |
| Ctrl+Z | Takes back the last alignment. The reference stays |
| Tab | Steps through edges lying on top of each other; the label names each |
| P | Switches between Flush and Parallel |
| Space | Flips the ghost to the other side of the line |
| Type a distance | Leaves that gap: *2"* puts targets two inches off the line |

A click on empty canvas does nothing but repeat the hint.

Starting the tool clears whatever was picked. A forgotten pick would otherwise change what
moves. To move several things as one, group them.

### 2.2 Flush, or only parallel

Two small choices sit in the tool's bar while it is active:

- **Flush / Parallel.** Flush turns the target if needed and puts it on the line. Parallel turns
  it about its own middle and leaves it where it is.
- **Whole / Side.** See §2.3.

They are clicks, so nobody has to hold a key while aiming on a trackpad. Both go back to Flush
and Whole each time the tool starts, so a past choice can't surprise you.

**It stays on its own side.** The target's body ends up on the side of the line it is on now,
even if that means the longer turn, so a chair in the room never lands in the wall. Space flips
it. A lone line has no body, and turns the short way.

### 2.3 What moves

| You click an edge of | What moves |
|---|---|
| A block copy, or a group | All of it |
| A closed shape: rectangle, polygon, any ring of curves | **The whole shape** |
| A loose line, or one joined to others in no closed shape | That line; what it joins stretches, as in a drag |
| A wall's face | The wall. Joined walls follow |
| A circle or arc | It, by its centre. It is never resized |

**Side** moves only the clicked side of a closed shape, and the shape stretches. It is for
resizing a shape up to a line. It can't turn a side, since that would distort the shape: the
label says *Not parallel: use Whole*.

**Refused, with the reason:** pieces of an offset (*move its source*), fillets, doors and
windows, a wall that needs turning while others join it, text and notes, and anything on a
locked layer.

### 2.4 Points and middles

An edge wins over the points on it, because people aim at the middle of an edge. A middle counts
only close to its marker, the tighter reach Select already uses.

| Reference | Target | Result |
|---|---|---|
| Edge | Edge, or its middle | Flush |
| Middle of an edge | Edge | Flush: the middle is ignored |
| Middle of an edge | Middle of an edge | **Flush and centred** |
| Middle of an edge | Centre, or a loose point | Centred on it, sliding along the edge's direction |
| Edge | Centre, loose point, or an end picked with Tab | The point comes onto the line |
| Centre or loose point | Any point | Level or plumb, whichever is nearer. The label says *Level · Y for plumb* |

So a sofa goes flush and centred on a wall in three actions: the key, the wall's middle, the
middle of the sofa's back. Only Centred slides along the line. Flush never does.

### 2.5 Relations, and what could go wrong

| Case | What Align does |
|---|---|
| Relations let it move and pull other things along | It moves, as in a drag |
| Relations hold the target | Nothing moves. *Can't align: held by Fix*, or whichever it is, and that lights up |
| It could get there only by moving the reference | Nothing moves. *Can't align: the reference would move* |
| Already in line | Nothing moves. *Already flush* |
| The target is the reference, or part of the same thing | Not offered |

**After each click Drift checks two things:** the target is where the ghost was, and the
reference hasn't moved. If either fails, everything goes back.

**A turned shape stays square.** A rectangle is held square only by its level and plumb
relations. Turned, it can't keep them, and Rotate simply drops them, so a later corner drag can
skew it. Align replaces them with relations inside the shape: its sides stay parallel and square
to *each other*. Level and plumb dimensions become plain lengths of the same size. The status bar
says so. Nothing ties the shape to the reference.

**Undo.** Each click is one step, named **Align**. Today Ctrl+Z first cancels a tool that is
mid-step, and Tab switches to Select, so the tool has to handle both itself.

### 2.6 With things already picked

Pick the things to move, then what should stay, last. The quick bar and the canvas menu offer
**Flush once** and **Parallel once** beside the permanent relations. One click, the last picked
stays (as with relations), and nothing is kept.

*Since then (#925):* these two folded into the **Keep / Once** switch, which does the same for
every relation: Once with Collinear is Flush once, and Once with Parallel is Parallel once.

---

## 3. The padlock

After an alignment, a small open padlock sits beside it. Click it and it closes: the relation is
added as an undo step of its own. Nothing moves, because it is already met.

- It shows for the last alignment only, and goes when you do anything else.
- **Click only, no key.** Keys near it start tools, and a slip would add a relation you didn't
  want. It ignores clicks while a target is lit under the pointer.
- Flush gives Collinear, Parallel gives Parallel, a point on a line gives On curve, and level or
  plumb gives Horizontal or Vertical between the points.
- **No padlock where no relation can hold it:** block copies, underlays, Centred, and a gap.

It is the same padlock as on temporary dimensions.

---

## 4. Following a line while moving and turning

Drawing does this already: rest on a line until it lights up, and new lines come out parallel to
it. These bring it to existing geometry.

- **Move (G, or a drag).** With a line marked, a move heading nearly along it runs exactly
  parallel to it.
- **Rotate (R).** With a line marked, the turn catches where a straight edge of what is turning
  comes **parallel or square** to it, within the 2° that the 15° steps already use. The turn
  holds still while the pointer rests on a line, so marking one doesn't swing the geometry.
- **Holding it.** Smart guides slice 7 makes Shift hold the direction that shows. This note adds
  no key.

No relation is added, as with every guide during a move.

---

## 5. Soft relations, later

The owner's wider idea is a relation that lines things up but gives way. That is solver work, and
**not proposed here**. Align covers the everyday need without it.

What keeps the door open at no cost:

- Align's core is *reference, target, kind → where it goes*. A soft relation could store exactly
  those three.
- The solver already has preferences that give way: kept lengths, radii and directions. A soft
  relation would be one more, ranked below every real relation.
- It would also need a place in the file format (gated), and a rule for two that disagree.

---

## 6. Slices

Tiers are from `scripts/tier.py` on the files each should touch. **No slice edits a solver
file.** They call the drag and turn code, so slices 1, 2 and 6 run the perf baselines. If a case
can only be fixed inside the solver, that case is refused and raised separately.

| # | Slice | Done when | Tier |
|---|---|---|---|
| 1 | **The engine, with nothing on screen.** Flush and Parallel for everything in §2.3; staying on its side; staying square; the two checks | `flush_is_exact_for_each_kind`; `the_body_stays_on_its_side`; `a_turned_rectangle_stays_square`; `the_reference_never_moves`; `a_refusal_changes_nothing`; `nothing_ties_target_to_reference` | auto |
| 2 | **The tool.** Reference, ghost, label, choices, Tab, Space, Esc, right-click, rail, menu and key | The test at the top, run on the canvas; `undo_keeps_the_reference`; `tab_stays_in_align`; `right_click_lets_go_then_leaves`; `starting_clears_the_pick` | auto |
| 3 | **With things picked.** Flush once and Parallel once on the quick bar and canvas menu (now Collinear and Parallel with the switch on Once, #925) | `once_on_the_bar_keeps_the_last_picked_and_adds_nothing` | auto |
| 4 | **Middles, points and gaps** (§2.4) | `a_sofa_is_flush_and_centred_in_one_click`; `aiming_at_a_middle_still_gives_flush`; `a_typed_gap_is_left` | auto |
| 5 | **The padlock** (§3) | `the_padlock_adds_the_relation_and_nothing_moves`; `no_padlock_on_a_block_copy` | auto |
| 6 | **Moves and turns follow marked lines** (§4). Needs PR #712 | `a_move_runs_parallel_to_a_marked_line`; `a_turn_catches_parallel_and_square`; `marking_a_line_does_not_turn_anything` | auto |

Best first: **1 to 3.** They cover "make this flush or parallel with that", both ways round. Auto
PRs merge themselves, so 2 to 6 should open as drafts to try first.

---

## 7. Decisions for the owner

| # | Question | Recommendation |
|---|---|---|
| 1 | Reference first in the tool, though Drift's relations keep the *last* picked? | **First,** as Revit does: each further target is then one click. The *Stays* tag and the label guard against mixing them up |
| 2 | Does clicking a side move the whole closed shape? | **Yes.** Otherwise a table moves on the first click and changes size on the second |
| 3 | May Align swap a turned shape's level and plumb relations for square and parallel ones inside it? | **Yes.** Otherwise it can skew later. Rotate could do the same, as separate work |
| 4 | Should starting Align clear the pick? | **Yes.** Grouping, or the quick bar, covers moving several |
| 5 | Shift+A as the key? | **Yes.** It is free in the default keys |
| 6 | Is the typed gap worth having now? | **Yes, in slice 4.** "Two inches off the wall" is common, and Revit needs a second step for it |

---

## 8. The review, and what changed

A separate reviewer read the first draft and the code, without the reasoning behind it, and
looked only at ease of use. It found 18 things; 8 were serious.

| # | Finding | What was done |
|---|---|---|
| 1 | High: one click moved a shape, the next resized it | Whole is the default; Side is a visible choice (§2.2, §2.3) |
| 2 | High: a turned rectangle is no longer held square | Relations inside the shape replace the lost ones (§2.5) |
| 3 | High: Ctrl+Z would drop the reference, Tab would leave the tool | Both specified, with tests (§2.5, slice 2) |
| 4 | High: L for the padlock also starts Line | No key (§3) |
| 5 | High: aiming at an edge's middle gave a different result | Edges win; the table covers the pairs (§2.4) |
| 6 | High: picking in the wrong order moves the wall | *Stays* tag, and the label names what moves. **Not taken:** a swap key. Ctrl+Z, Esc and two clicks fix it without another key |
| 7 | High: no way to reach edges lying on each other | Tab steps through them (§2.1) |
| 8 | High: a chair could land inside the wall | It stays on its side; Space flips it (§2.2) |
| 9 | Medium: Parallel was hidden behind Ctrl, and both held keys clash | Clickable choices, and P. No held keys |
| 10 | Medium: hard to find, and slow with two things picked | Rail button; the quick bar slice (§2.6) |
| 11 | Medium: a leftover pick changed what moves | Starting clears it |
| 12 | Medium: right-click, Enter and empty clicks undefined | Defined (§2.1) |
| 13 | Medium: centring a sofa took six actions | Three: middle to middle is flush and centred |
| 14 | Medium: X and Y are ambiguous | The label names the result |
| 15 | Medium: "as a drag does" is wrong for circles, offsets and openings | Each listed (§2.3) |
| 16 | Medium: the first slice couldn't turn anything | Slices recut: engine first, then the tool |
| 17 | Low: Rotate's catch is 2°, and marking would swing the geometry | Corrected; the turn holds still (§4) |
| 18 | Low: no way to leave a gap | Type a distance (§2.1) |

The reviewer checked by reading, not by running anything. The changes made in answer have not
had a second review.

---

## 9. Not checked

- §1.2 is one small case each. Not tried: groups and block copies through this path, joined
  walls, turning walls, and swapping relations to keep a shape square.
- The ghost shows the thing you clicked, not what it pulls along, such as joined walls. Showing
  those means solving on every hover. The label can say *and joined walls*.
- P starts the Pen elsewhere. Inside Align it switches Flush and Parallel, as Line takes A and L
  for itself. If that grates in use, drop the key and keep the click.
- Illustrator's row rests on forum posts. AutoCAD's and Revit's are from Autodesk's help,
  SketchUp's and Rhino's from theirs.

## Sources

- Revit: [Align Elements](https://help.autodesk.com/cloudhelp/2025/ENU/Revit-Model/files/GUID-9C867721-1970-4ECC-90F1-3C112B9EC2E6.htm)
- SketchUp: [Drawing basics and concepts](https://help.sketchup.com/en/sketchup/introducing-drawing-basics-and-concepts)
- AutoCAD: [ALIGN](https://help.autodesk.com/cloudhelp/2027/ENU/AutoCAD-LT/files/GUID-D0FA10D5-76EE-4B80-A285-43C7F39916DB.htm)
- Rhino: [Orient](https://docs.mcneel.com/rhino/8/help/en-us/commands/orient.htm)
- Illustrator: [Using Align to Key Object](https://creativepro.com/using-align-to-key-object-in-illustrator/), [Adobe community](https://community.adobe.com/t5/illustrator-discussions/align-to-key-object-set-preferences/m-p/14139968)
