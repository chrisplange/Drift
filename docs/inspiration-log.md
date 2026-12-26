# Drift: inspiration features and changes (draft, 2026-12-02)

Ideas and fixes for Drift that came out of examining Lapin BIM, CreaBIM and OpenConstructionDesign (OCD). Written against Drift main 70a52f1. Nothing here is decided or scheduled.

**Where this came from.** Reading the three projects' public code and documents, and running Lapin 0.1.2389, CreaBIM 1.2.1 and OCD (its build reports 1.4.1) in one short session each. It is a holding list: nothing here is filed unless section 5 says so.

**How far to trust it.** Every entry was checked against Drift's code, but most were read, not run. "Seen running" marks what was seen in one of the three apps. Treat a bug lead as a lead: start with a failing test. The bugs that were reproduced are already filed (section 5).

**Ideas only.** Lapin is MIT, CreaBIM is GPL-3.0-or-later and OCD is AGPL-3.0-only. Entries describe behaviour; nothing is copied, and code should be written fresh.

| Word | Meaning |
|---|---|
| ready | fits the current phase (usability and bugs) and needs no ruling; file or pick up as is |
| needs decision | needs a ruling from the owner first (section 3) |
| later | fits Drift, but waits on something |
| parked | a new feature area, or no need shown; kept so it isn't rediscovered |
| tier | the likely merge tier; `.github/tiers.txt` decides |

**150 entries:** 74 ready, 47 need a decision, 20 later, 9 parked. 38 of them are bug leads.

## 1. What to keep

In one short session with each app, all three had four to six rows of bars round the drawing; in Lapin and OCD a value appeared in two or three places and a floating strip covered part of the drawing. Drift should keep these:

- one value in one place;
- few bars, and nothing floating over what is picked, snapped or labelled;
- one command registry, so each action has one name;
- walls joined at nodes rather than in pairs;
- one question per action, and boxes closing with Esc (two don't yet, see U-05);
- one Rust process, versioned files and whole-session autosave.

## 2. Best next

New work only, in suggested order. The filed issues in section 5 come first where they overlap.

| # | Entry | Why first |
|---|---|---|
| 1 | D-10 Opening's canvas offset can show one distance and set another | A dimension on a new feature can set something other than what it shows |
| 2 | U-01 Show messages and errors while a sheet is open, with U-02 | A failed export appears to say nothing on a sheet |
| 3 | U-05 Make Esc and key blocking cover Report a problem and Drawings left open | Delete can reach the drawing behind an open box |
| 4 | D-17 Comma in a typed value: 1,000 becomes 1 | Wrong length with little to notice; needs one ruling; goes with #594 |
| 5 | C-02 Autosave the last edit even when nothing repaints | A real window for losing the last edit; one delayed repaint closes it |
| 6 | D-08 Copying or cutting a single picked door seems to copy nothing | Cut removes the door and puts an empty drawing on the clipboard |
| 7 | O-01 Use one rounding rule for every shown size | Equal sizes can print differently |
| 8 | D-04 Extend: skip hidden layers and use Trim's end tolerance | A clear fault in an everyday tool |
| 9 | U-04 Light no line-kind button when the picked curves differ, with U-07 | The Inspector says something untrue; a concrete first slice for #425 |
| 10 | O-18 Start a new sheet on the last sheet's paper and title block, with O-13 | 24 x 36 in can't be chosen at all today |
| 11 | C-04 Make the last three egui color pickers one undo step | Each color drag fills the undo history |
| 12 | O-11 Fit long text in ISO and ASME title blocks and revisions, with the test in O-21 | Visible fault on a print; the Modern block already has the check |

**Reserve, in order:** O-05 calibrating leaves blocks and hatches behind (the worst silent result, but gated and medium); O-12 variables that make a size zero; C-08 say why Drift could not start; D-09 an opening's old type name; O-23 the #345 hatch window, if `later` is lifted; U-09 the reporting-only layout test; C-03 area edge ordering, tests first.

## 3. Decisions for the owner

1. **Comma in a typed value** (D-17): refuse 1,000 (recommended), decimal comma, or next field.
2. **Error messages** (U-11, U-22): how they leave (next edit, Esc, click), whether a recent list is wanted, and marks by kind.
3. **#425** needs a "Done when". Candidates: U-12 count chips, U-13 label column, U-14 prose out of panels, U-15 reach chips, U-16 list filter and not-placed split, U-17 place on any sheet, U-18 view controls in the sheet's top bar, O-31 block swap list.
4. **New snaps and guides as one set** (D-27, D-30, D-28; D-35 later): intersection first is the suggestion.
5. **Relations that refuse** (D-19, D-20, D-31): #513's triggers, whether naming the culprit belongs in #534 or its own issue, and the one rule, including Fix.
6. **#589** (D-22, D-24, D-23): face or centreline by default; what filleting a wall does to an opening; gaps on both sides of an opening (outside #589, and walls are frozen).
7. **Opening formulas** (D-25, D-18): keep an offset's formula or say it wasn't kept; what happens when a width no longer fits.
8. **Blocks** (O-30, section 4): same-name paste; whether an edited library block wins; the open points for #607.
9. **Sheets**: first sheet size for imperial (part of O-18), pinned views (U-23), fixed view numbers (O-27), editing title block cells in place (U-19), one PDF per sheet (O-28). Which of these count as usability?
10. **#426** (O-24, O-25, O-26): reset label position now or after its review; number avoidance; a live-value token.
11. **Labelled `later`**: lift it for #345 (O-23)? #445 and #289 can stay. #485's anchor (O-33).
12. **Small rulings**: long offset mitres (D-21), interface scale (U-25), graphics fallback (C-30), pasting all lines (O-32), wheel zoom (D-26), F1 help (U-21), empty-canvas card (U-24), palette navigation (U-20), select similar (D-29), font subsetting (O-29).
13. **AI link**: undo past its own steps (C-28), and a change receipt (C-29).
14. **Process**: public wording (C-31), a limits page (C-32), perf notes (C-33).

## 4. Notes for #607 (parametric blocks)

#607 already holds the design. These points, from the three apps and from reading Drift, aren't settled in it:

- **Axes.** Relations should be edited in the block's own axes. In an in-place edit of a turned copy, Horizontal and Vertical mean something else.
- **Crossed parts.** Parts can pass through each other at small sizes and still solve (OCD's parts can fold over, read in code only; Lapin 0.1.2389 accepted a 300 mm wide five-seat sofa, seen running). #607 rejects flips and degenerate results, not overlaps. Value limits are in its slice 3.
- **Derived blocks.** The alternative is to write each used size as an ordinary block, which leaves copies, caches and export unchanged. #607 stores overrides on the copy and evaluates with a cache, and its export slice already writes one block per distinct set. Worth one line in the issue on why.
- **Fragments.** Copying a fragment drops point fixes as well as the formulas in #606. A stored sketch could lose them the same way.
- **Older builds.** If an older build edits the curves, the stored sketch no longer matches. Drop it and say so.
- **#485.** #607 says it bounds #485; link the two (O-33).
- **Small and useful alone.** O-19 Make block says nothing about what it leaves out. O-31 the Definition list as a type picker.
- **What not to copy.** One uniform stretch, object kinds written in code, and sizes shown as text that go stale when scaled.

## 5. Already filed from this work

All open on 2026-12-02: #594 feet-inch typing, #595 AI export over a drawing, #596 save inside a failed batch, #597 offset leaves loose pieces, #598 DXF invisible entities, #599 DXF byte order mark, #600 expression parser, #601 whole fonts in PDF, #602 misspelled AI arguments, #604 undo joins typed edits, #605 pasted opening with a formula, #606 paste drops formulas. Related: #607 parametric blocks.

Entries that add to one of these: D-12, D-13 and D-15 (#594), D-05 (#597), O-34 (#599), O-29 (#601), C-12 (#602).

## 6. Not to copy

| Seen in | What | Drift keeps |
|---|---|---|
| All three | 4 to 6 rows of bars; about 50 unlabelled icons over the tabs (Lapin); strips that cover labels (OCD). Seen running | One top bar, one options bar, a rail, docks, a status bar |
| Lapin, OCD | One value shown in two or three places. Seen running | One home for each value |
| Lapin, CreaBIM | Several programs' habits mixed; differing names for one action | One registry, one name |
| OCD, Lapin | OCD: stacked wizard, tips and tutorial cards (seen running). Lapin: sounds and missions (read in code) | One start card that goes when work starts |
| Lapin | A second "are you sure", and a box that ignores Esc. Seen running | One question; Esc closes (U-05 fixes two that miss it) |
| OCD | A dialog that outlives what it edits. Seen running | Floating windows close with their target |
| OCD | Help text in the app that contradicts the app; 47 locales | Guide on the web, shortcut docs tested |
| CreaBIM, Lapin | Web panels; see-through popups (CreaBIM 1.2.0, since reversed); engine apart from the interface (Lapin) | One native process, opaque menus in the window |
| CreaBIM, OCD, Lapin | Undo history or SQL inside the saved file; a journal per edit | Versioned JSON, whole-session autosave |
| OCD, CreaBIM | One very large app crate, with tool state in statics | Small crates, state on DriftApp |
| CreaBIM, Lapin | Walls joined in pairs (CreaBIM, Lapin), walls held to grids (CreaBIM) | Joins at nodes, walls apart from sketch geometry |
| All three | Their offset, trim and fillet code as a model; unguarded flips of parallel and perpendicular | Drift's checked, refusing versions; #344 stays as ruled |
| CreaBIM, Lapin | Uniform stretch of objects, object kinds in code, cabinet-run families | Rigid blocks now, #607 next; no more library items |
| OCD, Lapin | In-app chat, general scripting with trust prompts | AI as an outside client, each call one undo step |
| Mixed | Wall-clock tests, tests parked as red, silent catches, very long decision logs, aborting on panic | Ignored baselines, red main stops work, decisions on issues |

## 7. Index

| ID | Entry | Status | Kind | Size | Tier | Issue |
|---|---|---|---|---|---|---|
| D-01 | Relations to a door symbol: wrong reason, or kept and ignored | ready | bug lead | small | auto | #534 |
| D-02 | Test whether the rank cutoff explains #593 | ready | bug lead | small | n/a | #593 |
| D-03 | #491: use the both-coordinates test and pin the half-fixed case | ready | bug lead | small | solver | #491 |
| D-04 | Extend: skip hidden layers and use Trim's end tolerance | ready | bug lead | small | auto | - |
| D-05 | #597: notes for the fix beyond the filed cases | ready | bug lead | medium | auto | #597 |
| D-06 | Limit how far a butt joint reaches at a shallow angle | ready | bug lead | small | auto | - |
| D-07 | Join a wall run that crosses itself | ready | bug lead | small | auto | - |
| D-08 | Copying or cutting a single picked door seems to copy nothing | ready | bug lead | small | auto | #589 |
| D-09 | Opening title keeps the old type name after its width changes | ready | bug lead | small | auto | - |
| D-10 | Opening's canvas offset can show one distance and set another | ready | bug lead | small | auto | - |
| D-11 | Answer #513 by trial removal, confirmed by a real solve | ready | change to existing | medium | mixed | #513 |
| D-12 | Accept pasted quote marks, typographic minus and full unit words | ready | change to existing | small | auto | #594 |
| D-13 | Give Drift script the same feet-inches forms as #594 | ready | change to existing | small | gated | #594 |
| D-14 | Move several picked openings as a set, then check the fit | ready | change to existing | medium | auto | #589 |
| D-15 | Test that every length and angle written reads back | ready | test or tooling | small | auto | #594 |
| D-16 | Add an area oracle and wider generators to the wall property tests | ready | test or tooling | medium | auto | - |
| D-17 | Comma in a typed value: 1,000 becomes 1 | needs decision | bug lead | small | auto | - |
| D-18 | Decide what happens when a width formula no longer fits its wall | needs decision | bug lead | small | auto | - |
| D-19 | Say what holds it at the four 'held by its relations' messages | needs decision | change to existing | medium | auto | #513 |
| D-20 | Name the culprit when a relation or variable edit conflicts | needs decision | change to existing | medium | auto | #534 |
| D-21 | Rule on long mitres in offsets | needs decision | change to existing | small | auto | - |
| D-22 | Measure a picked wall by faces as well as centreline | needs decision | change to existing | medium | auto | #589 |
| D-23 | Show an opening's gaps on both sides and to its neighbour | needs decision | change to existing | small | auto | - |
| D-24 | Wall fillet rule: refuse on openings in the cut, check the inner radius | needs decision | change to existing | medium | auto | #589 |
| D-25 | Keep an opening's offset formula, or say it isn't kept | needs decision | change to existing | small | auto | - |
| D-26 | Wheel zoom that turns into pan on free-spinning wheels | needs decision | change to existing | medium | mixed | - |
| D-27 | Add an intersection snap | needs decision | new feature | medium | auto | - |
| D-28 | Type the next point from a temporary reference | needs decision | new feature | medium | auto | - |
| D-29 | Select similar and reselect previous as palette commands | needs decision | new feature | small | auto | - |
| D-30 | Parallel and extension guides while drawing | needs decision | new feature | medium | auto | - |
| D-31 | Write the one refusal rule and the case table into #534 | needs decision | process | medium | mixed | #534 |
| D-32 | #373: profile, then widen the no-solve move; no parallel solving | later | change to existing | medium | solver | #373 |
| D-33 | Report wall ends that nearly join, in Check sketch | later | change to existing | medium | auto | - |
| D-34 | Step through stacked snap targets with a key | later | new feature | medium | auto | - |
| D-35 | One-shot snap choice, division and distance-from-end snaps | later | new feature | medium | auto | - |
| D-36 | Keep a line's own direction while dragging its end | later | new feature | medium | mixed | - |
| D-37 | Edit a property or size shared by several picked curves | later | new feature | medium | auto | #425 |
| D-38 | Change the type or family of a placed opening | later | new feature | medium | auto | - |
| D-39 | Type a line's angle from the previous segment | later | new feature | small | auto | - |
| D-40 | Lasso, invert selection and a held-key pick list | parked | new feature | medium | auto | - |
| D-41 | Drop a moved opening into another wall | parked | new feature | medium | auto | - |
| D-42 | Rotated work axes for angled wings | parked | new feature | large | mixed | - |
| D-43 | Isolate or hide picked objects; saved selection sets | parked | new feature | medium | mixed | - |
| U-01 | Show messages and errors while a sheet is open | ready | bug lead | small | auto | - |
| U-02 | Give failures the error look, not the plain 4-second message | ready | bug lead | small | auto | - |
| U-03 | Make the status bar hint match the tool in hand on a sheet | ready | bug lead | small | auto | #425 |
| U-04 | Light no line-kind button when the picked curves differ | ready | bug lead | small | auto | #425 |
| U-05 | Make Esc and key blocking cover Report a problem and Drawings left open | ready | bug lead | small | auto | - |
| U-06 | Cap sheet-label menus as well as panel rows | ready | change to existing | small | auto | #531 |
| U-07 | Count everything picked, and give mixed picks a Delete button | ready | change to existing | small | auto | #425 |
| U-08 | Give a palette search that finds nothing a next step | ready | change to existing | small | auto | - |
| U-09 | Add a permanent whole-app layout test for cut or off-window text | ready | test or tooling | medium | auto | #531, #425 |
| U-10 | Test that hover, pressed and selected look different in every theme | ready | test or tooling | small | auto | - |
| U-11 | Keep an error until the next edit or a dismiss, with recent messages | needs decision | change to existing | small | auto | - |
| U-12 | Make the selection count a row of chips: click to keep one kind | needs decision | change to existing | small | auto | #425 |
| U-13 | Scale the label column with the panel's width | needs decision | change to existing | small | auto | #425, #531 |
| U-14 | Move standing how-to prose out of the panels | needs decision | change to existing | small | auto | #425 |
| U-15 | State the reach of a shared edit as a number you can click | needs decision | change to existing | small | auto | #425 |
| U-16 | Filter the Sheets and Views lists by name or number | needs decision | change to existing | small | auto | #425 |
| U-17 | Place a view on any sheet from its menu | needs decision | change to existing | small | auto | #425 |
| U-18 | Put a picked view's common controls in the sheet's top bar | needs decision | change to existing | medium | auto | #425 |
| U-19 | Edit a title block cell by double-clicking it on the sheet | needs decision | change to existing | medium | auto | - |
| U-20 | Go to a sheet, layer or block by name from the palette | needs decision | change to existing | small | auto | #425 |
| U-21 | Open the guide at the active tool with F1 | needs decision | change to existing | small | auto | - |
| U-22 | Give each kind of message its own mark, not only its own color | needs decision | change to existing | small | auto | - |
| U-23 | Pin a placed view so it can't be moved or cropped by accident | needs decision | new feature | medium | gated | #425 |
| U-24 | Explain a canvas that looks empty when the drawing is not | needs decision | new feature | small | auto | - |
| U-25 | Show an interface scale setting, or turn the hidden zoom keys off | needs decision | new feature | small | auto | - |
| U-26 | Tie an Undo button on a message to the exact step it reports | later | change to existing | small | auto | - |
| U-27 | Define text roles and move panels to them | later | change to existing | medium | auto | #425 |
| U-28 | Start new drawings from the owner's own setup file | later | new feature | medium | gated | #445 |
| U-29 | Ratchet hard-coded font sizes and colors so they only go down | later | test or tooling | small | auto | #425 |
| U-30 | Consider a high-contrast look only if a need appears | parked | new feature | small | auto | - |
| O-01 | Use one rounding rule for every shown size | ready | bug lead | small | auto | - |
| O-02 | Import good .pat patterns when one in the file is bad | ready | bug lead | small | mixed | - |
| O-03 | Fix MTEXT direction, lost spaces and special codes | ready | bug lead | small | gated | - |
| O-04 | Handle moved viewport targets and off-plane DXF entities | ready | bug lead | medium | gated | - |
| O-05 | Scale block copies and real-size hatches when calibrating | ready | bug lead | medium | gated | - |
| O-06 | Honour hidden PDF layers in underlays and covering fills | ready | bug lead | medium | gated | - |
| O-07 | Stop PDF pattern fills covering lines as solid colour | ready | bug lead | small | gated | - |
| O-08 | Clip PDF form content to its box, without losing text | ready | bug lead | medium | gated | - |
| O-09 | Read SVG styles, color names and shapes Drift now drops | ready | bug lead | several small | gated | - |
| O-10 | Keep true size for unusual SVG and PDF pages | ready | bug lead | medium | gated | - |
| O-11 | Fit long text in ISO and ASME title blocks and revisions | ready | bug lead | small | auto | - |
| O-12 | Refuse a variable that makes a wall, offset or opening zero | ready | bug lead | small | auto | - |
| O-13 | Add ARCH paper sizes and a custom size field | ready | change to existing | small | auto | - |
| O-14 | Bring in multileaders, tables and arc dimensions | ready | change to existing | medium | gated | - |
| O-15 | Show a CAD import's size and unit, with a unit choice | ready | change to existing | small | gated | - |
| O-16 | Report what a PDF import leaves out | ready | change to existing | several small | gated | - |
| O-17 | Say when a font can't draw some characters | ready | change to existing | small | mixed | - |
| O-18 | Start a new sheet on the last sheet's paper and title block | done for sheets on a title block master (#805) | change to existing | small | auto | - |
| O-19 | Say what Make block leaves out | ready | change to existing | small | auto | #607 |
| O-20 | Keep vertically mirrored DXF blocks as block copies | ready | change to existing | small | gated | - |
| O-21 | Test sheets for overlapping text and off-page content | ready | test or tooling | small | auto | - |
| O-22 | Keep readable fingerprints of exported SVG and DXF | ready | test or tooling | small | auto | - |
| O-23 | Hatch only the part of an area a sheet view shows (#345) | needs decision | bug lead | small | gated | #345 |
| O-24 | Add Reset label position for moved dimensions | needs decision | change to existing | small | auto | #426 |
| O-25 | Make neighbouring dimension numbers avoid each other | needs decision | change to existing | medium | mixed | #426 |
| O-26 | Let replacement dimension text include the live value | needs decision | change to existing | small | mixed | #426 |
| O-27 | Keep view numbers fixed when a neighbouring view goes | needs decision | change to existing | medium | gated | - |
| O-28 | Offer one PDF per sheet when exporting a set | needs decision | change to existing | small | mixed | - |
| O-29 | Subset PDF fonts and embed collection fonts | needs decision | change to existing | medium | gated | #601 |
| O-30 | Match pasted and library blocks by contents, not name | needs decision | change to existing | small | auto | - |
| O-31 | Make the block Definition list easy to swap from | needs decision | change to existing | small | auto | #425 |
| O-32 | Keep every line when plain text is pasted | needs decision | change to existing | small | auto | - |
| O-33 | Tie a dimension to a block copy by copy and local point (#485) | needs decision | new feature | medium | solver | #485 |
| O-34 | Read old DXF and DWG text in its declared code page | later | bug lead | medium | gated | #599 |
| O-35 | Break dimension lines where notes cross them | later | change to existing | medium | mixed | #426 |
| O-36 | Find and replace in notes and sketch text | later | new feature | medium | auto | - |
| O-37 | Cross-check DWG reading with files Drift didn't write | later | test or tooling | small | gated | #289 |
| O-38 | Settle a title block template format before any editor (#445) | parked | new feature | large | gated | #445 |
| O-39 | Consider more insulation hatch patterns | parked | new feature | small | auto | - |
| O-40 | Sheet scale bar, north arrow, legend and revision clouds | done | new feature | several small | mixed | - |
| C-01 | Stop reopening the drawing that just crashed Drift | ready | bug lead | medium | mixed | - |
| C-02 | Autosave the last edit even when nothing repaints | ready | bug lead | small | auto | - |
| C-03 | Fix the order of near-equal directions where areas meet | ready | bug lead | small | auto | - |
| C-04 | Make the last three egui color pickers one undo step | ready | bug lead | small | auto | - |
| C-05 | Cancel an AI call the assistant has given up on | ready | bug lead | medium | gated | - |
| C-06 | Undo the whole AI call when it panics half way | ready | bug lead | small | gated | - |
| C-08 | Tell the user why Drift could not start | ready | change to existing | small | auto | - |
| C-09 | Save unsaved work when a panic escapes the guards | ready | change to existing | medium | mixed | - |
| C-10 | Measure autosave on big drawings, then drop the re-parse | ready | change to existing | small | auto | - |
| C-11 | Tie live AI edits to the drawing the assistant looked at | ready | change to existing | medium | gated | - |
| C-12 | Complete the AI schemas before closing them | ready | change to existing | medium | gated | #602 |
| C-13 | Tell the assistant which curves belong to walls and offsets | ready | change to existing | medium | gated | #589, #314, #313 |
| C-14 | Return a picture from a checked script | ready | change to existing | small | gated | - |
| C-15 | Log where a slow frame's time went | ready | new feature | medium | auto | #253, #373, #370 |
| C-16 | Test work counts: idle rebuilds nothing, small drags stay small | ready | test or tooling | medium | auto | - |
| C-17 | One switch that checks every incremental path against a rebuild | ready | test or tooling | medium | mixed | - |
| C-18 | Property test: undo through every state, then redo to the end | ready | test or tooling | small | auto | - |
| C-19 | Start-up test with a saved zoom and window size | ready | test or tooling | small | auto | - |
| C-20 | Run the hostile-input tests longer, nightly | ready | test or tooling | small | gated | #441 |
| C-21 | Report 'known failure' tests that start passing | ready | test or tooling | small | mixed | #344, #362, #535 |
| C-22 | Install and start the packaged app before publishing | ready | test or tooling | medium | gated | - |
| C-23 | Name the commit in About and link the source tag | ready | process | medium | gated | - |
| C-24 | List the sources of the color tables in the notices | ready | process | small | gated | - |
| C-25 | Correct the FEATURES.md, guide and PLAN.md lines that are wrong | ready | process | small | mixed | - |
| C-26 | One audit pass for rules written more than once | ready | process | small | n/a | - |
| C-27 | Re-measure #370 before any more work on it | ready | process | small | n/a | #370, #183 |
| C-28 | Stop AI undo at steps the assistant did not make | needs decision | change to existing | small | gated | - |
| C-29 | Say what an AI call changed beyond what it made | needs decision | change to existing | medium | gated | - |
| C-30 | Try another graphics backend after a start dies | needs decision | new feature | medium | mixed | - |
| C-31 | Correct the public text that says the repository is private | needs decision | process | small | auto | - |
| C-32 | Publish known limits from labelled issues, not by hand | needs decision | process | small | auto | #427 |
| C-33 | Record speed changes as cause, before, after, guarding test | needs decision | process | small | gated | - |
| C-34 | Find out what Drift does when the GPU device is lost | later | bug lead | medium | auto | - |
| C-35 | Recompute areas per connected group | later | change to existing | large | auto | #183, #253 |
| C-36 | Skip rebuilding the frame when nothing on the canvas changed | later | change to existing | medium | auto | #253 |
| C-37 | Postpone code signing and package channels | later | process | medium | gated | - |
| C-38 | Keep three small speed ideas until a profile asks for them | parked | change to existing | small | mixed | #183 |

## 8. Drawing, constraints, walls and openings

### Drawing, constraints, walls and openings: ready

#### D-01 Relations to a door symbol: wrong reason, or kept and ignored
bug lead · small · auto tier · medium confidence · issue: #534

- **From:** Found while comparing Drift with the three apps; OCD's plan sketches pin walls only.
- **Drift today:** By reading, not run: lowering treats a door symbol's curve as plain geometry and gives no refusal, while the solver leaves the relation out. So a dimension to a leaf is refused with 'would over-define the sketch', and the AI link gets 'already implied'. A line end snapped onto a leaf with Auto relations gets an On curve relation with no check, which then holds nothing.
- **Change:** Refuse a driving relation or dimension on an opening's symbol with a reason, as wall corners do, and make a dimension there a reference one. Don't add an On curve or Midpoint relation to a symbol curve when drawing.
- **Why:** The reason given is wrong, and a stored relation that holds nothing misleads.
- **Next step:** Two failing tests: a dimension from a door leaf to a sketch line (check the message); a line end snapped onto a leaf, then the door slid (check the relation). Then add them to #534's table.
- **Notes:** A symbol point one of the user's own curves uses is pinned and does solve. #313 (on hold) may later change what can relate to Build Geometry, so keep the fix to the message and the stored relation.
- **Drift code:** crates/drift-geom/src/walls/lower.rs:80-95,122-128,192-196; crates/drift-edit/src/editor/constraints.rs:401-419,622-645,1842-1867; crates/drift-edit/src/editor/pointer.rs:97-104,218-240; crates/drift-solver/src/system.rs:392-412; crates/drift-app/src/app/dialogs.rs:453-525

#### D-02 Test whether the rank cutoff explains #593
bug lead · small · no tier · low confidence · issue: #593

- **From:** Lapin, CreaBIM and OCD drop dependent rows at other cutoffs, on differently scaled quantities (read in code only).
- **Drift today:** qr_rank calls a column dependent at |R_kk| <= 1e-9, on coordinates solved to a 1e-9 relative bar. free_directions uses a separate dense reduction at 1e-9 that keeps smaller entries, so the two can disagree.
- **Change:** No change yet. On the L section, print R's diagonals beside the singular values of the equilibrated Jacobian, then tighten and perturb by about 1e-9 and see whether the freedom count flips.
- **Why:** The count feeds status colours and would feed #513 and #534 answers.
- **Next step:** Run the experiment with the Fix restored (#593's case) and as built (#592).
- **Notes:** A hypothesis. Their numbers don't transfer. Change a cutoff only if there is a clear gap, with census and corpus re-run. An experiment; solver tier only if a cutoff changes.
- **Drift code:** crates/drift-solver/src/sparse.rs:384-388; crates/drift-solver/src/lib.rs:3267,3440-3475

#### D-03 #491: use the both-coordinates test and pin the half-fixed case
bug lead · small · solver tier · high confidence · issue: #491

- **From:** OCD and Lapin settle a fixed coordinate before any drag goal, per coordinate (read in code; OCD has a test for it).
- **Drift today:** solve() drops an arc's radius keep when a dragged end's groups are dragged, without asking whether they are fixed. find_held_shapes skips a point only when both x and y are fixed. The circle-radius branch checks nothing fixed either.
- **Change:** #491's one-line probe should use the same both-coordinates test, with a test that an end fixed in X only still drops its arc's radius keep.
- **Why:** Solver and editor would agree on which arcs a drag holds, so drags stop being refused frame by frame.
- **Next step:** Pin case 5049, add the X-only test, then the probe.
- **Notes:** #491 already has the diagnosis; this adds the half-fixed test and the circle branch as a check.
- **Drift code:** crates/drift-solver/src/lib.rs:741-775; crates/drift-edit/src/editor/drag.rs:1096-1125

#### D-04 Extend: skip hidden layers and use Trim's end tolerance
bug lead · small · auto tier · high confidence

- **From:** OCD's extend uses one meeting tolerance and answers 'already there' (read in code only).
- **Drift today:** Extend tries every entity in the document with no visibility check, while Trim reads the index, which leaves hidden layers out. It ignores a hit only within the crossing tolerance, where Trim uses 1e-7, and it shares an end point only with lines and arcs, not pen curves or elliptical arcs.
- **Change:** Skip curves that aren't visible, use Trim's tolerance for the gap and the end match, and use kind.ends(). The tool and the AI link both go through this function.
- **Why:** Extend should not stop at a curve nobody can see, or spend a click on an invisible move.
- **Next step:** Failing test: extend past a curve on a hidden layer.
- **Notes:** The cross-layer merge in Extend is a separate owner point left open in merged PR #512.
- **Drift code:** crates/drift-edit/src/modify/trim.rs:1014-1089,30; crates/drift-geom/src/index.rs:196

#### D-05 #597: notes for the fix beyond the filed cases
bug lead · medium · auto tier · medium confidence · issue: #597

- **From:** Lapin refuses an offset whose edges turn, arcs flip, area sign changes or outline crosses itself; CreaBIM checks only the area sign (read in code only).
- **Drift today:** #597 covers the detached line and arc, corridor sides swapping, near-full arcs and notch gaps. After joining, the code checks only for reversed lines. Two further points by reading: joins are skipped within 10 times the tolerance while points are shared within 1 time, and only the last and first fitted sub-pieces of a curve are crossed.
- **Change:** When fixing #597, tell the two no-crossing cases apart: refuse where no offset exists, bridge (the straight bridge fitted curves use) where a corner only opens. Check new crossings between non-neighbours and, for closed chains, the area sign.
- **Why:** An offset that looks fine but is not a true offset costs more than a refusal.
- **Next step:** Add these as a comment on #597, with cases for the 10-times skip and the fitted-piece join.
- **Notes:** A round join would need a new centre key in the saved record (gated). Sources that already cross must still offset. Live offsets regenerate in edits, so run the perf baselines. Existing files keep their last pieces and get a notice.
- **Drift code:** crates/drift-geom/src/offsets/mod.rs:239-289,384; offsets/regen.rs:169

#### D-06 Limit how far a butt joint reaches at a shallow angle
bug lead · small · auto tier · medium confidence

- **From:** CreaBIM limits its mitres and has a test where a nearly parallel wall would have run very far (read in code only).
- **Drift today:** Corners in a same-material ring are cut at 4 thicknesses. butt(), used when a wall of another material meets a through wall, takes the farthest face crossing with no limit. Not reproduced.
- **Change:** Cap the far corner, or fall back with a notice. Do not just call single(), which caps at the node inside the host and would overlap the pochés.
- **Why:** A shallow tee between two materials could draw a wall metres past its node.
- **Next step:** Failing test first: an other-material tee at 2, 0.5 and 1e-5 rad.
- **Notes:** The limit must allow justified hosts and unequal thicknesses. single() against a stop curve has no limit either, but #313's settled (on hold) decision removes stop curves. Run the perf baselines if it touches fills. Walls are frozen except for bug fixes (docs/walls-design.md); this is a bug lead.
- **Drift code:** crates/drift-geom/src/walls/mod.rs:48,1467-1480,1492-1530; crates/drift-geom/src/walls/tests.rs:319,362

#### D-07 Join a wall run that crosses itself
bug lead · small · auto tier · medium confidence

- **From:** CreaBIM and OCD cut the crossing because each segment is its own wall (read in code only).
- **Drift today:** crossings() skips every pair of segments in one run, so a later segment crossing an earlier one mid-span gets no X join, while two separate runs of one material do. A free end landing on its own run does join. Not run.
- **Change:** Allow the same run for non-neighbouring segments (and not first and last of a closed run), ordering the pair so keys stay stable.
- **Why:** A figure-eight run should look like two crossing runs.
- **Next step:** Figure-eight test checking area and simple loops, then key uniqueness and frozen joins in a drag.
- **Notes:** Rare: a user can draw two runs. Same material only, as between separate runs. Walls are frozen except for bug fixes (docs/walls-design.md); this is a bug lead.
- **Drift code:** crates/drift-geom/src/walls/mod.rs:820-833

#### D-08 Copying or cutting a single picked door seems to copy nothing
bug lead · small · auto tier · medium confidence · issue: #589

- **From:** Found in Drift while checking Lapin, which copies hosted openings on their own (read in code only).
- **Drift today:** Copy takes the picked curves, then drops every curve made by a wall or an opening. A door's pick is only such curves, and openings are copied only with their wall, so the clipboard is an empty drawing while the status says Copied. Cut then deletes the door. Read, not run.
- **Change:** Either copy an opening into the wall it is pasted on, or refuse with a clear message and don't delete on Cut.
- **Why:** 'Copied' followed by nothing is confusing, and Cut loses the door.
- **Next step:** Failing test: pick one door, copy, paste; then cut. Then choose the behaviour under #589's Copy and clipboard step.
- **Notes:** The refusal part is ready now; copying into a wall needs a decision. Copying a whole wall with its openings works (opening_tests.rs:505).
- **Drift code:** crates/drift-edit/src/clipboard.rs:140-147,281-295,454-532; crates/drift-edit/src/offsets.rs:350-360; crates/drift-core/src/walls.rs:333; crates/drift-edit/src/openings.rs:247-256; crates/drift-app/src/app/edit.rs:50-56; crates/drift-edit/src/modify/array.rs:43-48 (Array filters the same way)

#### D-09 Opening title keeps the old type name after its width changes
bug lead · small · auto tier · high confidence

- **From:** Lapin drops its own size when it equals the type's, so a name matches what is drawn (read in code only).
- **Drift today:** Changing an opening's width leaves its stored type name unchanged, and the Inspector shows family plus that name. So a widened 3'0" door still reads as the 3'0" type.
- **Change:** Show the type name only while the size still matches it, or label it as changed.
- **Why:** A label naming a wrong size is worse than none.
- **Next step:** Compare the opening's width with the row it was placed from, or drop the name on a width edit.
- **Notes:** The type name is user-facing text stored in the drawing, so clearing it changes saved data. Also count offsets as users of a variable: that list omits them today.
- **Drift code:** crates/drift-edit/src/openings.rs:908-924,696; crates/drift-app/src/app/opening_ui.rs:159-172; crates/drift-core/src/openings.rs:115-119

#### D-10 Opening's canvas offset can show one distance and set another
bug lead · small · auto tier · high confidence

- **From:** Found in Drift while checking CreaBIM's opening gap dimensions (read in code only).
- **Drift today:** The offset drawn on the canvas runs from the jamb to the far end of the face piece, which is the next opening's jamb when one lies between it and the corner. Double-clicking it pre-fills the distance from the wall corner, and typing sets that, as the Inspector does. By reading, a label showing 400 could open with 1800 in it, and typing 500 would be refused as 'another opening is in the way'.
- **Change:** Draw the offset to the corner it edits, the same one opening_offsets uses, or make the label edit the gap it shows.
- **Why:** A dimension should set what it shows.
- **Next step:** Failing test: two doors in one wall; compare the canvas Offset dimension's value with opening_dim_text.
- **Notes:** Not run. Came in with #591. Which side counts as nearer can differ too, since the canvas compares face pieces and typing compares corners.
- **Drift code:** crates/drift-edit/src/openings.rs:1069-1150 (far_end), 1153-1171, 803-868; crates/drift-geom/src/walls/mod.rs:1564-1610; crates/drift-edit/src/tools/opening_tests.rs:853-873 (the rule: from the corner, not a neighbour's jamb); crates/drift-app/src/ui_tests/smoke/openings.rs:133 (one door only)

#### D-11 Answer #513 by trial removal, confirmed by a real solve
change to existing · medium · mixed tier · medium confidence · issue: #513

- **From:** Lapin pins the goal, solves again and names constraints with leftover error; OCD shrinks a failing set to a minimal one (both read in code only).
- **Drift today:** The only freedom query is free_directions_with: local, dense, skipping parts over 400 unknowns, used for the free-direction arrows. swap.rs already finds dimensions in the way by grouped, rolled-back trials, but only for dimensions that over-define.
- **Change:** Pin only the tried direction, not the whole pointer position. Use a conflict set or the null space to pick candidates, then remove one at a time near the pointer and confirm with an ordinary solve. Keep #513's size cap and its 'no single removal would' answer.
- **Why:** Naming rows by leftover error can blame bystanders; a trial solve cannot name a removal that doesn't work.
- **Next step:** Write the query as a read-only file beside swap.rs, with #513's unit cases first.
- **Notes:** The tier follows the files touched. #593 can make rank answers wrong, so the trial solve must decide. A minimal set alone is not the answer: removing a member need not free the point. Any single removal that frees an unreachable move is in every minimal set, so one set's members are enough to try. swap.rs's group-skip relies on rank only rising; borrow its transaction pattern, not that argument.
- **Drift code:** crates/drift-solver/src/lib.rs:3394-3427; crates/drift-app/src/parameters.rs:566; crates/drift-edit/src/editor/swap.rs:45-125

#### D-12 Accept pasted quote marks, typographic minus and full unit words
change to existing · small · auto tier · high confidence · issue: #594

- **From:** Lapin reads prime marks; CreaBIM reads the typographic minus and full unit words in any case (read in code only).
- **Drift today:** The lexer takes only plain ' and " plus the degree sign. Curly quotes, primes and the long minus give 'unexpected'. Units are lower case mm, cm, m, in, inch, ft, deg, rad; inches, feet and MM are refused. These are refusals, never wrong values.
- **Change:** Map those characters in the lexer and accept long or capital unit words only straight after a value, storing the plain form. Don't add the words to UNITS: that would reject variables already named that.
- **Why:** Text pasted from a PDF or email often carries curly or prime marks.
- **Next step:** Ride along with #594, with tests.
- **Notes:** drift-core also runs the heavy matrix. Keep refusing a decimal comma in the parser, with a hint.
- **Drift code:** crates/drift-core/src/expr.rs:43-52,77-83,262-282

#### D-13 Give Drift script the same feet-inches forms as #594
change to existing · small · gated tier · medium confidence · issue: #594

- **From:** All three references make the inch mark optional after feet (read in code; seen accepted running in Lapin and CreaBIM).
- **Drift today:** Script has its own tokenizer: inches after a foot mark need the closing inch mark there too, and 5 ft 6 in is read word by word.
- **Change:** Apply #594's rules in the script parser as a separate gated PR, with the product, power and variable forms tested there too.
- **Why:** AI-written plans and typed values would read the same text the same way.
- **Next step:** After #594, list which forms the script parser passes through unchanged.
- **Notes:** 5'-6 reaches the shared parser unchanged; 5'6 and 5' 6 need the script change.
- **Drift code:** crates/drift-app/src/agent/script/parse.rs:596-632; crates/drift-core/src/expr.rs:179-235

#### D-14 Move several picked openings as a set, then check the fit
change to existing · medium · auto tier · high confidence · issue: #589

- **From:** Lapin moves all picked openings, then checks where they ended, refusing the lot if one does not fit (read in code only).
- **Drift today:** Only one opening slides: opening_moved_alone returns none for two, and the slide is along its wall only. Drag and arrow nudge both use it.
- **Change:** In #589 step 4a, treat picked openings as a set: work out every target, apply, check together, one undo step, refuse whole.
- **Why:** Two windows sliding the same way do not collide part-way.
- **Next step:** Add the ordering rule to #589 step 4a.
- **Notes:** nudge in editor/solve.rs is solver tier and is split as 4b in the issue.
- **Drift code:** crates/drift-edit/src/openings.rs:258-297; crates/drift-edit/src/tools/select.rs:1165-1175; crates/drift-app/src/app/edit.rs:236-240

#### D-15 Test that every length and angle written reads back
test or tooling · small · auto tier · medium confidence · issue: #594

- **From:** CreaBIM and OCD test that a written length parses back within its precision (read in code only).
- **Drift today:** units.rs and expr.rs have fixed cases only; grep found no property test of format then parse. Offset's shown length depends on reading format_length back.
- **Change:** Loop over all length formats, decimals, fractions, zero feet, negatives, carries and sizes: parse back within half a step and format the same again. Also check stored text keeps its value in every display unit.
- **Why:** It guards the typed-value path that #594 is about to change.
- **Next step:** Add a nested-loop test in drift-core, or a proptest in drift-edit or drift-geom, with #594.
- **Notes:** Adding proptest to drift-core would make the PR gated. No bug is known here; a regression guard.
- **Drift code:** crates/drift-core/src/units.rs:227-263,322-356; crates/drift-edit/src/modify/offset.rs:268; crates/*/Cargo.toml (drift-core has no proptest)

#### D-16 Add an area oracle and wider generators to the wall property tests
test or tooling · medium · auto tier · high confidence

- **From:** OCD checks wall networks against an exact union-of-rectangles area and raster bounds (read in code only).
- **Drift today:** walls_props checks idempotence, order, parallel faces, stable ids, undo, edits and round trip; its one area check compares two of Drift's own results. The design's closed-and-simple and independent-area rows have no such test. Networks share grid points and use one material.
- **Change:** Add an independent area check on axis-aligned walls, a simple-loop check, tees and crossings with no shared point, and two materials whose pochés must not overlap. Heavy runs stay ignored.
- **Why:** It would cover the joins where the butt-joint and self-crossing wall leads sit.
- **Next step:** Add the axis-aligned area property first.
- **Notes:** Shallow angles and self-crossing runs need their own generators; they do not fall out of this. No wall-clock asserts.
- **Drift code:** crates/drift-edit/src/walls_props.rs:1-60,134-400; docs/walls-design.md:1109-1121 (names the old path crates/drift-app/src/walls_props.rs)

### Drawing, constraints, walls and openings: needs decision

#### D-17 Comma in a typed value: 1,000 becomes 1
bug lead · small · auto tier · high confidence

- **From:** Found in Drift while checking how the three apps read decimal commas.
- **Drift today:** On-canvas typing turns every comma into a point (a deliberate decimal comma), outside function calls. So 1,000 becomes 1.000 in the box and is read as 1, and 12,24 in a rectangle is 12.24. Inspector fields go through the parser, which refuses the comma. Read in code, not run.
- **Change:** One ruling for both places: refuse a digit group such as 1,000 (recommended), keep a decimal comma only where it is wanted, or make comma mean next field.
- **Why:** Someone in an imperial drawing typing a thousands comma gets a wrong length, with only the changed character to notice.
- **Next step:** Test 1,000 on canvas and in the Inspector, then the owner picks one rule for both.
- **Notes:** Related to #594 but separate. Semicolon typing was rejected as a gap (Tab does it).
- **Drift code:** crates/drift-app/src/app/keyboard.rs:545-572,599; crates/drift-core/src/expr.rs:262-282

#### D-18 Decide what happens when a width formula no longer fits its wall
bug lead · small · auto tier · high confidence

- **From:** Lapin checks a new size against construction and wall fit before accepting it (read in code only).
- **Drift today:** A typed width that does not fit is refused. A width driven by a variable is set without that check: an opening that no longer fits is left uncut with a notice, and zero or negative results are ignored silently. The leaf is clamped to 0.
- **Change:** Decide: refuse the variable edit naming the opening, or keep it as drawn with a notice. Widths of zero or less are the separate, ready entry on zero sizes.
- **Why:** A door that vanishes from its wall after a parameter edit is easy to miss.
- **Next step:** Owner decides; then tests for too wide, zero, and narrower than the leaf allowance.
- **Notes:** Beyond #605, which is about pasting. Refusing would block parameter changes that happen to outgrow a wall; a notice may be right.
- **Drift code:** crates/drift-edit/src/openings.rs:636-664,869-905; crates/drift-geom/src/walls/openings.rs:173-187; crates/drift-edit/src/walls.rs:466-470

#### D-19 Say what holds it at the four 'held by its relations' messages
change to existing · medium · auto tier · high confidence · issue: #513

- **From:** Lapin refuses an edit whose goal is missed and names the constraints holding it (read in code only).
- **Drift today:** Arrow nudge, a typed point, a typed line angle and a typed temporary dimension each refuse with a generic held message that names nothing. A drag that can't go gives no reason.
- **Change:** Give #513's query these four refusals as triggers, beside the stopped drag and the right-click item, so the answer comes where the edit failed. A locked layer needs its own check, since it is not a constraint.
- **Why:** The user learns which relation to change instead of hunting for it.
- **Next step:** Confirm #513's triggers (the issue asks for this before work starts) and list these four in it.
- **Notes:** UI part only. Needs the query in the #513 trial-removal entry.
- **Drift code:** crates/drift-app/src/app/edit.rs:241-247; crates/drift-app/src/app/panels.rs:1576,1591; crates/drift-edit/src/temp_dims.rs:285

#### D-20 Name the culprit when a relation or variable edit conflicts
change to existing · medium · auto tier · high confidence · issue: #534 (beyond its Done when)

- **From:** OCD finds a minimal conflicting set, culprit first; CreaBIM's refusal names the constraint (both read in code only).
- **Drift today:** EditError::Conflict says only 'conflicts with existing constraints' and carries no ids; variable edits return the same bare error. Only Fix names a rival, and it takes the first newly reported conflict, while the solver blames every relation in a failed part.
- **Change:** Add one on-demand, size-capped minimal-set query with the new constraint last, used by refusals, the red pill and the AI's analyze. Leave SolveReport.conflicts alone, since the editor compares it before and after.
- **Why:** A refusal that says what it clashes with can be acted on.
- **Next step:** Owner decides whether this goes in #534 or its own issue. Then prototype on three refused relations (chain, fix, dimension) and check the named set by hand.
- **Notes:** The tier follows the files touched. Refusals are the main use; standing conflicts are uncommon. Share the query with #513. Naming what makes something redundant needs its own search. Follow-on once refusals carry ids: one obvious fix on the refusal (pick the rival, remove the named relation), one case at a time.
- **Drift code:** crates/drift-edit/src/editor/mod.rs:91-112; editor/constraints.rs:204-238; editor/variables.rs:47-58; editor/solve.rs:533; crates/drift-solver/src/lib.rs:3176-3213; crates/drift-app/src/app/panels.rs:1083

#### D-21 Rule on long mitres in offsets
change to existing · small · auto tier · medium confidence

- **From:** CreaBIM limits an offset corner to a multiple of the distance (read in code only); Drift's walls limit at 4 thicknesses.
- **Drift today:** Offset corners meet where unbounded lines cross, with no limit. By arithmetic, a 2 degree corner offset outward 10 mm reaches about 573 mm. Wall corners are cut at MITRE_LIMIT = 4.
- **Change:** Either leave it as industry sketchers do, or cut long corners as walls do.
- **Why:** Avoids a surprising spike; the answer may well be to keep it.
- **Next step:** Owner ruling.
- **Notes:** Not a bug.
- **Drift code:** crates/drift-geom/src/offsets/mod.rs:250-258; crates/drift-geom/src/walls/mod.rs:48,1467

#### D-22 Measure a picked wall by faces as well as centreline
change to existing · medium · auto tier · high confidence · issue: #589

- **From:** Lapin gives each straight wall a line record: axis, face offsets, what joins at each end (seen running: padlocked dims to both faces and the angle).
- **Drift today:** A clicked wall segment gives its length and spacing to the nearest parallel sketch line or other centreline; all walls' faces and opening symbols are skipped. Parallel is judged at 1e-6, with no distance cap. An arc segment shows a radius only, no thickness.
- **Change:** In #589 step 3, build a per-segment record once and offer face-to-face as well as centreline, and show thickness.
- **Why:** Architects measure between faces; today the value is centre to centre.
- **Next step:** Decide in #589 step 3 which default is shown: face or centreline (the issue says 'face or centreline').
- **Notes:** #591 (merged) added temp dims when a wall is clicked; step 3 replaces its face skip. Any distance cap is an owner choice.
- **Drift code:** crates/drift-edit/src/temp_dims.rs:48-51,63-101,148-205

#### D-23 Show an opening's gaps on both sides and to its neighbour
change to existing · small · auto tier · high confidence

- **From:** CreaBIM shows gap dims from a picked opening to the nearest opening edge or wall end on each side (read in code only).
- **Drift today:** A picked opening shows its width and one offset on the canvas, typed in place. The offset drawn runs to whatever ends the face piece on the shorter side (a corner or the next opening's jamb), while typing always sets the distance from the corner. There is no dimension on the other side.
- **Change:** Once the mismatch is fixed, show a gap on each side, to the corner or the neighbour's jamb, each editing what it measures through the existing room check.
- **Why:** Spacing a row of windows needs the gap between jambs, not only the corner distance.
- **Next step:** Fix the mismatch first; then the owner decides whether to add this.
- **Notes:** CreaBIM's typed gap does not refuse crossing another opening; keep Drift's refusal. Walls are frozen (docs/walls-design.md) and this is outside #589, so the owner would have to open it.
- **Drift code:** crates/drift-edit/src/openings.rs:803-868,1069-1185; crates/drift-app/src/app/view.rs:339-354; crates/drift-geom/src/walls/mod.rs:1564-1610

#### D-24 Wall fillet rule: refuse on openings in the cut, check the inner radius
change to existing · medium · auto tier · medium confidence · issue: #589

- **From:** Lapin checks every opening and the inner face's radius before filleting two walls, and refuses the whole thing naming what fails; OCD refuses a split through an opening (read in code only).
- **Drift today:** Round and cut on wall faces are refused outright. On the centreline they run; an opening follows its curve, or its jamb midpoint when the curve is gone, or is removed with a notice. One that no longer fits is left uncut with a notice.
- **Change:** For #589 step 5, work out the trimmed walls and each opening's new place first; refuse naming the first opening that does not fit. Check that the axis radius less the inner offset stays positive.
- **Why:** Step 5 asks for a clear rule; refusing first avoids a half-done corner.
- **Next step:** Write the opening rule into #589 step 5, then see whether the existing arc-too-tight error covers the radius.
- **Notes:** Only the checks carry over: Lapin inserts a third wall, Drift's fillet stays an arc in one run.
- **Drift code:** crates/drift-edit/src/walls.rs:250-290; crates/drift-edit/src/openings.rs:512-520; crates/drift-geom/src/walls/openings.rs:173-187

#### D-25 Keep an opening's offset formula, or say it isn't kept
change to existing · small · auto tier · high confidence

- **From:** Found while comparing Drift with the three apps; Lapin's jamb grips keep explicit sizes (read in code only).
- **Drift today:** Typing an offset with variables evaluates it once and stores the number. The guide hints at this ('a width from a variable follows it'), but Offset and Width sit side by side and behave differently with no message. The file format has an offset formula slot and the evaluator still reads it.
- **Change:** Keep the formula as width does, or add a short message when a variable is typed in Offset that only its value was used.
- **Why:** A typed variable that looks accepted and then stops following is misleading.
- **Next step:** Owner picks. The message is the small version; keeping it touches the rules that move an opening from its stayed end.
- **Notes:** No format change needed to keep it: the expr field exists and the tools write None.
- **Drift code:** crates/drift-edit/src/openings.rs:470-476,636-661,754-785,800-842,908-928; docs/guide/tutorials/15-openings.md:72

#### D-26 Wheel zoom that turns into pan on free-spinning wheels
change to existing · medium · mixed tier · medium confidence

- **From:** Found while comparing Drift with the three apps; the other apps tell wheel and touchpad apart in different ways (read in code only).
- **Drift today:** In Auto mode Drift guesses wheel or touchpad from the scroll events. A free-spinning or tilting wheel can look like a touchpad, so zoom becomes pan. The preference that forces one or the other is today's cure.
- **Change:** In Auto mode on Windows, ask the system once whether a touchpad exists and treat scrolling as zoom if it does not.
- **Why:** Zoom that turns into pan mid-scroll is hard to explain.
- **Next step:** Record the scroll events from such a wheel, then decide.
- **Notes:** The workspace forbids unsafe code, so it needs a wrapper crate, which makes it gated. Confirmed by reading, not run.
- **Drift code:** crates/drift-app/src/app/view.rs:2440-2462

#### D-27 Add an intersection snap
new feature · medium · auto tier · high confidence

- **From:** Lapin ranks intersection between endpoint and midpoint, pairing only shapes near the pointer; CreaBIM precomputes intersections; OCD lists it (read in code only).
- **Drift today:** SnapKind has ten kinds and no intersection; the Grid kind means grid crossings. The AutoCAD guide says 'Intersection isn't a snap yet'. Exact curve crossing already exists in drift-geom.
- **Change:** Cross the few curves the index finds at the pointer and offer the point between Endpoint and Midpoint. With Auto relations, a click adds point-on-curve to both, through the existing check.
- **Why:** Drawing from a crossing is everyday CAD work and today needs a trim or a construction point.
- **Next step:** Owner decides on a new snap kind; then spec ranking, smallest crossing angle and no underlays in the first version.
- **Notes:** Issue title searches found no request. Also needs a place in the snap pie and the fixed snap bits (new kind on for old preferences). pointer.rs is heavy, not solver; check with scripts/tier.py. Decide the new snaps and guides as one set, this one first.
- **Drift code:** crates/drift-geom/src/snap.rs:25-47,78-84; docs/guide/coming-from.md:34; crates/drift-geom/src/intersect.rs:182; FEATURES.md Drawing

#### D-28 Type the next point from a temporary reference
new feature · medium · auto tier · medium confidence

- **From:** Lapin: a key drops a temporary 0,0 at the aimed point, the next point is typed as dX/dY from it, and one click uses it up (read in code only).
- **Drift today:** A tool's first point takes absolute X and Y only; later points take length, angle or sizes. Inference lines align with hovered points but take no typed offset. Grep found no track-from mode; base_point is for blocks and moves.
- **Change:** One key while a tool waits for a point sets the reference; dX and dY are typed from it. The offsets could stay as driving dimensions when Auto relations is on.
- **Why:** Placing something '2 ft from that corner' would not need a construction line.
- **Next step:** Owner decides on the behaviour, the key, and whether offsets become dimensions.
- **Notes:** AutoCAD's From.
- **Drift code:** crates/drift-edit/src/tools/rectangle.rs:115-121; crates/drift-edit/src/editor/pointer.rs:7-21; grep of drift-edit/src/tools and drift-app/src/app

#### D-29 Select similar and reselect previous as palette commands
new feature · small · auto tier · medium confidence

- **From:** Lapin recalls the last ten selections and selects similar; OCD and CreaBIM have select similar (read in code only).
- **Drift today:** Neither exists: greps for similar, reselect and previous selection in drift-app, drift-edit and the guide found none. Chain selection (Tab) and the filter do exist.
- **Change:** Two commands: pick all of the same kind on the same layer, and pick again what was picked before.
- **Why:** Restores a selection lost to a stray click, and finds repeated items in an imported drawing.
- **Next step:** Owner decides; reselect is the cheaper of the two.
- **Drift code:** grep of crates/drift-app/src and crates/drift-edit/src; FEATURES.md Selection; crates/drift-edit/src/editor/selection.rs:360,432

#### D-30 Parallel and extension guides while drawing
new feature · medium · auto tier · high confidence

- **From:** Lapin holds a drawn line parallel to a drafted side; CreaBIM has extension and parallel guides; OCD can turn a parallel or extension snap into a constraint (read in code only).
- **Drift today:** Drift's guides are aligned, horizontal, vertical, perpendicular and tangent. Nothing offers 'parallel to that line' or 'along that line's extension' while drawing; parallel is added afterwards as a relation.
- **Change:** After hovering a line, offer a dotted parallel direction (and its extension) while drawing, adding Parallel through the existing auto-relation check. It should lose to exact snaps.
- **Why:** Drawing parallel to an angled wall or line by eye now takes a second step.
- **Next step:** Owner decides together with the intersection snap; parallel first, extension second.
- **Notes:** Heavy (editor/pointer.rs), not solver. Keep the number of guides on screen small. Decide with the other snaps and guides as one set.
- **Drift code:** crates/drift-edit/src/editor/pointer.rs:7-21; crates/drift-edit/src/tools/line.rs:335-415; crates/drift-edit/src/tools/mod.rs:753-777

#### D-31 Write the one refusal rule and the case table into #534
process · medium · mixed tier · medium confidence · issue: #534

- **From:** Lapin tries a recorded batch together, then singly, reporting each refusal; CreaBIM returns invalid, redundant or conflict by name (read in code only).
- **Drift today:** Verdicts live in several places: check_new_constraints, a separate test for drawing tools (auto_relation), the Inspector's own Redundant when nothing is missing, best-effort relate(), and the AI link, which skips Redundant and FullyDefined and stops on others. A partly implied shape relation is accepted and a partly implied dimension is refused. Fix pins point by point, keeps what holds something new, and is refused whole on a conflict.
- **Change:** Put the rule in the issue: a relation asked for by name is refused whole with a reason (Fix being the stated exception, or not); an inferred one is best effort and never blocks geometry. Then one shared verdict that the paths call.
- **Why:** The same relation should get the same answer wherever it is applied.
- **Next step:** Collect cases (relation, geometry, path, result). Include Fix on a partly held pick, and whether the drawing path and the Inspector ever differ.
- **Notes:** By reading, the drawing path handles mostly single-equation relations, so the suspected difference may not be reachable. Most of the code is auto plus heavy; agent/constrain.rs is gated.
- **Drift code:** crates/drift-edit/src/editor/constraints.rs:180-245,401-422,598-605,1745-1752; crates/drift-edit/src/tools/mod.rs:685-749; crates/drift-app/src/app/panels.rs:1636-1646; crates/drift-app/src/agent/constrain.rs:102-123

### Drawing, constraints, walls and openings: later

#### D-32 #373: profile, then widen the no-solve move; no parallel solving
change to existing · medium · solver tier · low confidence · issue: #373

- **From:** Lapin builds independent pieces in parallel with an ordered merge (read in code only).
- **Drift today:** Drag parts are solved one after another. A part that needs no solve and would not stretch a hanging line moves whole already.
- **Change:** After profiling drag_parts' per-part work, consider moving a part whole when the translation leaves its relations unchanged (Horizontal, Vertical, Parallel, nothing anchored, every defining point dragged). Leave threads as a last resort.
- **Why:** It could avoid most solves in a first frame over many tiny parts.
- **Next step:** Profile #373's 2,000-part first frame.
- **Notes:** Parts share a solve budget and mutate the document, a refusal affects the rest, and wasm has no threads, so threading is a large change to reviewed code. Parallel solving of drag parts is out unless a profile asks for it.
- **Drift code:** crates/drift-edit/src/editor/drag.rs:600-640,1010-1014

#### D-33 Report wall ends that nearly join, in Check sketch
change to existing · medium · auto tier · low confidence

- **From:** CreaBIM finds loose wall ends round a clicked point; OCD counts open wall groups (read in code only).
- **Drift today:** Check sketch finds gaps and short ends between solid curves; wall centrelines are construction, so they are skipped. A failed fill says only to click inside a closed area.
- **Change:** If wanted, add wall ends that nearly join to Check sketch, using what the wall generator already joined and a distance scaled by thickness. No click tool and no room object.
- **Why:** It explains a fill that won't close when a wall end is a hair short.
- **Next step:** None until a real case shows it is needed.
- **Notes:** Rooms are a PLAN.md non-goal, so any version must stay a checker. Walls are frozen (docs/walls-design.md) and this is outside #589, so the owner would have to open it.
- **Drift code:** crates/drift-edit/src/checker.rs:110-140; crates/drift-edit/src/fills.rs:2878

#### D-34 Step through stacked snap targets with a key
new feature · medium · auto tier · high confidence

- **From:** OCD steps through competing snaps with Tab and adds the position (2/4) to the snap's name (seen running and read in code).
- **Drift today:** Drift picks one snap by priority then distance, with a hold against flicker, and kinds can be switched off in the snap pie. No key steps between targets. Tab is already next field while drawing and chain selection in Select.
- **Change:** While a tool waits for a point, a key could step to the next target in reach and the label say which of how many.
- **Why:** It helps where three or more snap points sit within a few pixels.
- **Next step:** Decide whether it is worth a key after the intersection snap exists.
- **Notes:** Needs a key other than Tab.
- **Drift code:** crates/drift-geom/src/snap.rs:150-182,283-320; docs/guide/reference/keyboard-shortcuts.md:150-172

#### D-35 One-shot snap choice, division and distance-from-end snaps
new feature · medium · auto tier · high confidence

- **From:** Lapin offers a snap kind for the next point only, and points at equal divisions or a set distance from an end; CreaBIM has a division snap (read in code only).
- **Drift today:** Drift's snap kinds are persistent switches in the Shift+S pie; Alt places freely. There is no division or distance-from-end snap and no one-point override.
- **Change:** If intersection snap goes in, consider a one-point override beside it, then divisions.
- **Why:** Thirds and 'a foot in from the corner' are common and now need a construction point.
- **Next step:** None until the intersection snap decision.
- **Notes:** New snap kinds are the owner's call.
- **Drift code:** crates/drift-geom/src/snap.rs:25-47; FEATURES.md snap pie line

#### D-36 Keep a line's own direction while dragging its end
new feature · medium · mixed tier · medium confidence

- **From:** Lapin holds an end on its own line with Ctrl, or offers a soft 'own angle' guide (read in code only).
- **Drift today:** Guide kinds are aligned, horizontal, vertical, perpendicular and tangent; none runs along the line's own direction. Length can be typed in the Inspector or on its temporary dimension, which moves one end along the line.
- **Change:** A soft dotted guide along the original direction while an end is dragged, adding no relation and losing to exact snaps.
- **Why:** It makes lengthening by eye possible without turning the line.
- **Next step:** Decide whether the typed length and Extend already cover it.
- **Notes:** Solver tier if it touches editor/drag.rs; perf baselines required.
- **Drift code:** crates/drift-edit/src/editor/pointer.rs:7-21; crates/drift-edit/src/temp_dims.rs:17-19,86-101

#### D-37 Edit a property or size shared by several picked curves
new feature · medium · auto tier · high confidence · issue: #425

- **From:** Lapin applies a field to all picks of one kind and shows 'varies'; CreaBIM spreads a change but never placement fields (read in code only).
- **Drift today:** With several curves picked the Inspector shows a count and the Layer row and no size rows; one curve shows its size.
- **Change:** Show a shared radius or length, 'mixed' when they differ, and set it on all in one undo step. Never spread positions.
- **Why:** Setting ten radii to the same value is now ten edits.
- **Next step:** Leave until the #425 basics land; then try circle radius only.
- **Notes:** Values go through set_size and the solver, so one refusal must refuse the set. Start with properties that need no solve (appearance, line kind), then sizes; one undo step.
- **Drift code:** crates/drift-app/src/app/panels.rs:1475-1510

#### D-38 Change the type or family of a placed opening
new feature · medium · auto tier · high confidence

- **From:** OCD's replace-type and Lapin's reset to type (read in code only).
- **Drift today:** A placed opening's Inspector edits offset, width, jambs and swing. Family, height and leaf are labels; changing them means deleting and placing again.
- **Change:** Let the Inspector pick another type and family for the same opening, keeping its place, then check the fit.
- **Why:** Swapping a 2'8" door for a 3'0" is a routine plan change.
- **Next step:** None in this phase; decide later whether it is usability or a new feature.
- **Notes:** A user-drawn block as an opening symbol is also unbuilt: Symbol has only Library and Void. docs/walls-design.md marks W3c frozen. Later because walls are frozen outside #589. The picker must keep the wall, position and swing and refuse a size with no room, by name.
- **Drift code:** crates/drift-app/src/app/opening_ui.rs:145-275

#### D-39 Type a line's angle from the previous segment
new feature · small · auto tier · medium confidence

- **From:** Lapin's cursor box has a third field: the angle to the line the segment starts on (read in code only).
- **Drift today:** In a polyline the typed angle is measured from the horizontal only; a turn relative to the last segment needs arithmetic or an angle dimension afterwards.
- **Change:** Offer the angle from the previous segment as another way to type it, in the same field or by a key.
- **Why:** A 30 degree jog off an angled wall could be typed directly.
- **Next step:** None now; consider it with the temporary reference entry.
- **Notes:** Issue title search found no request.
- **Drift code:** crates/drift-edit/src/tools/line.rs:18,152,245-249,273-278

### Drawing, constraints, walls and openings: parked

#### D-40 Lasso, invert selection and a held-key pick list
new feature · medium · auto tier · medium confidence

- **From:** Lapin turns a box into a lasso with Space and lists stacked items while Tab is held; CreaBIM has lasso and circle selection (read in code only).
- **Drift today:** Drift has window and crossing boxes and click-again cycling through what is under the pointer. No lasso or invert was found by grep.
- **Change:** None for now.
- **Why:** Cycling is adequate; a list helps only with three or more stacked items.
- **Next step:** None.
- **Drift code:** crates/drift-edit/src/tools/select.rs:812-815; crates/drift-edit/src/pick_cycle.rs:1-7

#### D-41 Drop a moved opening into another wall
new feature · medium · auto tier · high confidence

- **From:** Lapin re-hosts a moved opening into the wall it lands in, flipping hand and side to match (read in code only).
- **Drift today:** An opening stays in its wall and segment while moved. Changing wall means deleting and placing again.
- **Change:** A move that ends in another wall could change host, keeping its width and opening direction. Refuse when the opening is dimensioned.
- **Why:** Moving a door to the next wall is common in plan work.
- **Next step:** None unless the owner unfreezes W3c; #589 only says openings slide by station.
- **Notes:** Beyond #589. W3c is frozen and not scheduled. Walls are frozen (docs/walls-design.md) and this is outside #589, so the owner would have to open it.
- **Drift code:** crates/drift-edit/src/openings.rs:280-297,752-775; crates/drift-edit/src/tools/select.rs:1165-1175; docs/walls-design.md:18-22,979,1187

#### D-42 Rotated work axes for angled wings
new feature · large · mixed tier · medium confidence

- **From:** Lapin has a rotated working plane (read in code only).
- **Drift today:** Horizontal, vertical, grid and ortho always follow the drawing axes. No command or FEATURES.md line matches.
- **Change:** A temporary rotated axis pair that ortho, grid and the horizontal and vertical relations follow.
- **Why:** Plans with a wing at an angle are awkward today.
- **Next step:** None while new feature areas are closed.
- **Notes:** A new feature area.
- **Drift code:** no match in commands.rs or FEATURES.md

#### D-43 Isolate or hide picked objects; saved selection sets
new feature · medium · mixed tier · medium confidence

- **From:** OCD isolates and hides objects and saves selection sets (read in code only).
- **Drift today:** Drift isolates layers only.
- **Change:** Hide or isolate what is picked for now; keep named picks.
- **Why:** Working in a crowded part of a plan without reorganising layers.
- **Next step:** None now.
- **Notes:** Any hidden state needs an obvious way back on screen.
- **Drift code:** FEATURES.md (layers only)

## 9. Panels, messages and interface

### Panels, messages and interface: ready

#### U-01 Show messages and errors while a sheet is open
bug lead · small · auto tier · high confidence

- **From:** Found while comparing message handling (Lapin's errors that stay, OCD's message history; read in code).
- **Drift today:** The message toast is painted in one place, the model canvas (view.rs), and nothing else reads the message. The sheet canvas never paints it and the status bar shows no messages. So after exporting from a sheet neither 'Exported …' nor a file failure appears to be drawn, nor does 'Not brought onto the sheet'; the 4 s or 12 s run out unseen. Read in code, not run.
- **Change:** Paint the same toast on the sheet canvas, clear of its on-canvas hints.
- **Why:** Someone laying out or exporting sheets learns what happened, or why nothing did.
- **Next step:** Headless test: with a sheet shown, raise a message and assert that the toast rectangle is stored; if it fails, file the bug and share the paint code.
- **Notes:** No matching issue found by search. view.rs, sheets_ui.rs and overlay.rs are auto tier. A message raised on a sheet just before returning to the model would still show there.
- **Drift code:** crates/drift-app/src/app/view.rs:1868-1890 (only overlay::toast call and only reader of self.status); lib.rs:1440-1445 (sheet_canvas or canvas); app/sheets_ui.rs:2248; app/panels.rs:2146-2149; raised on sheets: app/sheet_annot_ui.rs:161-174 and 391, app/sheets_ui.rs:838 and 893, app/document.rs:953-962 (Exported, Failed)

#### U-02 Give failures the error look, not the plain 4-second message
bug lead · small · auto tier · high confidence

- **From:** Lapin keeps a separate call for failures that stay until closed, added after a missed export error (read in code).
- **Drift today:** Several failures are shown as plain 4-second messages: 'Couldn't export: …', 'Not brought onto the sheet: …' and a refused Make block (through status_next, always plain), plus 'Assistant: <error>' and a font that could not be kept in the drawing (set_status with error = false). status_error_next exists for this but only guard.rs uses it.
- **Change:** Send failures through status_error_next or set_status(…, true); leave plain notices alone.
- **Why:** A failed export reads as a failure, stays three times as long and reaches the log.
- **Next step:** Switch the three status_next failures, decide the assistant one, and add a test on the toast kind.
- **Notes:** #312 (closed) fixed the opposite: plain notices shown as errors. Assistant errors may be plain on purpose, since the assistant gets them too; ask before changing that one.
- **Drift code:** app/sheets_ui.rs:893, app/sheet_annot_ui.rs:174, app/blocks_ui.rs:159, app/link_ui.rs:128, app/text_ui.rs:702, app/guard.rs:159, lib.rs:1327-1332, overlay.rs:599-626, app/document.rs:1028-1034

#### U-03 Make the status bar hint match the tool in hand on a sheet
bug lead · small · auto tier · high confidence · issue: #425 (nearest); none exact

- **From:** Lapin's on-canvas box said MODE SELECT while drawing a rectangle (seen running), an error worth checking for in Drift.
- **Drift today:** On a sheet the status bar hint is fixed text about dragging views, whatever the tool; with Note or Dimension active a different, correct hint is painted at the top of the sheet. Read in code, not run.
- **Change:** Use the sheet tool's own prompt in the status bar, and then consider dropping the second hint at the top.
- **Why:** One prompt in one place that always tells the truth.
- **Next step:** Test: choose the Note tool on a sheet and read the status hint; fix the branch order.
- **Drift code:** app/panels.rs:2512-2515 (sheet branch ignores the tool), app/sheet_annot_ui.rs:615-637

#### U-04 Light no line-kind button when the picked curves differ
bug lead · small · auto tier · high confidence · issue: #425 (no 'Done when' yet; this is a concrete first slice)

- **From:** Lapin writes 'varies' in a field whose values differ across the pick (read in code).
- **Drift today:** With mixed line kinds picked, the Geometry / Construction / Center line switch shows Geometry as chosen, while the Layer row above it correctly says Mixed. Several picked walls have the same fault: Justify shows the first wall's value, and Fill takes its tick and style from the first, although Thickness blanks itself when they differ.
- **Change:** Show no chosen segment (or a mixed tick) when the values differ; a click still sets all of them.
- **Why:** The Inspector stops stating something false about the selection.
- **Next step:** Pass Option values to theme::segmented (None matches no segment, so the widget needs no change), do the same for wall Justify, and add a mixed-pick test for each.
- **Notes:** Read in code, not reproduced on screen. The wall Fill row writes a whole style, so a mixed pick there needs care not to overwrite the others.
- **Drift code:** app/panels.rs:1521-1534 (shown = Solid), 1262-1266 (Mixed), app/wall_ui.rs:106-118 (Thickness checks), 157-168 (Justify and Fill use first), theme.rs:804-912

#### U-05 Make Esc and key blocking cover Report a problem and Drawings left open
bug lead · small · auto tier · high confidence

- **From:** Lapin's help box ignores Esc (seen running); checking Drift for the same fault found it.
- **Drift today:** Esc closing, and holding back the canvas keys, both use one list of 12 windows. 'Report a problem' and 'Drawings left open' (the sessions left behind) are not in it. So with either open Esc appears not to close it, and canvas keys such as Delete appear to still act on the drawing behind. Read in code, not run.
- **Change:** Add both to the list (Esc on Drawings left open means Later, or Cancel while it is asking about Delete).
- **Why:** A key pressed while reading a box cannot delete geometry behind it.
- **Next step:** Add both windows to the existing test that opens each dialog, presses Delete and Esc, and see it fail; then add the two list entries.
- **Notes:** No issue found by search. A test that lists every theme::dialog id against WINDOWS would stop the next one being missed.
- **Drift code:** crates/drift-app/src/app/dialogs.rs:8-21 (WINDOWS), 93-112 (window_open), 135-166; lib.rs:1368 (keys run unless any_dialog_open); FEATURES.md not affected

#### U-06 Cap sheet-label menus as well as panel rows
change to existing · small · auto tier · medium confidence · issue: #531 (already listed there; no new scope)

- **From:** Truncated and colliding labels seen running in CreaBIM 1.2.1 (at fit zoom) and OCD 1.4.1.
- **Drift today:** #531's own progress note says menus that list sheet labels (More sheets, Move to sheet, Place on …) still lay out at the popup's width with no cap. Place on is built straight from the sheet label.
- **Change:** Shorten long sheet labels in those menus, with a tooltip.
- **Why:** A long sheet name no longer makes an oversized menu.
- **Next step:** Include in the next #531 sweep.
- **Notes:** The menu widths come from the issue's note and were not measured here.
- **Drift code:** app/sheets_ui.rs:484-495 (Place on), app/sheet_editor.rs:940-950 (Move to sheet labels); #531 comment

#### U-07 Count everything picked, and give mixed picks a Delete button
change to existing · small · auto tier · high confidence · issue: #425

- **From:** Lapin and CreaBIM keep one panel for mixed picks (read in code).
- **Drift today:** Inspectors are tried in order and the first match wins. A pick of walls with other things goes to the wall inspector, titled only 'N walls'. Curves with a block copy or fill use the curves' view, whose title counts sketch items only. The mixed inspector has a hint about Delete but no button, while the general one has.
- **Change:** Title and summary count every kind picked; mixed picks get the same Delete selection button.
- **Why:** You can see exactly what an action is about to change.
- **Next step:** Table of pick mixes against what the Inspector shows, then one PR for title and Delete.
- **Notes:** Fill and block inspectors step aside for curves.
- **Drift code:** app/panels.rs:1325-1378 (mixed), 1389-1402 (order), 1497-1508 (curves title), 1601-1606 (Delete); app/wall_ui.rs:86-104

#### U-08 Give a palette search that finds nothing a next step
change to existing · small · auto tier · high confidence

- **From:** OCD lists fallback rows such as search the help when nothing matches (read in code).
- **Drift today:** It says only 'Nothing matches'. The guide opens at its front page, from a command called User guide.
- **Change:** Offer 'Open the user guide' there, or a guide search if the website gains one.
- **Why:** A dead end becomes a way on.
- **Next step:** Add one row that runs the existing guide command.
- **Notes:** No guide search page was found in website/src/pages. Also from OCD and parked: arguments typed after a command, usage weighting, and a 'Where is' ring round the button.
- **Drift code:** app/palette.rs:595-600, 447, commands.rs:1990-1998

#### U-09 Add a permanent whole-app layout test for cut or off-window text
test or tooling · medium · auto tier · high confidence · issue: #531 (its first 'Done when' item); helps #425

- **From:** OCD draws frames with no window and checks control rectangles and painted text for cuts, overlaps and off-window controls at three widths (read in code).
- **Drift today:** text_fit.rs tests named Sheets rows, sheet tabs and one palette row only. An ignored screenshot run already renders 1920x1080, 3440x1440 and 4K at 150%. The test harness takes any window size.
- **Change:** A headless helper that reports (a) controls outside the window, (b) text hard-cut sideways, and (c) a report-only list of shortened texts, over panels, selection kinds, menus and dialogs with long names in imperial and metric.
- **Why:** It produces the list #531 asks for and stops overflow returning.
- **Next step:** First PR only reports and includes a planted fault; later PRs fix items and shrink an allow-list.
- **Notes:** Exclude canvas, sheet drawing, scroll overflow and text being typed. 'Shortened with no tooltip' needs a hover pass. Keep to few harness instances because of #353. Real monitors stay the owner's check.
- **Drift code:** crates/drift-app/src/ui_tests/smoke/text_fit.rs, ui_tests/fresh.rs:17-29 and 666-670

#### U-10 Test that hover, pressed and selected look different in every theme
test or tooling · small · auto tier · high confidence

- **From:** OCD's token tests check that state fills differ on every surface (read in code).
- **Drift today:** Theme tests cover text contrast on panels, surface steps and hairlines in Midnight, Obsidian and Light. None compares hover, pressed and selected fills.
- **Change:** One test per skin that the state fills differ from rest and from each other by a set amount.
- **Why:** A theme tweak cannot quietly remove button feedback.
- **Next step:** Add beside the existing contrast tests.
- **Drift code:** theme.rs:208-215 and 2150-2210

### Panels, messages and interface: needs decision

#### U-11 Keep an error until the next edit or a dismiss, with recent messages
change to existing · small · auto tier · high confidence · issue: none; helps #513 and #534 explanations be read

- **From:** Lapin holds a problem until replaced or closed and has a message strip with Copy; OCD keeps every toast in a list, merges identical ones and pauses on hover (both read in code).
- **Drift today:** One status slot: 4 s, or 12 s for errors, overwritten by the next message. Errors are also logged, but nothing in the window shows past messages. A click on a toast works only for the Selection filter message.
- **Change:** Errors stay until the next edit, Esc or a click; the status bar lists the last few messages with Copy. No queue or notification centre.
- **Why:** The reason a relation or import was refused is still there after the eye leaves the drawing.
- **Next step:** Owner decides how an error leaves, and whether the list belongs in the status bar.
- **Notes:** The tier follows the files touched.
- **Drift code:** app/document.rs:1028-1034, app/view.rs:1875-1920; drift-edit/src/editor/outbox.rs:8-16

#### U-12 Make the selection count a row of chips: click to keep one kind
change to existing · small · auto tier · high confidence · issue: #425

- **From:** CreaBIM says what a mixed box pick took, with counts, and offers 'Keep only…' per kind in the status bar (read in code and its screenshots).
- **Drift today:** A mixed pick shows 'N selected' and one plain summary line. Setting the Selection filter does narrow the current pick at once, but it stays on for later picks until turned off, and it has seven broad kinds: all curves and walls are 'Edges', so 'only the arcs' or 'only the walls' is not possible.
- **Change:** Draw the summary as chips ('12 lines', '3 arcs', '2 texts'); a click keeps only that kind in this pick and leaves the filter alone.
- **Why:** Pick roughly, then narrow, without changing how the next pick works.
- **Next step:** Owner decides what a click does, and whether Shift-click drops a kind.
- **Notes:** No keep-only or select-similar command found; a block copy has 'Select all copies'. Walls, groups and openings must count as one thing (#589).
- **Drift code:** app/context_ui.rs:724-760 (set_pick_filter narrows the pick); crates/drift-edit/src/editor/filter.rs:28-75 (kinds), app/panels.rs:131-140, 1343-1371, 1497-1508

#### U-13 Scale the label column with the panel's width
change to existing · small · auto tier · medium confidence · issue: #425, #531

- **From:** CreaBIM's label column scales with the panel between a minimum and a maximum, next to its control (read in code).
- **Drift today:** The label column is a fixed 88 points, left-aligned, at any dock width; long labels are shortened.
- **Change:** Try a proportional, clamped column, with the label nearer its control.
- **Why:** Wide docks at 3440x1440 and 4K read as pairs, and fewer labels are cut.
- **Next step:** Render the Inspector at 240, 320 and 480 points both ways and let the owner choose.
- **Notes:** A look decision; no proof yet that it is better.
- **Drift code:** theme.rs:1194-1225, 1232

#### U-14 Move standing how-to prose out of the panels
change to existing · small · auto tier · high confidence · issue: #425

- **From:** CreaBIM sends how-to text to the status bar and keeps none in Properties (read in code).
- **Drift today:** Panels carry permanent sentences: 'A group is one thing; a block is a thing you reuse.', 'Shared by every sheet it's on', the several-views tip, the model annotations paragraph, the mixed-pick hint and the project note. The Sheets panel's own hints were already removed in #519.
- **Change:** Keep facts (counts, states) in panels; move instructions to hover or the status line.
- **Why:** Shorter panels with more real settings in view.
- **Next step:** List every standing sentence, mark keep / hover / status line, and have the owner read it once.
- **Notes:** Keep empty-state help (an empty sheet, nothing selected). Any sentence sent to the status line on a sheet depends on the sheet status-hint entry. #425 has no Done when, and its panel look is the owner's.
- **Drift code:** app/groups_ui.rs:108-114, app/sheets_ui.rs:1929-1940 and 3236-3240, app/sheet_editor.rs:940-952 and 1005-1024, app/panels.rs:1373-1377; PR #519 (merged)

#### U-15 State the reach of a shared edit as a number you can click
change to existing · small · auto tier · medium confidence · issue: #425

- **From:** OCD says 'a change affects 6 elements' beside a shared value (seen running); CreaBIM shows a related thing as a chip that selects it (read in code).
- **Drift today:** A block copy's Definition shows its copy count. A view on a sheet says 'Shared by every sheet it's on' and 'also on …' as plain text. Only 'Referenced by' marks are clickable.
- **Change:** Replace the view sentence with 'On 3 sheets' chips that open each sheet, and use the same row for a block's other copies.
- **Why:** You see what an edit will touch, and can go there.
- **Next step:** Reuse the Referenced by row for a view's sheets.
- **Notes:** A panel-look choice, so it belongs to #425. A view could show each sheet it is on as a chip that opens that sheet with the view picked.
- **Drift code:** app/sheets_ui.rs:3235-3240, app/sheet_editor.rs:958-973, app/mark_views.rs:129-156, app/blocks_ui.rs:600-615

#### U-16 Filter the Sheets and Views lists by name or number
change to existing · small · auto tier · high confidence · issue: #425 (Sheets / Views rework)

- **From:** Lapin's mock shows a browser filter its real browser lacks; OCD's and Lapin's place dialogs filter sheets by typing (read in code, place list in OCD seen running).
- **Drift today:** The Sheets panel lists sheets with nested views, then every view again, with no filter. Layers, Blocks and Keyboard preferences already have one.
- **Change:** One filter field over both lists, shown once they are long.
- **Why:** A forty-sheet set can be searched as layers and blocks can.
- **Next step:** Add theme::search_field to the panel with a name/number/title match.
- **Notes:** Owner already wants the panel reworked; decide it there. Nesting, drag to place, 'not placed' labels and per-view layers already match or beat the three apps. Same panel decision: split Views into Not placed and Placed, with counts, so placed views are not all listed twice.
- **Drift code:** app/sheets_ui.rs:1489-1680, 3112-3173; layers_ui.rs:720; app/blocks_ui.rs:228

#### U-17 Place a view on any sheet from its menu
change to existing · small · auto tier · high confidence · issue: #425

- **From:** Lapin's Place on sheet dialog searches sheets by number or name, makes a new one, and says when a view is already on a sheet (read in code); OCD's list shows which sheet each view is on (seen running).
- **Drift today:** A view's menu offers one sheet: the one last shown, or the first sheet if none has been. Dragging the view onto another sheet's row does place it there. A view already on a sheet has Move to sheet, listing the rest.
- **Change:** 'Place on sheet' listing all sheets with a filter and New sheet, marking those that already show it.
- **Why:** Placing a view does not require opening the right sheet or a precise drag first.
- **Next step:** Extend place_target to a list; decide whether placing also opens the sheet.
- **Notes:** Cap label widths here too (#531). The docs line in docs/guide/reference/panels.md ('it names the open sheet') changes with it. Decide together with the list filter.
- **Drift code:** app/sheets_ui.rs:484-495, 535-541, 590-596 (current_sheet fallback), 1553, 1564-1566, 1683-1690

#### U-18 Put a picked view's common controls in the sheet's top bar
change to existing · medium · auto tier · medium confidence · issue: #425

- **From:** OCD decides a small sheet toolbar with one pure function (view picked, view being edited) and drops items in order when narrow (read in code); Lapin shows three small icons on the view's frame (seen running).
- **Drift today:** On a sheet with Select, the tool options bar is empty by design; scale, title, border and crop are in the Inspector, under a 3,548-line sheets_ui.rs. A view's crop picked in the model already gets a top-bar strip.
- **Change:** Use that same strip on a sheet for scale, title, border, crop and open in model, with the 'what shows' rule as a tested function. The panel stays a list.
- **Why:** The most used view settings are beside the sheet rather than down a panel.
- **Next step:** Owner picks which controls move and whether the Inspector keeps them, so a value is not shown twice.
- **Notes:** Do not float a bar over the sheet: Lapin's strip covers the sheet's bottom edge and shows Wall and Door tools there (seen running).
- **Drift code:** app/context_ui.rs:523-525, app/sheets_ui.rs:3219-3290, docs/guide/reference/panels.md:158-163

#### U-19 Edit a title block cell by double-clicking it on the sheet
change to existing · medium · auto tier · high confidence · issue: none; can precede #445

- **From:** OCD: double click edits that cell, with the project value as the hint; clearing it returns to the inherited value (read in code). Lapin's double click opened a drawing tab instead (seen running).
- **Drift today:** Fields are edited only in the Inspector and Drawing settings. No title block hit-testing found in the sheet code; sheet notes already edit in place.
- **Change:** Return named cell rectangles from the title block; double-click edits the sheet's own value, computed cells refuse plainly, and shared cells say they change the project.
- **Why:** You edit the text where you read it.
- **Next step:** Owner confirms it counts as usability; then cell rectangles for all the block styles.
- **Notes:** Inheritance hints exist only for title and company today. A field that exists only on the project must say it changes every sheet.
- **Drift code:** app/sheets_ui.rs:2063-2175 (fields), app/sheet_annot_ui.rs:348 (in-place notes); drift-draft/src/sheet.rs (cell, draw_modern)

#### U-20 Go to a sheet, layer or block by name from the palette
change to existing · small · auto tier · high confidence · issue: #425 (helps)

- **From:** CreaBIM's Ctrl+K lists views and sheets to open beside commands (read in its screenshots).
- **Drift today:** Palette entries are the command registry plus the drawing's options. No sheets, views, layers or blocks by name.
- **Change:** Add 'Go to sheet …', 'Zoom to view …', 'Make layer … current' and 'Place block …', ranked under commands.
- **Why:** Navigation that works without opening a panel, and helps the Sheets rework.
- **Next step:** Start with sheets and layers, built the way options are now.
- **Notes:** Keep rows distinct: Lapin's palette answered 'dim' with three near-identical rows and then noise (seen running). Cap matches so a 200-layer drawing does not swamp commands.
- **Drift code:** app/palette.rs:107-160

#### U-21 Open the guide at the active tool with F1
change to existing · small · auto tier · high confidence

- **From:** CreaBIM's F1 opens the page for the running command, tool or picked thing, and tests fail if a tool has no page (read in code).
- **Drift today:** No F1 binding found. Help opens the guide's front page in the browser; ? lists shortcuts. tools.md has a row per tool but headings only per group.
- **Change:** F1 opens the guide at the active tool; a test checks that every tool has a target there.
- **Why:** The answer about the tool in hand is one key away.
- **Next step:** Decide how tool rows get addresses (headings or anchors), then add the link table and the coverage test.
- **Notes:** Keep help on the web. Lapin's F1 box does not close with Esc, and its help answered 'rectangle' with SketchUp faces (seen running).
- **Drift code:** commands.rs:1990-1998 and 2019-2023, app/palette.rs:447, links.rs:17, docs/guide/reference/tools.md (group headings only)

#### U-22 Give each kind of message its own mark, not only its own color
change to existing · small · auto tier · high confidence

- **From:** OCD's toast levels have different icon shapes (circle with i, check, triangle, cross), with color only backing them up (read in code).
- **Drift today:** A Drift message shows the same dot for all kinds; only its color differs: green for done, red for wrong, gray for information.
- **Change:** Draw a check, a cross or bar, and a plain dot for the three kinds, in the same place and colors.
- **Why:** Success and failure can be told apart without telling red from green, or at a glance.
- **Next step:** Draw the three marks in overlay::toast with existing icon code, and have the owner look at them in all three looks.
- **Notes:** A look decision. Do it with, or after, the two message bug leads; toast tests are in ui_tests/quick_bar.rs.
- **Drift code:** crates/drift-app/src/overlay.rs:588-640 (ToastKind::dot), 700-716 (one circle for all)

#### U-23 Pin a placed view so it can't be moved or cropped by accident
new feature · medium · gated tier · high confidence · issue: #425

- **From:** Lapin: a pinned view is still picked, but never moved, nudged or cropped, and is picked last under the pointer (read in code).
- **Drift today:** A placed view has title, border and layers, but no lock. None found in sheets.rs or the sheet editor.
- **Change:** A pin flag per placed view, shown on its row and frame, respected by drag, arrow keys and crop.
- **Why:** A finished sheet survives stray drags.
- **Next step:** Owner decides if it counts as usability; then the format field.
- **Notes:** File format change (drift-io). Two new actions, pin and unpin, in the one shared view menu.
- **Drift code:** crates/drift-core/src/sheets.rs:406-417, 435-460

#### U-24 Explain a canvas that looks empty when the drawing is not
new feature · small · auto tier · medium confidence

- **From:** OCD picks one reason with a pure function and offers the one fixing action on a card (read in code).
- **Drift today:** A start panel covers an empty drawing, and an empty sheet explains itself. No message was found for a model with content but nothing showing (all layers off, or panned away). The status bar already has pills for hidden dimensions and notes.
- **Change:** A pure blank_reason function (layers off, panned away, empty option) and one small card or status pill with the fix: Show all layers, or Zoom to fit.
- **Why:** A blank canvas no longer looks like lost work.
- **Next step:** Owner chooses card or status pill; the pill matches the existing 'Dims & notes off · Show' pattern.
- **Notes:** Searched panels, view, quick_bar and layers code; not every file. The header of quick_bar.rs still mentions an empty-canvas hint that is not in that file now. Must not work every frame on big drawings.
- **Drift code:** app/start_ui.rs:140-175, app/sheet_editor.rs:1070-1085, app/panels.rs:2240-2300, layers_ui.rs:1133-1150

#### U-25 Show an interface scale setting, or turn the hidden zoom keys off
new feature · small · auto tier · high confidence

- **From:** OCD offers fixed scale steps in Settings (read in code). CreaBIM had, and has since fixed, a crash at a saved scale caused by a 3D texture limit (its issues).
- **Drift today:** Preferences has no scale. egui's built-in Ctrl+Plus / Ctrl+Minus zoom is on by default on the desktop, Drift does not turn it off, and the factor is saved with egui's memory. No Drift test sets a zoom factor. With AutoCAD-style keys Ctrl+0 hides panels and is used up before egui sees it, so it cannot reset the scale there. Read in code, not run.
- **Change:** Either a visible Scale setting with Reset in Preferences, or turn off the built-in zoom keys. The start-up test is a separate, ready entry.
- **Why:** 4K and 3440x1440 users can size the interface on purpose, and recover from an accidental change.
- **Next step:** After the start-up test: choose between a visible setting and no zoom.
- **Notes:** The web build turns the shortcut off in egui; the browser zooms instead.
- **Drift code:** Cargo.toml:29 (persistence); crates/drift-app/src/app/start_ui.rs:721-747, keymap.rs:83, app/keyboard.rs:372-375 (consume_shortcut), ui_tests/fresh.rs:17-24; egui 0.36.2 src/memory/mod.rs:230-253 and 334, src/context.rs:2446 (zoom at end of pass), src/gui_zoom.rs:33-46

### Panels, messages and interface: later

#### U-26 Tie an Undo button on a message to the exact step it reports
change to existing · small · auto tier · medium confidence

- **From:** OCD offers Undo on a toast only while the history entry it reports is the last one (read in code, with tests).
- **Drift today:** Toasts have no actions except 'pick everything' on the Selection filter message. Some messages report side effects (relations removed, fills changed) with no way back except Ctrl+Z.
- **Change:** For messages that report something the user did not directly ask for, add Undo that works only while that step is on top.
- **Why:** An unwanted side effect can be reversed where it is announced.
- **Next step:** Decide after the persistent-error entry; list the messages that would qualify.
- **Drift code:** drift-edit/src/editor/outbox.rs:13-16, app/view.rs:1903-1918

#### U-27 Define text roles and move panels to them
change to existing · medium · auto tier · medium confidence · issue: #425

- **From:** OCD gives every text a role that fixes size, weight, line height and colour (read in code).
- **Drift today:** theme.rs has a six-step size scale, named radii and central colours. Code still builds fonts by hand in 76 FontId places (non-test files), about 15 with a literal size, and spacing has 135 literal add_space calls.
- **Change:** A small Role set (caption, label, body, section, title, number, status) on top of theme::size, used as panels are reworked.
- **Why:** Panels look like one product without per-panel tuning.
- **Next step:** Add the roles with #425's first panel; no separate sweep.
- **Notes:** Do it inside the rework to avoid clashes. Some literals are data or the wordmark. A control-radius token already exists in Drift. Internal clean-up; do it as panels are reworked.
- **Drift code:** theme.rs:263-278, 430-452; counts by grep of crates/drift-app/src

#### U-28 Start new drawings from the owner's own setup file
new feature · medium · gated tier · high confidence · issue: #445 covers title blocks only; this adds the whole starting drawing

- **From:** CreaBIM templates are ordinary files that always open as a new unsaved project, kept in one folder (read in code).
- **Drift today:** New drawings keep only units and the title block logo. No template feature found. The start panel offers New sketch, units, open, recent files and an example.
- **Change:** 'Use this drawing for new ones' in Preferences: new drawings start with its layers, sheets, title block and styles.
- **Why:** Office layers and sheets are set up once, not per drawing.
- **Next step:** Owner decides if this waits for #445 or goes first as 'start from a file'.
- **Notes:** Ship no sample templates. Opening as untitled must never save over the template. Opening goes through app/document.rs (gated).
- **Drift code:** app/new_drawing.rs:1-30, app/start_ui.rs:140-300, 749-800

#### U-29 Ratchet hard-coded font sizes and colors so they only go down
test or tooling · small · auto tier · medium confidence · issue: #425

- **From:** OCD counts literal color, font and spacing calls per file against a falling baseline (read in code).
- **Drift today:** No source lint. Most literal colors outside the theme are real data (color picker, annotations).
- **Change:** A test that counts literal font sizes and UI colors per file, with an exempt mark.
- **Why:** Keeps the cleaned panels clean.
- **Next step:** Wait until #425 has landed; spacing left out.
- **Notes:** Low value: no direct benefit to the person drawing, and merge friction between sessions.
- **Drift code:** grep: about 15 literal font sizes; annotations.rs and colour/ are data

### Panels, messages and interface: parked

#### U-30 Consider a high-contrast look only if a need appears
new feature · small · auto tier · medium confidence

- **From:** Lapin ships a high-contrast theme; CreaBIM nudges accent text until it reaches 4.5:1 (both read in code).
- **Drift today:** Four choices: System, Midnight, Obsidian, Light, with contrast tests on text. User-chosen dimension colors are already checked against the canvas; no general run-time corrector for UI text on user colors was found.
- **Change:** None now. If a user swatch is ever used behind or as UI text, correct it at draw time.
- **Why:** Keeps the three designed skins good rather than adding variants.
- **Next step:** Grep for UI text drawn in user colors when the Layers panel is next touched.
- **Notes:** CreaBIM's eight themes, two hand-fixed after contrast failures, show the cost of many looks. OCD has seven.
- **Drift code:** theme.rs:53-61 and 2155-2180, annotations.rs:93-100

## 10. Sheets, annotation, blocks, import and export

### Sheets, annotation, blocks, import and export: ready

#### O-01 Use one rounding rule for every shown size
bug lead · small · auto tier · high confidence

- **From:** A Lapin tracker issue about rounding prompted the check; the fault described is in Drift.
- **Drift today:** Decimal labels, areas and angles use fixed formatting (ties to even on the binary value); readouts and inch fractions use round(). 1/16 in at 3 decimals can read 0.062 in a label and 0.063 in a readout, and solve noise can split equal sizes.
- **Change:** One helper that snaps within the existing noise band, then rounds half away from zero, used by lengths, angles, areas, readouts and fractions. Keep the ~ mark.
- **Why:** Equal sizes should print the same number everywhere on a drawing.
- **Next step:** Tests for 12.25 at 1 decimal, and 1/16, 3/16 and 5/16 in at 3 decimals, each plus and minus 1e-9.
- **Notes:** Runs the heavy drag matrix (drift-core). The formatting was checked with a standalone program, not in Drift.
- **Drift code:** drift-core/src/units.rs:228-263, 283-312, 345-350, 380-392; drift-app/src/annotations.rs:1185-1200

#### O-02 Import good .pat patterns when one in the file is bad
bug lead · small · mixed tier · high confidence

- **From:** Lapin strips a byte order mark and CreaBIM reports skipped lines; read only in code.
- **Drift today:** parse_pat fails the whole file on the first bad line, and a byte order mark makes the first line fail. The import also treats an unreadable stored list as empty and then replaces it.
- **Change:** Strip the mark, drop only the patterns holding a bad line, say how many came in and why others didn't, and never lose stored patterns.
- **Why:** Manufacturer pattern files import instead of failing outright.
- **Next step:** Failing tests first: a file with a mark, one bad pattern among three, and a bad stored list.
- **Notes:** By reading, not run. Beside #441, which covers crashes. Drop a whole pattern rather than one family, or the hatch would be wrong. Keep strict parsing for built-ins. Existing tests expect an error. A stored list is written by Drift, so the last case is rare. Two PRs: the byte order mark and keeping good patterns are drift-draft (auto); the counts and the stored list are document.rs (gated).
- **Drift code:** drift-draft/src/pattern.rs:209-315; drift-app/src/app/document.rs:994-1020; drift-edit/tests/hostile_inputs.rs

#### O-03 Fix MTEXT direction, lost spaces and special codes
bug lead · small · gated tier · medium confidence

- **From:** Lapin's DWG notes record the 2018 embedded-object fault turning text on real files; document and code only.
- **Drift today:** MTEXT takes the first group 11 as its direction with no stop at an embedded object, every value is trimmed so a space at a text-chunk join is lost, and an \M+ code swallows text up to the next semicolon.
- **Change:** Cut the record at the embedded object, trim only codes, numbers and names, and handle \M+ on its own.
- **Why:** Notes from AutoCAD come in straight and with their words apart.
- **Next step:** Record-level tests for the first two; the special code and surrogate-pair cases are rare.
- **Notes:** By reading; no real file opened. DWG text chunk joins are affected, but ordinary DWG MTEXT direction is not, because acadrust writes its own direction first.
- **Drift code:** drift-io/src/dxf_import.rs:548-556, 1656-1658, 2207

#### O-04 Handle moved viewport targets and off-plane DXF entities
bug lead · medium · gated tier · high confidence

- **From:** OCD separates plan, mirrored and off-plane entities; Lapin tests z only. Code only.
- **Drift today:** Layout viewports read their centre, target and quarter-turn twist, not direction, other twists or frozen layers. Only a negative z normal counts as flipped, so an entity on a side plane is drawn flat without a word.
- **Change:** Add the target to a viewport's centre, hide its frozen layers in the view, and say when a twist or a side direction can't be kept (views can't turn). Skip and count off-plane entities, with a tolerance.
- **Why:** Imported layouts show the right part and layers of the model.
- **Done (#805):** a viewport's target, and a twist by quarter turns.
- **Next step:** Frozen layers.
- **Notes:** By reading; a real layout file should confirm.
- **Drift code:** drift-io/src/dxf_import.rs:388-391, 2610-2648; drift-core/src/sheets.rs:342-364 (no angle, has hidden_layers); docs/archive/cad-interop-audit.md:197-198, 359

#### O-05 Scale block copies and real-size hatches when calibrating
bug lead · medium · gated tier · high confidence

- **From:** Lapin's trace-scale test is only a test shape; the fault was found by reading Drift.
- **Drift today:** Calibrate keeps track of curves, texts and underlays. Block copies and hatch origins or scales from the same DXF/DWG stay at the old size, and an import made only of copies skips the step silently.
- **Change:** Record the new copies and fills, scale copies about the picked point, move hatch origins, and scale only real-size hatches.
- **Why:** Calibrating a plan full of blocks would otherwise give a wrong drawing with no warning.
- **Next step:** Failing test: a line and a block calibrated by 2, then undo once.
- **Notes:** By reading, not run. Also check fill seeds, views made from layouts, and a non-finite distance.
- **Drift code:** drift-edit/src/underlays.rs:81-86, 611-666; drift-app/src/app/import_ui.rs:617-645; drift-io/src/dxf_import.rs:4138-4167

#### O-06 Honour hidden PDF layers in underlays and covering fills
bug lead · medium · gated tier · high confidence

- **From:** None of the three handles hidden layers; the fault was found by reading Drift's reader.
- **Drift today:** Layer off states are read, but underlay pages take every path, letter and picture, and an opaque fill on an off layer can still remove visible lines.
- **Change:** Leave off-layer content out of underlays and count it, and let off-layer fills cover nothing.
- **Why:** A reference PDF shows what it prints and loses no linework.
- **Next step:** Tests first, including two layers of the same name with one on and one off.
- **Notes:** By reading, not run. Track layers by object, not name. Illustrator files come through this reader too.
- **Drift code:** drift-io/src/pdf_import.rs:193-229, 558, 919-935, 1555-1600, 1771

#### O-07 Stop PDF pattern fills covering lines as solid colour
bug lead · small · gated tier · high confidence

- **From:** OCD resets to black and CreaBIM documents black gradients; neither is a model. Found by reading Drift.
- **Drift today:** A pattern colour keeps the previous colour (a test asserts this), so the fill comes in solid and, if opaque, hides lines under it without a count.
- **Change:** Emit no fill, cover nothing, count it as a pattern fill, and keep the outline for underlays.
- **Why:** Hatched areas in a reference PDF stop erasing geometry.
- **Next step:** Replace the asserting test, then change the fill path.
- **Notes:** Same file as the hidden-layer, box-clip and reporting items: take them as one sequence. Do not expand tiles; no gradients.
- **Drift code:** drift-io/src/pdf_import.rs:684, 747, 919, 2329-2362

#### O-08 Clip PDF form content to its box, without losing text
bug lead · medium · gated tier · medium confidence

- **From:** Lapin and OCD share the same gap; found by reading Drift.
- **Drift today:** Placed PDF forms use their matrix, resources and layer, but their bounding box is never applied, so content can spill past its frame.
- **Change:** Clip to the box, with a tolerance for text at its edge, a containment test before calling a picture cropped, and an empty clip path that hides what follows.
- **Why:** Placed details and viewports stay inside their frames.
- **Next step:** Tests for spill, text at the box corner and a picture wholly inside.
- **Notes:** Many producers also write an explicit clip, so it bites less often. The naive fix would drop text at box corners.
- **Drift code:** drift-io/src/pdf_import.rs:1597-1599, 1675-1717

#### O-09 Read SVG styles, color names and shapes Drift now drops
bug lead · several small · gated tier · high confidence

- **From:** CreaBIM's scanner is weaker and OCD's SVG is export only; found by reading Drift.
- **Drift today:** Clip-path and mask are read only as attributes, only a short list of color names and no hsl() is known, content nested past a depth limit returns silently, and a clip's children merge into one even-odd area.
- **Change:** Read clip and mask from styles, add the CSS color names and hsl(), keep a shape with an unknown color and note it, count depth drops, and join clip children.
- **Why:** Exported art comes in whole, or Drift says what it left out.
- **Next step:** One small SVG test per case.
- **Notes:** The first two are ordinary exporter output; deep nesting is rare. Unrelated to #427 (canvas antialiasing). Split into several small PRs.
- **Drift code:** drift-io/src/svg_import.rs:293-300, 678-741, 803-806, 840-866

#### O-10 Keep true size for unusual SVG and PDF pages
bug lead · medium · gated tier · high confidence

- **From:** OCD intersects crop and media boxes; neither reference reads UserUnit. Code only.
- **Drift today:** An SVG whose viewBox shape differs from its size is stretched, symbols and nested SVGs ignore their viewBox, PDF UserUnit is unread, and a CropBox is used as it is.
- **Change:** Scale uniformly by the SVG rule unless the file says stretch, honour nested viewBoxes, apply UserUnit, and limit the crop to the media box.
- **Why:** Imported artwork has the right proportions and size.
- **Next step:** Test a mismatched viewBox and a UserUnit page.
- **Notes:** Re-importing a mismatched SVG will change its size, which is the correction. These files are uncommon.
- **Drift code:** drift-io/src/svg_import.rs:115-124, 884-913; drift-io/src/pdf_import.rs:479-481

#### O-11 Fit long text in ISO and ASME title blocks and revisions
bug lead · small · auto tier · high confidence

- **From:** Lapin's own audit lists title block text wider than its cells and a faulty shrink rule; document only. CreaBIM and OCD have colliding text on plan (seen running).
- **Drift today:** The Modern strip shrinks and then cuts long values. The ISO and ASME cells and the revision table draw their values whole, so a long client or revision note runs into the next cell, and a long title runs out past the frame (by reading, not rendered).
- **Change:** Use the same fit rule in those cells, taking the cell's width.
- **Why:** Title blocks print clean with real project names.
- **Next step:** Failing test: a long title, client and revision note on ISO and ASME, checked against their cells.
- **Notes:** Not #531, which is the interface. Visible page change for sheets that overflow today. Goes with the title block overlap test.
- **Drift code:** drift-draft/src/sheet.rs:184-203, 320-370, 394-410, 776-821, 917-975

#### O-12 Refuse a variable that makes a wall, offset or opening zero
bug lead · small · auto tier · high confidence

- **From:** OCD's parts can fold over at small sizes (read in code only); Lapin 0.1.2389 accepted a 300 mm five-seat sofa (seen running). The fault was found reading Drift.
- **Drift today:** When a formula comes to zero or less, wall thickness, offset distance and opening width silently keep the old number, so the formula and the geometry disagree. A door width below its frame allowance gets a zero leaf, and a width that no longer fits is only noted as uncut.
- **Change:** Refuse the parameter change by name, as a conflict already is, for sizes of zero or less. Decide separately about widths that no longer fit.
- **Why:** A formula and the size it drives can't disagree without saying so.
- **Next step:** Failing tests for each of the three, driven by a variable set to 0.
- **Notes:** By reading, not run. Separate from #605. A slider scrub should keep its last good value, as it does for conflicts. Zero or less only. Widths that no longer fit are a separate decision.
- **Drift code:** drift-edit/src/walls.rs:1225-1243; drift-edit/src/offsets.rs:175-190; drift-edit/src/openings.rs:630-660; drift-geom/src/walls/openings.rs:176-186

#### O-13 Add ARCH paper sizes and a custom size field
change to existing · small · auto tier · high confidence

- **From:** CreaBIM's US set lists ARCH A to E1 and ANSI sizes, with ARCH D as its default; read only in code.
- **Drift today:** The size list is ISO A4-A0 and ANSI A-E. Custom sizes come only from CAD layout imports or existing files, so a 24 x 36 in sheet cannot be set up in the UI, and an imported ARCH layout shows as a size in mm.
- **Change:** Width and height fields for a custom size, plus ARCH A, B, C, D, E1 and E presets that set that custom size and are recognised by name when read back. Two open points: the ANSI border margins, and the ASME block's SIZE cell, which reads '-' for any custom size.
- **Why:** 24 x 36 is an everyday sheet for a US architect.
- **Next step:** First PR: the custom size fields. Second: the presets, with a save and reload test for each.
- **Notes:** Custom plus size needs no reader bump and older builds show the right paper. New keys would need a bump (allowed in beta), so the owner may prefer them. Only the border margin depends on is_ansi; the Modern block uses its own. drift-core also runs the heavy matrix. PaperSize::Custom already saves and loads with its size, so this route needs no file format change.
- **Drift code:** drift-core/src/sheets.rs:22-118; drift-app/src/app/sheets_ui.rs:2042-2052; drift-draft/src/sheet.rs:46-63; drift-io/src/sheets.rs:550-560, 661-665; drift-io/src/dxf_import.rs:4187-4196; docs/file-format.md section 1

#### O-14 Bring in multileaders, tables and arc dimensions
change to existing · medium · gated tier · high confidence

- **From:** OCD lowers leaders, multileaders, table references and arc dimensions to geometry; read only in code. Drift's own CAD audit already lists this as batch D.
- **Drift today:** Only DIMENSION draws its block. Arc and large radial dimensions, tables and multileaders are counted as left out; leaders lose their arrowheads with a note.
- **Change:** Draw arc and large radial dimensions by their block, place a table's block, read multileaders from their stored context (the audit ranks these highest), then draw leader arrowheads.
- **Why:** Callouts and tables in architectural files stop disappearing.
- **Next step:** File batch D as an issue; start with the two dimension kinds in the DIMENSION case, with a test, then multileaders.
- **Notes:** Three or four separate PRs. Multileader parsing is the medium piece. acadrust's output for these was checked in its source only, not on a file. New import coverage, so check it against the usability-and-bugs focus.
- **Drift code:** drift-io/src/dxf_import.rs:1548, 1806-1830; docs/archive/cad-interop-audit.md:34-36, 154-155, 340-341, 372

#### O-15 Show a CAD import's size and unit, with a unit choice
change to existing · small · gated tier · high confidence

- **From:** Lapin's unit-guessing history shows wrong declared units are common and guessing fails; code and notes only.
- **Drift today:** The DXF/DWG summary lists curves, texts, copies and layers, but no size. The unit is the file's, else the drawing's.
- **Change:** Show the width and height it will have and the unit it was read in, and offer a unit choice when the file names none. Never override a declared unit silently.
- **Why:** A drawing 25.4 times too big is seen before it comes in.
- **Next step:** Add the size line; then decide how the unit choice sits beside Drawn at.
- **Notes:** The size line is ready; the unit choice wants a quick owner look.
- **Drift code:** drift-app/src/app/import_ui.rs:806-830; drift-io/src/dxf_import.rs:2258-2266

#### O-16 Report what a PDF import leaves out
change to existing · several small · gated tier · medium confidence

- **From:** Lapin reads page annotations and reports warnings; read only in code.
- **Drift today:** Markup annotations are never read or mentioned, a half-decoded page is taken as whole, all fills and clips are treated as even-odd, and some letters in fonts without a Unicode map can drop uncounted.
- **Change:** Count visible markups and say so, note a page that stopped decoding, carry the winding rule, and report uncounted letters.
- **Why:** A reviewer's markups don't vanish without a word.
- **Next step:** Split it: markup count and winding rule first. Drawing the markups is the owner's call.
- **Notes:** Four separate fixes; file as separate issues. Split into several small PRs.
- **Drift code:** drift-io/src/pdf_import.rs:193-229 (no Annots in the file), 1318

#### O-17 Say when a font can't draw some characters
change to existing · small · mixed tier · medium confidence

- **From:** A CreaBIM tracker issue about CJK fonts raised the same question; not run.
- **Drift today:** On screen the interface font fills in. An embedded PDF font writes the missing box, outlined text leaves a space, and the PDF document title turns characters outside Latin into question marks.
- **Change:** Name the characters the drawing's font lacks, in the Inspector and at export, and write the PDF title as Unicode.
- **Why:** What you see and what prints don't differ silently, such as a pasted diameter or angle sign turning into a box.
- **Next step:** Fix the title first (the Unicode writer already exists), then the missing-character check with a warning at export.
- **Notes:** The bundled font covers Latin, Greek and Cyrillic but lacks some signs (by its table). Drift's own dimension mark is in it. Falling back per character is a larger, later step. Export is gated; the Inspector is auto. Take no fonts from the references.
- **Drift code:** drift-app/src/fonts.rs:70-85; drift-draft/src/font.rs:90-112; drift-draft/src/outline.rs:284-288; drift-io/src/pdf.rs:52-90, 277-285, 527-529

#### O-18 Start a new sheet on the last sheet's paper and title block
change to existing · small · auto tier · high confidence

- **From:** CreaBIM's US set starts sheets on ARCH D; read only in code.
- **Drift today:** Every new sheet is A3 landscape with the Modern block, whatever the drawing's units or the sheets already in it. Only the number follows on.
- **Change:** Copy paper, orientation, title block and colours from the last sheet; with no sheets yet, use a US size when the drawing is imperial.
- **Why:** A US set doesn't have to be reset to its paper one sheet at a time.
- **Next step:** Copy from the last sheet with a test; use ANSI B for the first imperial sheet until ARCH sizes exist.
- **Notes:** The first-sheet size is the owner's small choice; copying the last sheet is not in doubt.
- **Drift code:** drift-core/src/sheets.rs:538-553; drift-app/src/app/sheets_ui.rs:599-638

#### O-19 Say what Make block leaves out
change to existing · small · auto tier · high confidence · issue: #607

- **From:** Found while comparing with Lapin Parts and OCD families; no reference is the model.
- **Drift today:** Finishing a block edit says how many relations, dimensions and notes were left out. Making a block, or making one from a group, deletes them without a word.
- **Change:** Show the same count message when a block is made.
- **Why:** Nobody loses their dimensions without knowing.
- **Next step:** Count before and after in make_block and reuse the existing message, with a test.
- **Notes:** Worth doing whatever is decided about blocks keeping their sketch. By reading, not run. Make block says nothing at all today; #607 replaces only the Finish notice.
- **Drift code:** drift-edit/src/blocks.rs:334-394, 926-953; docs/guide/tutorials/07-blocks.md:152-154

#### O-20 Keep vertically mirrored DXF blocks as block copies
change to existing · small · gated tier · medium confidence

- **From:** Found while checking how each app reads placed blocks; no reference is the model.
- **Drift today:** An insert with a negative Y scale comes in as loose curves, because a Drift copy mirrors only across its own y axis. Uneven, arrayed and nested inserts are loose too.
- **Change:** Read a Y mirror as an X mirror turned half a turn, so it stays a copy.
- **Why:** Mirrored doors and fixtures stay blocks that can be swapped or edited together.
- **Next step:** Test an insert of scale 1, -1 against the curves it makes today.
- **Notes:** The result is correct today, only loose. Uneven scales stay loose curves. Check the text placed beside such a copy.
- **Drift code:** drift-io/src/dxf_import.rs:1866-1885; docs/archive/cad-interop-audit.md:163-164

#### O-21 Test sheets for overlapping text and off-page content
test or tooling · small · auto tier · high confidence

- **From:** OCD and CreaBIM have pure overlap checks for drawings; read only in code.
- **Drift today:** Tests check that the frame fits and that the Modern strip's text fits every paper. Nothing does the same for the ISO and ASME blocks or the revision table, or checks view titles against the title block on a composed sheet.
- **Change:** Extend the Modern test to every title block style with long values, then a composed-sheet test of frames and titles against the drawing area, with a list of allowed overlaps.
- **Why:** Layout mistakes in title blocks and view titles get caught before printing.
- **Next step:** Run the existing text-fits check over the ISO and ASME styles, together with the cell-fitting fix.
- **Notes:** The composed-sheet half can wait. Overlapping views are legitimate, so not a zero-overlap rule. No automatic moves and no warning panel.
- **Drift code:** drift-draft/src/sheet.rs:65, 168, 184-203, 840, 917-975; drift-app/src/output.rs (framed views, about 1025)

#### O-22 Keep readable fingerprints of exported SVG and DXF
test or tooling · small · auto tier · medium confidence

- **From:** CreaBIM keeps one line per view (hash plus mark counts) and a bless command; code only.
- **Drift today:** Export has targeted tests and no whole-output golden was found; order looks deterministic. Pages are composed in drift-app, and older .drift fixtures are already committed in drift-io.
- **Change:** For three to five committed drawings, keep rounded text summaries with counts by kind and layer, so a diff is readable. PDF later.
- **Why:** An optimisation can't quietly change an export.
- **Next step:** One drawing with a sheet, a hatch and a dimension, SVG only, as a drift-app test.
- **Notes:** Deliberate changes need re-approving. Text width may vary with the renderer, so round or leave it out. Not related to #535.
- **Drift code:** drift-io/tests (no golden); drift-io/tests/fixtures; drift-app/src/export_crop_tests.rs:264, 387; drift-app/src/agent/files.rs:375

### Sheets, annotation, blocks, import and export: needs decision

#### O-23 Hatch only the part of an area a sheet view shows (#345)
bug lead · small · gated tier · high confidence · issue: #345

- **From:** None of the three is a model (by code, OCD and Lapin also hatch without a view window); Drift already has the needed piece.
- **Drift today:** output.rs passes no window to drift_draft::hatch, so the whole area counts against HATCH_LIMIT and an over-limit hatch becomes a light tint. The canvas already passes its view.
- **Change:** Map the view's clip back to model space, pad it by the pen width and crop edge, and pass it as the window. Cropping still trims the result.
- **Why:** A view zoomed into part of a large hatched slab prints its hatch instead of a tint.
- **Next step:** Failing test with a big region and a small view, then pass the window; run the perf baselines.
- **Notes:** Adds the fix location to the issue. The limit itself does not change, so a view of the whole slab can still tint. Ready in code, but #345 is labelled `later`, so the owner must lift that first.
- **Drift code:** drift-app/src/output.rs:572; drift-draft/src/hatch.rs:66-95; drift-edit/src/fills.rs:3706

#### O-24 Add Reset label position for moved dimensions
change to existing · small · auto tier · high confidence · issue: #426

- **From:** Lapin offers Automatic position (a button or the A key) on a placed dimension; read only in code.
- **Drift today:** The Inspector button and the grip double-click reset extension lines. Placements are set but never cleared, so a moved number can't be put back. default_offset already gives a place for a dimension nobody placed, but it is worked out from the layout scale.
- **Change:** A Reset label position button beside Reset extension lines, for every picked dimension, that stores the automatic offset worked out once at the drawing scale.
- **Why:** A dimension dragged to a bad place can be put back without nudging it by eye.
- **Next step:** Owner: use the automatic place (recommended), and add it now or inside the #426 review?
- **Notes:** Just removing the placement would let the label depend on the layout scale, so store an offset. #426 says fix PRs come only after the owner signs off its review. Adding a clear function to drift-core also runs the heavy matrix.
- **Drift code:** drift-app/src/app/drafting_ui.rs:183-198; drift-app/src/app/view.rs:670-680; drift-app/src/annotations.rs:135, 589, 1730; drift-core/src/document/constraints.rs:240-262

#### O-25 Make neighbouring dimension numbers avoid each other
change to existing · medium · mixed tier · medium confidence · issue: #426

- **From:** Lapin treats fixed numbers as obstacles and moves only those that don't fit; read only in code.
- **Drift today:** settle_label looks only at its own line, so tight neighbours can overlap (from code, not rendered).
- **Change:** For collinear neighbours, move only numbers that don't fit: beside the segment, then in staggered rows with a leader. Numbers the user placed stay put.
- **Why:** Dense strings of small dimensions stay readable without hand work.
- **Next step:** Add the rule and a rendered example to the #426 review; build nothing before sign-off.
- **Notes:** Canvas, picking, print and export must share the same placement. Drift has no clear record yet that the user moved a number.
- **Drift code:** drift-app/src/annotations.rs:1660-1690, 1988

#### O-26 Let replacement dimension text include the live value
change to existing · small · mixed tier · high confidence · issue: #426

- **From:** CreaBIM's replacement text accepts <> for the measured value; read only in code.
- **Drift today:** Show instead text replaces the value completely and drops tolerance and alternate units. Prefix and suffix cover simple cases. No <> token was found.
- **Change:** A token such as <> in that text shows the live value, so a note like '<> clear' follows the geometry.
- **Why:** Typed wording around a size cannot go stale when the size changes.
- **Next step:** In the #426 review, decide how tolerance and alternate units behave with the token, and how existing text containing <> stays unchanged.
- **Notes:** An older Drift would print <> literally, which is a changed meaning for an existing field, so expect a format bump (gated) unless the token is stored as a new optional field the reader checks.
- **Drift code:** drift-app/src/annotations.rs:1288-1296; docs/file-format.md section 1 rule 4

#### O-27 Keep view numbers fixed when a neighbouring view goes
change to existing · medium · gated tier · high confidence

- **From:** OCD keeps manually set view numbers and gives the others the first free number; read only in code.
- **Drift today:** A view's number is its position on the sheet, for both the title ring and linked marks. Deleting an earlier view renumbers the later ones. Marks follow, but an issued print no longer agrees.
- **Change:** Store a number on the placed view: first free when placed, editable, unchanged when others are deleted or reordered.
- **Why:** References on issued drawings stay true.
- **Next step:** Owner decision, then check two edges: a lone view draws no ring though marks still read a number, and a view on several sheets uses the first.
- **Notes:** File format change. Could be raised under #426.
- **Drift code:** drift-draft/src/sheet.rs:98-136; drift-core/src/document/sheets.rs:383-394, 332-352

#### O-28 Offer one PDF per sheet when exporting a set
change to existing · small · mixed tier · medium confidence

- **From:** CreaBIM's sheet export offers one PDF or a PDF each, judged from a bundled screenshot.
- **Drift today:** The dialog ticks which sheets go into one PDF; a single sheet can also be exported from its menu.
- **Change:** A choice to write one file per ticked sheet, named by sheet number and name.
- **Why:** Saves exporting sheets one at a time when a set is sent as separate files.
- **Next step:** Decide the file naming and what happens when a name exists.
- **Notes:** Writing several files may touch gated export paths. Mixed tier: writing files is gated. Must not overwrite silently (#595).
- **Drift code:** drift-app/src/app/sheets_ui.rs:1117-1215

#### O-29 Subset PDF fonts and embed collection fonts
change to existing · medium · gated tier · high confidence · issue: #601

- **From:** OCD subsets fonts with the subsetter crate; read only in code.
- **Drift today:** Faces are written whole, and a font from a collection file is drawn as outlines. #601 covers unused faces and page compression.
- **Change:** Beyond #601: embed only used glyphs, and cut a face out of a collection so its text stays text.
- **Why:** Smaller PDFs, and selectable text in more fonts.
- **Next step:** After #601, decide on the dependency (default features off).
- **Notes:** #601 names subsetting as separate. Needs fixtures for variable and CFF fonts, respect for a font's no-subsetting bit, and scripts/notices.py. Dependency licences need a check.
- **Drift code:** drift-io/src/pdf.rs:429-460, 551-567; drift-draft/src/font.rs:119-124

#### O-30 Match pasted and library blocks by contents, not name
change to existing · small · auto tier · high confidence

- **From:** Drift's own DXF import compares contents and renames on a clash; Lapin and OCD lessons say definitions need identity beyond a name (code only).
- **Drift today:** Pasting a copy into another drawing, and placing a library block, use any block of the same name, even a different or edited one. The code and the guide say blocks are matched by name.
- **Change:** When contents differ, bring the block in under a numbered name, as DXF import does, or at least say so.
- **Why:** A paste can't silently swap the object for another.
- **Next step:** Owner: rename on a clash, or keep the drawing's own block as AutoCAD does and say so? For the library, is an edited library block meant to win?
- **Notes:** By reading, not run. Pasting several times must not make a new name each time when contents match. Two limits: a paste within one drawing must keep using the current definition, or editing a block between copy and paste makes a duplicate; and decide separately whether an edited library block wins when one is added.
- **Drift code:** drift-edit/src/clipboard.rs:5, 345-361; drift-edit/src/blocks.rs:1089-1114; drift-io/src/dxf_import.rs:4113-4135; docs/guide/reference/files.md:160-162

#### O-31 Make the block Definition list easy to swap from
change to existing · small · auto tier · high confidence · issue: #425

- **From:** OCD's Replace type offers types across families of the same category; Lapin's catalogue search covers one tab only (code; Lapin's palette seen running).
- **Drift today:** A copy's Definition list is every block in the drawing, flat and without search; a library size must be added first. Scale shows only with one copy picked.
- **Change:** Search and grouping in that list, with library types of the same family offered and added when chosen.
- **Why:** Trying another sofa or sink size takes one pick.
- **Next step:** Decide it inside the panel rework; the Blocks panel already has the search and families to reuse.
- **Notes:** Adds no library items. Library families already share a base point, so a swap keeps its place. Search and grouping alone could be ready; offering library types not yet in the drawing is a decision. Never show a size that a scaled copy no longer has.
- **Drift code:** drift-app/src/app/blocks_ui.rs:567-620, 655-708; drift-edit/src/blocks.rs:1008-1019

#### O-32 Keep every line when plain text is pasted
change to existing · small · auto tier · medium confidence

- **From:** Found while reading Drift; none of the three is a model.
- **Drift today:** Pasted plain text becomes sketch text of its first non-empty line only; the rest is dropped without a word. Sketch text itself can hold several lines. The comment states this as intended.
- **Change:** Paste all lines as one multi-line text, up to the existing length limit.
- **Why:** A pasted note or address comes in whole.
- **Next step:** Change the line pick to keep the text, with a test of two lines.
- **Notes:** The old choice predates or ignores multi-line text; the owner can veto. Trim blank lines at the ends only. The code takes the first line on purpose, so this needs one word from the owner.
- **Drift code:** drift-app/src/app/edit.rs:105-133; drift-core/src/texts.rs:111-117; docs/guide/reference/files.md:160-163

#### O-33 Tie a dimension to a block copy by copy and local point (#485)
new feature · medium · solver tier · medium confidence · issue: #485

- **From:** CreaBIM stores a host and a host-local point, and a missing host resolves to nothing; read only in code.
- **Drift today:** Dimension ends are entity ids; block snaps carry no entity, and neither model nor sheet dimensions can name a copy. Notes anchor only to a free spot, a point or a curve.
- **Change:** Adds to #485: store the copy plus a block-local spot, keep the snap kind or source curve so block edits don't leave it stale, and state what shows when the copy is gone.
- **Why:** Furniture and fixtures can be dimensioned and the dimension follows the copy.
- **Next step:** Owner chooses in #485; the sheet-only option still needs a new end type, since sheet dimensions also hold entity ids.
- **Notes:** Changes Constraint and the file format. Centroids have no identity in the reference either, so that part stays open. #607 point 2 says it bounds #485; settle the two together.
- **Drift code:** drift-core/src/drafting.rs:198-208; drift-core/src/sheet_annotations.rs:78-105; drift-edit/src/blocks.rs:117-121

### Sheets, annotation, blocks, import and export: later

#### O-34 Read old DXF and DWG text in its declared code page
bug lead · medium · gated tier · medium confidence · issue: #599

- **From:** OCD and Lapin decode by declared code page; CreaBIM maps every old file to one. Code only.
- **Drift today:** decode() tries UTF-8, then Latin with a few special bytes; the declared code page is never read. The AI link uses a plain lossy decode instead.
- **Change:** Beyond #599: fill in the full Windows 1252 range, use the declared page where a decoder exists, note it in the import report when not, and share one decoder with the AI link.
- **Why:** Bullets, trademarks and accents in older drawings come through.
- **Next step:** Windows 1252 range and the shared decoder first (the latter belongs to #599).
- **Notes:** The code page probe run on Drift was inconclusive. A dependency change also needs scripts/notices.py.
- **Drift code:** drift-io/src/dxf_import.rs:2054-2072; drift-app/src/agent/files.rs:225; docs/archive/cad-interop-audit.md:143, 354 (rated low for US)

#### O-35 Break dimension lines where notes cross them
change to existing · medium · mixed tier · medium confidence · issue: #426

- **From:** CreaBIM computes gaps where notes and tags cross a dimension line, opt-in per style and never stored; read only in code.
- **Drift today:** Labels with a background mask what is under them. No line-breaking around other notes was found.
- **Change:** Optionally leave a gap in a dimension line where note or callout text sits on it, worked out at draw time.
- **Why:** Notes over dimension lines stay legible.
- **Next step:** Render note and dimension overlaps first, to see which are already masked and in what order.
- **Notes:** May be mostly covered by masks.
- **Drift code:** drift-app/src/annotations.rs:1605-1626

#### O-36 Find and replace in notes and sketch text
new feature · medium · auto tier · medium confidence

- **From:** OCD has find and replace over notes. Code only.
- **Drift today:** Searches of the app, edit, core and draft crates found no find and replace, and FEATURES.md lists none.
- **Change:** Find and replace across sketch text, notes and sheet notes.
- **Why:** Wording fixes across a set.
- **Next step:** None until the owner opens new feature areas.
- **Notes:** Sheet scale bar, north arrow, legends and revision clouds are a separate parked entry.
- **Drift code:** FEATURES.md Annotation and Sheets sections

#### O-37 Cross-check DWG reading with files Drift didn't write
test or tooling · small · gated tier · medium confidence · issue: #289

- **From:** Lapin checks its reader against an independent one and keeps four known-content DWGs; code only.
- **Drift today:** DWG tests mostly write files with acadrust and read them back in six versions. The only committed DWG is a damaged crash case.
- **Change:** Commit a few of Drift's own DWG and DXF pairs saved by another program, with counts of curves, layers, texts and units asserted.
- **Why:** A fault shared by acadrust's reader and writer can't hide.
- **Next step:** Make one small pair that includes clockwise hatch arcs, for #289.
- **Notes:** Make our own files; no client drawings and no borrowed fixtures. Adds automated pairs beyond #289's manual comparison. #289 is labelled `later`. Include two cases Lapin flags: color-book colors and xref headers.
- **Drift code:** drift-io/src/dwg_import.rs:119-175; drift-io/tests/fixtures/dwg-287.dwg

### Sheets, annotation, blocks, import and export: parked

#### O-38 Settle a title block template format before any editor (#445)
new feature · large · gated tier · medium confidence · issue: #445

- **From:** Lapin, CreaBIM and OCD describe blocks as cells or artwork in paper mm with named fields; code only.
- **Drift today:** Built-in TitleBlock styles plus a per-file SVG logo.
- **Change:** Design input only: corner-anchored cells with field names, read-only built-ins you duplicate, checks on load with limits, unknown fields shown. Possible first build: map imported DXF, DWG or SVG artwork to fields.
- **Why:** Office title blocks could be reused without a drawn editor.
- **Next step:** Record the schema on #445 and keep it parked.
- **Notes:** Avoid repeating artwork per paper size (CreaBIM) and cells that don't fit their text (Lapin's own audit). #445 is labelled `later`.
- **Drift code:** drift-core/src/sheets.rs:121 onward (TitleBlock), 604

#### O-39 Consider more insulation hatch patterns
new feature · small · auto tier · high confidence

- **From:** Lapin ships 46 built-in patterns with a wide insulation group; code only.
- **Drift today:** Drift has batt and rigid insulation plus sections for ANSI, ISO, materials, finishes, site and decorative.
- **Change:** If wanted, draw Drift's own spray, mineral and reflective insulation patterns.
- **Why:** Details read more precisely.
- **Next step:** Wait until a drawing needs one; users can import .pat files.
- **Notes:** Leans against the no-growing-content rule. Copy none of the pattern files.
- **Drift code:** drift-draft/src/pattern.rs:340-345, 419-440

#### O-40 Sheet scale bar, north arrow, legend and revision clouds
new feature · several small · mixed tier · medium confidence

- **From:** Lapin has sheet scale bars, north arrows and legends; OCD has revision clouds (read in code only).
- **Drift today:** The scale bar and the north arrow are done (#805 W15), revision clouds (#805 W14), and legends (#805 W40).
- **Change:** Keep as a list.
- **Why:** Common on issued sheets.
- **Next step:** None now.
- **Notes:** Legends and schedules that read the model were non-goals until #805.
- **Drift code:** no match in the app, edit, core and draft crates

## 11. Reliability, speed, AI link and process

### Reliability, speed, AI link and process: ready

#### C-01 Stop reopening the drawing that just crashed Drift
bug lead · medium · mixed tier · medium confidence

- **From:** OCD counts early deaths with a start marker (it guards graphics start, not documents; read in code).
- **Drift today:** A plain start adopts the newest readable session, and opening a file takes over that file's own session. Only reading it is guarded, so a drawing that panics while it loads, solves or paints would crash each such start. The memory guard's exit code 86 leads to the same re-adoption.
- **Change:** Write a 'restoring' marker naming the session with a death count, clear it after a few frames, and after repeated early deaths offer that session in the existing left-behind window instead of adopting it, for both ways in.
- **Why:** One bad drawing cannot lock someone out, and their work is still kept.
- **Next step:** Failing test: a session that panics after loading, started three times, must be offered and not adopted; repeat with the same file named on the command line.
- **Notes:** Read in code, not reproduced. Never delete the skipped session; mind the branch that removes clean ones, and several windows starting at once. The left-behind window says 'unsaved changes', which would be wrong for a clean skipped session. The .bak is tried only when the session file itself will not parse; using it for rejected drawings too is low value.
- **Drift code:** crates/drift-app/src/app/session.rs:178-265; app/document.rs:383-421; lib.rs:1020-1034; drift-platform/src/memory.rs:68-92

#### C-02 Autosave the last edit even when nothing repaints
bug lead · small · auto tier · high confidence

- **From:** Lapin journals each edit as it happens (read in code).
- **Drift today:** Autosave has a 10 s interval, and eframe checks it only at the end of a painted frame. Drift schedules no repaint for it, so an edit made inside the interval waits for the next repaint or a normal quit.
- **Change:** While the session is behind, ask for a repaint just past the remaining interval; ask for none once it is saved or held.
- **Why:** Leaving Drift idle after an edit no longer leaves that edit unsaved through a crash or power cut.
- **Next step:** Kittest: a delayed repaint is pending after an edit, and none after the save.
- **Notes:** eframe saves when more than 10 s have passed since its own last save, so a repaint at exactly 10 s can miss; keep Drift's own last-save time. Loss also needs a crash or power cut while idle. Keeps idle CPU near zero.
- **Drift code:** crates/drift-app/src/lib.rs:1076-1112,1507; app/session.rs:272-303; eframe 0.36.2 native/wgpu_integration.rs:875, epi_integration.rs:391-401 (read)

#### C-03 Fix the order of near-equal directions where areas meet
bug lead · small · auto tier · medium confidence

- **From:** OCD orders straight edges with exact orientation tests (read in code); Drift's defect was found beside it.
- **Drift today:** Edges leaving a vertex are sorted by atan2 with a tolerance tie-break on curvature. Directions at +pi and -pi compare as a full turn apart, and 'same angle' is not transitive.
- **Change:** Sort by angle, group near-equal neighbours across the seam, then order each group by curvature.
- **Why:** A tangent line and arc leaving to the left could otherwise give a missing or wrong fill area.
- **Next step:** Write both tests first (the seam with three or more edges; three near-tangent edges) and confirm they fail.
- **Notes:** Found by reading, not run. Exact predicates only handle straight edges, so they are optional. PR needs the perf baselines (fills) and a before/after comparison. Write the failing tests first.
- **Drift code:** crates/drift-geom/src/regions.rs:80-93,1003-1024

#### C-04 Make the last three egui color pickers one undo step
bug lead · small · auto tier · high confidence · issue: none (the opposite fault of #604)

- **From:** Lapin's audit found a color picker sending a command per mouse move in about 36 places (read).
- **Drift today:** Drift's own picker applies once, on release. Three places still use egui's picker: the options bar's stroke/fill swatch, an annotation's own color and a hatch background. Each commits on every changed frame and History does not merge commits. The options bar also commits once per fill when several fills are picked.
- **Change:** Use Drift's picker in those three places, or hold the value until release, and commit one step for all picked fills.
- **Why:** Choosing a color should be one Ctrl+Z, and not push older steps out of the history.
- **Next step:** UI tests: drag inside the options bar's color popup and check the undo depth rises by one; pick two fills, change the color, and check the same.
- **Notes:** Traced in code, not run. On the Fill tool's own bar the hatch background only sets the tool's preference, so it makes no undo step there.
- **Drift code:** crates/drift-app/src/app/context_ui.rs:139-158,344-353,411-419; app/drafting_ui.rs:637-692; app/fill_ui.rs:252-264,397-414; drift-edit/src/editor/layers.rs:485-492,658-667; drift-edit/src/fills.rs:3290-3297; colour/picker.rs:11-14

#### C-05 Cancel an AI call the assistant has given up on
bug lead · medium · gated tier · high confidence

- **From:** CreaBIM and OCD give each call a pending/started/cancelled state (read in code).
- **Drift today:** The assistant's side times out after 120 s. A call held while the user is mid-tool can still run afterwards.
- **Change:** A per-call state, checked when the job is taken; the server cancels a call before the client's timeout and answers 'never started'.
- **Why:** An edit cannot appear twice.
- **Next step:** Link test: queue a call during an open tool, time it out, finish the tool, expect no change.
- **Notes:** Traced, not run. 'Never started' must be an ordinary is_error result or the router drops the link. If it had started, say the outcome is unknown.
- **Drift code:** crates/drift-app/src/agent/link.rs

#### C-06 Undo the whole AI call when it panics half way
bug lead · small · gated tier · high confidence · issue: none; extends #441, beside #596

- **From:** Found while comparing Drift with the references' guards (code-traced).
- **Drift today:** A caught panic rolls back only the open transaction. Steps already committed earlier in that batch or script stay, yet the reply says the drawing is as it was.
- **Change:** Note history.recorded() before the call and discard the steps recorded since when a panic is caught, as the app's own guard already does.
- **Why:** The all-or-nothing promise holds even when Drift has a bug.
- **Next step:** Failing test: batch of add_geometry then an injected panic gives an empty drawing and the same undo depth.
- **Notes:** Needs another bug to trigger, so medium value. Also make the bad-parameter tests assert that every error leaves the drawing unchanged.
- **Drift code:** crates/drift-app/src/agent/mod.rs:182-206,291-320; app/guard.rs:104-125; agent/hunt_tests.rs:100-115

#### C-08 Tell the user why Drift could not start
change to existing · small · auto tier · high confidence

- **From:** CreaBIM logs the start error and OS and shows a native message with the cause and the log path (read in code).
- **Drift today:** The release build has no console. main returns run_native's error without logging it or showing anything. The crash hook covers panics only, and its note appears at the next start that works. No message dialog exists in the code.
- **Change:** Log the error, then show a native message with a plain cause, the raw error and the log folder. An environment variable turns the message off for tests.
- **Why:** Someone whose graphics driver or window fails sees a reason instead of nothing happening.
- **Next step:** Put a tested text builder and the rfd message helper in drift-platform (rfd 0.17 is already there, so no Cargo change) and match the result in main.rs.
- **Notes:** A start-up panic is a separate case. On Linux the message may not show, so log first. No Drift user has reported a failed start.
- **Drift code:** apps/native/src/main.rs:2,23,62; crates/drift-platform/Cargo.toml:13; crates/drift-app/src/lib.rs:1028

#### C-09 Save unsaved work when a panic escapes the guards
change to existing · medium · mixed tier · high confidence · issue: none (continues closed #440)

- **From:** OCD catches around its whole UI call, flushes a snapshot, then lets the crash continue (read in code).
- **Drift today:** Tools, edits, commands, imports and AI calls run inside crash::catch. A panic elsewhere in DriftApp::ui (panels, canvas shapes, area settling) ends the process with no flush; the loss is about one autosave interval.
- **Change:** Catch in ui on native builds, roll back any open edit, check for non-finite values, write a separate rescue file, then resume the panic. At the next start, offer the rescue file.
- **Why:** A crash in a panel stops costing the last edits.
- **Next step:** Write a test with an injected panic outside the guards that expects a rescue file. The rescue path must skip settle_areas (which may be what panicked) and be caught itself.
- **Notes:** Use std catch_unwind for the outer catch, not crash::catch: inside crash::catch the hook logs 'caught and carried on' and leaves no note for the next start. logic() and save() run outside ui, and GPU submission runs after it, so they are not covered. web-release aborts on panic. Do not write over the normal session file. The tier follows the files touched.
- **Drift code:** crates/drift-app/src/app/guard.rs:72-112; lib.rs:1076-1084,1271; drift-platform/src/crash.rs:11-33,107-119

#### C-10 Measure autosave on big drawings, then drop the re-parse
change to existing · small · auto tier · medium confidence

- **From:** Lapin moved its recovery write off the main thread after measuring it (its own document, read).
- **Drift today:** Slot::write turns the drawing into text, parses that into a JSON value, serialises it again, then writes atomically with a backup, all on the UI thread.
- **Change:** Put the drawing's text straight into the session file instead of parsing it back. Consider a worker thread only if it still stalls.
- **Why:** Fewer hitches every ten seconds while working on a big drawing.
- **Next step:** Add one autosave timing to the ignored big-drawing baselines.
- **Notes:** The stall is unmeasured. Keep the read path accepting today's files.
- **Drift code:** crates/drift-app/src/app/session.rs:272-303; lib.rs:1131-1135

#### C-11 Tie live AI edits to the drawing the assistant looked at
change to existing · medium · gated tier · high confidence

- **From:** CreaBIM sends a document id and revision with each live edit and refuses stale ones (read in code).
- **Drift today:** The link carries no drawing identity. drawing_info's drift_window is the title from connect time. If the user opens another file in that window, ids mean other things and edits go ahead.
- **Change:** An opaque drawing token, renewed when the drawing is replaced and checked when the job runs; writes are refused until the assistant inspects again. No strict revision check for ordinary adds.
- **Why:** An assistant cannot edit the wrong drawing by accident.
- **Next step:** Decide the refusal wording and which read calls count as inspecting.
- **Notes:** Traced, not run. Router already refuses after a lost window; this covers a changed drawing in the same window.
- **Drift code:** crates/drift-app/src/app/link_ui.rs:76-100; agent/link.rs; apps/mcp/src/router.rs:92,153

#### C-12 Complete the AI schemas before closing them
change to existing · medium · gated tier · high confidence · issue: #602 (adds schema completeness)

- **From:** CreaBIM refuses unknown fields, Lapin checks generated calls before running, and OCD gives a field path and hint (read in code).
- **Drift today:** Tool schemas do not set additionalProperties, and arguments are read key by key.
- **Change:** #602 already covers batch arguments, the script engine's own calls, documented examples and additionalProperties: false. This adds one thing: first complete the schemas for fields described only in prose.
- **Why:** A stricter check must not break calls that work today.
- **Next step:** List the fields described only in prose and add them to the schemas before turning the check on.
- **Notes:** {x,y} coordinates and bare ids are value forms, not extra keys.
- **Drift code:** crates/drift-app/src/agent/schema.rs (object()); no additionalProperties in agent/; agent/mod.rs:401-412

#### C-13 Tell the assistant which curves belong to walls and offsets
change to existing · medium · gated tier · medium confidence · issue: #589 (same one query); #314 stays on hold behind #313

- **From:** CreaBIM tests that a live wall equals one drawn by the tool; Lapin's audit shows generic setters bypassing UI checks (read).
- **Drift today:** list_entities has no owner field. agent/edit.rs's move_point, shift and delete do no wall check of their own. FEATURES.md lists walls, openings and live offsets as Drift features.
- **Change:** An owner field (wall centre, wall face, opening, offset, with its record id), and agent move or delete of generated curves refused or sent to the owner.
- **Why:** An assistant stops editing curves that will be remade under it.
- **Next step:** Test what agent delete and move_point do to a wall face today, then add the field.
- **Notes:** What happens to walls today was not run. The refusal rule should wait for #589's query; the owner field can come first.
- **Drift code:** crates/drift-app/src/agent/inspect.rs:10-60,285-372; agent/edit.rs:34-60,393-415; drift-edit/src/walls.rs:250-290

#### C-14 Return a picture from a checked script
change to existing · small · gated tier · high confidence

- **From:** Found while comparing Drift's AI link with the others (read in code).
- **Drift today:** run_script skips the picture when check is set.
- **Change:** Let a checked script also return a picture, made before the discard.
- **Why:** Dry runs can be looked at before they are applied.
- **Next step:** One PR with a test for check plus render.
- **Drift code:** crates/drift-app/src/agent/script/mod.rs:93,150-166

#### C-15 Log where a slow frame's time went
new feature · medium · auto tier · high confidence · issue: #253, #373 (adds the tool they need; no open issue for it); #370 only for a re-measure

- **From:** CreaBIM writes one line for a slow frame with each step's time (its log was seen working and named its slow first frame; code read); OCD has a similar timer, off by default.
- **Drift today:** Timing exists only in tests, benches, the soak run, imports and saves. drift.log has no frame timings and no time from start to first frame. #253 and #373 each ask for the cost to be split by hand.
- **Change:** A small nested timer. A frame over about 50 ms writes one rate-limited line with step names and times, longest first, and the start writes one line with the time to the first frame. Never drawing contents.
- **Why:** Slowness in real use points at its cause instead of needing a guided profiling run.
- **Next step:** First PR in drift-app only, where web-time already is: start, tool call, areas, fills, items and frame build. Give the paint callback its own span.
- **Notes:** Later spans below drift-app need a clock passed in or a Cargo change (gated); spans in drag.rs or solve.rs are solver tier. Background threads are not covered. Not a wall-clock assert.
- **Drift code:** crates/drift-app/src/app/import_ui.rs:505, app/document.rs:873, lib.rs:1019; drift-app/Cargo.toml:24; drift-platform/src/log_file.rs:1-12

#### C-16 Test work counts: idle rebuilds nothing, small drags stay small
test or tooling · medium · auto tier · high confidence · issue: none; complements #285

- **From:** OCD counts candidates visited and rows rebuilt in normal tests (read in code).
- **Drift today:** The pattern exists for a few caches (uncrossed_found, regions_found, remade). No counter covers curves visited in frame building, frame instances, vertices_on candidates, or repaints asked for while idle.
- **Change:** Add those counters and tests: an idle frame rebuilds nothing and asks for no repaint, and a one-curve drag does bounded work at 1,000 and 10,000 curves.
- **Why:** Speed regressions fail on every PR without clocks in normal tests.
- **Next step:** Start with ItemsCache::prepare: a 'visited' counter and one idle test.
- **Notes:** Counters catch growth and needless rebuilds, not #285's cost per entity. The millisecond lines stay in the ignored baselines.
- **Drift code:** crates/drift-edit/src/fill_tests.rs:2655-2777, frame_items.rs:60-143, editor/mod.rs:201-205

#### C-17 One switch that checks every incremental path against a rebuild
test or tooling · medium · mixed tier · high confidence

- **From:** OCD has a debug switch that compares each partial regeneration with a full one (read in code); Lapin has a tuning that turns every cache off.
- **Drift today:** DRIFT_CHECK_REGIONS already compares the kept analysis and the found areas with fresh ones. The index, walls, openings and offsets are checked only inside their own tests, and no workflow sets the switch.
- **Change:** Widen it to one DRIFT_CHECK_CACHES covering index, walls, openings, offsets, fills and analysis, and turn it on in the soak run and a nightly job.
- **Why:** A stale cache is caught in long random use instead of in someone's drawing.
- **Next step:** Add the scene-index check (the big_moves test already has the comparison) to check_caches and run the soak with it once.
- **Notes:** Any edit to editor/solve.rs is solver tier; regions.rs is heavy only. Workflow changes are gated.
- **Drift code:** crates/drift-edit/src/editor/regions.rs:92-116,358-362; editor/tests.rs:2065-2110; walls_props.rs:275-300

#### C-18 Property test: undo through every state, then redo to the end
test or tooling · small · auto tier · high confidence

- **From:** OCD runs a long random command sequence, checks every state on the way back and again on redo, and asserts enough applied (read in code).
- **Drift today:** Walls and openings tests undo everything and compare with the start. The areas test compares two drawings while undoing. The AI hunt calls undo once unchecked. None keeps each intermediate state, redoes to the end, or mixes tool families.
- **Change:** One seeded test over AI calls or the Editor that keeps a copy per step, undoes through all, redoes through all, and asserts a minimum number of applied steps.
- **Why:** Undo is what people trust when something looks wrong.
- **Next step:** Start with add, move, fillet, trim, offset, block, fill and delete, a few fixed seeds in CI and more in an ignored run.
- **Notes:** Stay under History's step and byte limits. Use same_sketch where a field is not undone by design. Gated if it lives in drift-app/src/agent.
- **Drift code:** crates/drift-edit/src/walls_props.rs:248-296, openings_props.rs:282-286, areas_props.rs:166-172; drift-app/src/agent/hunt_tests.rs:112; drift-core/src/document/journal.rs:1126

#### C-19 Start-up test with a saved zoom and window size
test or tooling · small · auto tier · high confidence

- **From:** CreaBIM had, and has since fixed, a crash at a saved interface scale caused by a 3D texture limit (its issues).
- **Drift today:** eframe is built with persistence, and egui saves its zoom factor with its options. Ctrl+plus, Ctrl+minus and Ctrl+0 zoom are on by default in egui; Drift neither sets nor limits them and does not turn off saving. Tests set pixels per point only.
- **Change:** One test that starts with a saved zoom factor and size and checks the frame lays out.
- **Why:** The 4K and small-window cases are checked the way they arise in use.
- **Next step:** Add it beside ui_tests/fresh.rs, and decide whether the layout sweep also runs at 125 percent.
- **Notes:** CreaBIM's own cause cannot happen in Drift. egui allows a zoom from 0.1 to 10, so a very large saved value is worth one case.
- **Drift code:** Cargo.toml:29; no zoom_factor, zoom_with_keyboard or persist_egui_memory in crates or apps; ui_tests/fresh.rs:12-19; egui 0.36.2 memory/mod.rs:28-32,226-253 (read)

#### C-20 Run the hostile-input tests longer, nightly
test or tooling · small · gated tier · high confidence · issue: #441 (follow-up; its test families already landed)

- **From:** OCD has long hostile-input targets with time and memory limits, but no workflow runs them (read in code).
- **Drift today:** PROPTEST_CASES and DRIFT_HUNT_CAP exist for longer runs (48 cases by default). No workflow sets either.
- **Change:** A nightly job with higher counts that uploads any proptest-regressions file.
- **Why:** Rare crash inputs get found overnight instead of in an imported file.
- **Next step:** Add the job to an existing scheduled workflow with a modest case count.
- **Notes:** Saving failing bytes adds little: proptest already does it.
- **Drift code:** crates/drift-io/tests/import_robustness.rs:808-810, open_robustness.rs:470, clip_robustness.rs:205; drift-edit/tests/hostile_inputs.rs:514; agent/hunt_tests.rs:368; no match in .github

#### C-21 Report 'known failure' tests that start passing
test or tooling · small · mixed tier · high confidence · issue: #344 (its ignored pins); #362 is closed as not planned; near #535

- **From:** OCD lists known-red tests that may only shrink; a listed test that passes turns the build red (read in code).
- **Drift today:** heavy.py already does this for the drag matrix. The nightly Pins step only reports '#280' pins in seeds.rs, and none are left. The 11 tests marked 'known failure: #344' in ways_round.rs, and one marked #362, are run by nothing.
- **Change:** Point the Pins step at the #344 pins and list those that now pass. Reword the #362 ignore reason, since the owner closed it as not planned.
- **Why:** A fixed solver fault gets its test switched back on instead of forgotten.
- **Next step:** Change the Pins step to run drag_props::ways_round as well and count by '#[ignore = "known failure'; report, do not fail.
- **Notes:** The workflow change is gated; the ignore reason in drag_props is solver tier, so it waits for a PR that is there anyway. slow_drag_is_smooth draws random cases and is not in heavy.py's list, so a pass is not proof. #344 is labelled `later`; this only reports pins that start passing.
- **Drift code:** .github/workflows/solver-bar.yml:84-106; crates/drift-edit/src/drag_props/ways_round.rs:4,111-375; drag_props/smooth.rs:309-313; scripts/solver-bar/heavy.py:4-11,180; issue 362's last comment

#### C-22 Install and start the packaged app before publishing
test or tooling · medium · gated tier · medium confidence

- **From:** Lapin installs its installer in a local Windows VM and drives the app (read in its script).
- **Drift today:** Package builds, checksums and signs. Nothing installs or starts the result.
- **Change:** After Package, install silently, check Drift.exe and drift-mcp.exe, start with a separate profile and confirm the 'started' log line and no crash note; mount the dmg on macOS.
- **Why:** A broken installer is found before it is offered as an update.
- **Next step:** Try DRIFT_SOAK with a short run on a hosted runner, as a non-blocking job.
- **Notes:** A real window on a hosted runner is unproven. Set LOCALAPPDATA or HOME: the sessions folder does not change under DRIFT_SOAK, although restoring is skipped.
- **Drift code:** .github/workflows/package.yml:24-62; apps/native/src/main.rs:54-59; crates/drift-app/src/soak.rs:1-12

#### C-23 Name the commit in About and link the source tag
process · medium · gated tier · high confidence

- **From:** Found while comparing how the projects name their builds.
- **Drift today:** Nothing in the app names the commit, though matching version tags exist.
- **Change:** Put the commit in About and link the source tag.
- **Why:** Anyone can trace a download to the code that made it.
- **Next step:** One PR.
- **Notes:** The release repository's automatic source zip is not Drift's source; a plain link beside the downloads is enough.
- **Drift code:** drift-platform/src/lib.rs

#### C-24 List the sources of the color tables in the notices
process · small · gated tier · medium confidence

- **From:** OCD's data-licences file separates code, facts, fonts and trademarks (read).
- **Drift today:** The notices cover crates and fonts; the built-in color groups are not listed.
- **Change:** A short hand-written list of data sources.
- **Why:** Shipped data has a stated source.
- **Next step:** Add the list to what notices.py writes.
- **Notes:** A checked register is more than Drift's few assets need.
- **Drift code:** crates/drift-app/src/colour/groups.rs; scripts/notices.py

#### C-25 Correct the FEATURES.md, guide and PLAN.md lines that are wrong
process · small · mixed tier · high confidence

- **From:** Found by comparing Drift's docs with its code.
- **Drift today:** FEATURES.md says a product checker fails PRs that skip it; none exists in scripts or .github. PLAN.md says CI tracks bundle size, while the Web build job is switched off. Some FEATURES lines are marked unverified.
- **Change:** Say the FEATURES.md rule is for the author and reviewer. Correct: Drift script does have words for blocks (#456 is closed); the guide says library blocks are drawn to real clearances, but none are drawn; PLAN.md says CI tracks bundle size, while the web build job is off.
- **Why:** People plan from these files, so a false line costs work.
- **Next step:** One docs PR with those lines only.
- **Notes:** A path check proves the file exists, not the feature. Avoid source-text matching as proof of behaviour. Writing an actual checker is a separate decision.
- **Drift code:** FEATURES.md:3-5; scripts/ and .github (no checker); PLAN.md 3.4; .github/workflows/ci.yml (web job 'if: false')

#### C-26 One audit pass for rules written more than once
process · small · no tier · medium confidence · issue: none; #426, #589 and #534 are cases

- **From:** Lapin's second audit grouped bugs by cause and tabled each duplicated rule (text width six ways, over 60 number parsers), then pinned numbers before merging (its notes, read).
- **Drift today:** No such table exists in docs/. One known case: lengths, areas and angles are rounded by fixed formatting while readouts and fractions use round(), so equal sizes can print differently.
- **Change:** A read-only pass: text measure, length formatting across canvas, PDF and DXF, tolerances, and rules checked only in UI code but not for AI calls; output is a table and issues.
- **Why:** Two copies of a rule are how the same size prints two ways.
- **Next step:** One session that only writes the table and files issues; include hard-coded drafting values that would be settings.
- **Notes:** Three functions are called text_width, but dxf_import.rs:584 is test code and quick_bar.rs:124 measures interface text, so they are not duplicates. Pin results with tests before merging two rules. Coded values become defaults with the same output. Make one part its own list: rules that only the window checks, which the AI link skips (agent move_point and delete on wall faces is one lead). Output is a table and issues, no code.
- **Drift code:** drift-draft/src/page.rs:914 (text measure)

#### C-27 Re-measure #370 before any more work on it
process · small · no tier · high confidence · issue: #370, #183

- **From:** Found while checking Drift's open speed issues against its code.
- **Drift today:** PR #584 merged on 2026-12-01: a crossed fill moved with everything around it is moved along, not found again. #370 is still open with its old numbers and no comment, and #183's title still describes a sweep that is gone.
- **Change:** Measure #370's case on the 70.7k drawing, then close it or write what is left; correct #183's title and text.
- **Why:** A stale issue costs whoever picks it up.
- **Next step:** Measure #370's case again at its size and comment on both issues.
- **Drift code:** crates/drift-edit/src/fills.rs:2634-2676; drift-geom/src/regions.rs:550-590; PR 584; issues 370 and 183

### Reliability, speed, AI link and process: needs decision

#### C-28 Stop AI undo at steps the assistant did not make
change to existing · small · gated tier · high confidence

- **From:** CreaBIM guards with a revision check; its undo can also remove user edits (read in code).
- **Drift today:** undo with steps:N takes back whatever is newest, the user's own steps included. The reply lists the labels, and redo works.
- **Change:** Mark steps the assistant made and stop at the first that is not one, unless told otherwise. The same for redo.
- **Why:** The user's own newer work is not undone by surprise.
- **Next step:** Owner decides: refuse, or ask for an explicit flag.
- **Notes:** Use a flag on the history entry (drift-core, so the heavy matrix runs) rather than the 'Assistant:' label text.
- **Drift code:** crates/drift-app/src/agent/mod.rs:415-436; agent/script/mod.rs:135

#### C-29 Say what an AI call changed beyond what it made
change to existing · medium · gated tier · high confidence

- **From:** OCD returns a receipt derived from the actual change, and Lapin has a changeset (read in code).
- **Drift today:** Replies give freedom, conflicts, notices and some ids; delete reports the number of ids asked for. The window picks only new curves, so moves and side-effect deletions are not listed or marked.
- **Change:** Counts of created, moved, changed and deleted with short id lists and the largest movement, taken from the call's undo step. Optionally pick changed curves as well.
- **Why:** The assistant and the user can see an edit that moved something it should not have.
- **Next step:** Decide the reply's shape and size limit, and add a read accessor on Transaction in drift-core.
- **Notes:** Report moves only above a tolerance. No preview gate or mass-delete threshold. drift-core change runs the heavy matrix. Receipt yes or no is the owner's call.
- **Drift code:** crates/drift-app/src/app/link_ui.rs:111-125; agent/edit.rs:393-415; agent/mod.rs:438-446

#### C-30 Try another graphics backend after a start dies
new feature · medium · mixed tier · medium confidence

- **From:** OCD writes a marker before the first GPU call, steps down a fixed list of backends after repeated early deaths, and later retries the normal one (read in code).
- **Drift today:** Windows tries DX12 then GLES, and WGPU_BACKEND=gl forces GLES by hand. A backend that errors cleanly falls through. Nothing remembers a driver that kills the process, so the next start picks the same one.
- **Change:** Keep a start marker and a small pure function that picks the next backend after repeated early deaths, and say when a fallback is in use.
- **Why:** A bad driver no longer locks someone out of Drift until they learn about an environment variable.
- **Next step:** Owner decides whether to build it. Do the start message first, then see whether a driver death ever shows in a log.
- **Notes:** Only recovery after a killed process is missing. A Vulkan or software step may need Cargo changes (gated).
- **Drift code:** crates/drift-app/Cargo.toml:41-52; apps/native/src/main.rs:35-52

#### C-31 Correct the public text that says the repository is private
process · small · auto tier · high confidence

- **From:** Found while comparing the three projects' public text with Drift's.
- **Drift today:** The repository is public. README, CONTRIBUTING and links.rs still say it is private.
- **Change:** Say what is true in those places.
- **Why:** The text must be true.
- **Next step:** Owner approves the wording.
- **Drift code:** README.md; CONTRIBUTING.md; crates/drift-app/src/links.rs

#### C-32 Publish known limits from labelled issues, not by hand
process · small · auto tier · medium confidence · issue: #427 would be listed as a look limit only

- **From:** CreaBIM's sized known-gaps file with a Checked mark (read); it drifted and needed a recount.
- **Drift today:** FEATURES.md has a 'Not features' section and issues are public. No limits page was found in the guide, README or site.
- **Change:** If wanted, a generated 'Known limits' page from a labelled set of open issues.
- **Why:** People can see what is not there yet without asking.
- **Next step:** Owner decides whether a limits page is wanted before the first release.
- **Notes:** No antialiasing work.
- **Drift code:** FEATURES.md; docs/guide; website/src/pages

#### C-33 Record speed changes as cause, before, after, guarding test
process · small · gated tier · medium confidence · issue: none; #187 and #538 are the solver side

- **From:** CreaBIM's performance notes (read) and Lapin's experiments behind switches with a written verdict (read).
- **Drift today:** CLAUDE.md asks for baseline numbers in the PR body for drag, solver, index and fills. The solver bar has an ablation ledger.
- **Change:** A four-line template for perf PR bodies: cause, measured before, measured after, and the test or counter that holds it. State rejected ideas and their numbers.
- **Why:** The next session sees what was tried and does not redo it.
- **Next step:** Add the template to CLAUDE.md or the PR template.
- **Notes:** Figures in the other projects are their own and were not reproduced.
- **Drift code:** CLAUDE.md (Rules learned); scripts/solver-bar/ablate.py:1-25

### Reliability, speed, AI link and process: later

#### C-34 Find out what Drift does when the GPU device is lost
bug lead · medium · auto tier · low confidence

- **From:** OCD routes device loss, out-of-memory and internal GPU errors to a flag instead of a panic (read in code); CreaBIM 1.2.1 panicked twice when our own script forced an oversized window during start-up (seen running; our script's doing).
- **Drift today:** Neither Drift nor eframe or egui-wgpu 0.36.2 sets a device-lost or uncaptured-error callback, and Drift uses eframe's default setup. egui-wgpu recreates a lost surface, asks for an 8192 px texture limit, and does not limit the surface to it. Whether Drift fails on device loss or an oversized window is unproven.
- **Change:** Only if reproduced: log, flag and flush from those callbacks, and keep the window within what the device can hold.
- **Why:** A driver reset or an odd window size would not end a session without a saved drawing.
- **Next step:** Reproduce both in an isolated soak instance (device loss, and a window over 8192 px on one side) before any code.
- **Notes:** CreaBIM's panic came from a test script making a 32,728 px surface; same egui-wgpu and wgpu versions as Drift, not shown in Drift. A window spanning several 4K screens is the realistic way past 8192 px.
- **Drift code:** no set_device_lost or on_uncaptured_error in crates or apps; crates/drift-app/src/soak.rs:1-12; egui-wgpu 0.36.2 setup.rs:266-273, lib.rs:391-402, winit.rs:96-120

#### C-35 Recompute areas per connected group
change to existing · large · auto tier · medium confidence · issue: #183, #253 (adds: measure group size first, and an equality check; asks for #183's text to be corrected)

- **From:** Lapin keeps built results keyed by what each one read and proves them equal to a full build (read in code and its notes).
- **Drift today:** A cache miss traces the whole drawing; the last three whole inputs are remembered. split() already pairs curves through a box index, so #183's text about an x-only sweep is out of date.
- **Change:** Keep traced loops per connected group and redo only the hole hosting across the drawing.
- **Why:** The area pass after an edit on a big plan gets cheaper.
- **Next step:** Measure group sizes on real floor plans first: if walls, grids and borders join into one group, this saves little.
- **Notes:** Lapin's gain was on undo and redo only, nothing on new edits. Include the snap tolerance in the key. #183 is labelled `later`.
- **Drift code:** crates/drift-geom/src/regions.rs:550-590,906-1150; drift-edit/src/editor/regions.rs:451

#### C-36 Skip rebuilding the frame when nothing on the canvas changed
change to existing · medium · auto tier · medium confidence · issue: #253 (its 45-60 ms for lit items is not yet split)

- **From:** OCD keeps baked drawing chunks keyed on the exact view (read in code).
- **Drift today:** Every paint builds the whole canvas frame on the CPU and rewrites the instance buffers, even for a hover over a panel.
- **Change:** Reuse the last frame and skip the upload when items, fills, images, groups, camera, viewport and palette are all unchanged.
- **Why:** Less CPU while hovering and typing in panels on big drawings.
- **Next step:** Use the slow-frame log to see what share of a frame this is before building it.
- **Notes:** Does not help pan, zoom or drag. A 'moving on top' layer changes draw order, so it is a separate step. Not antialiasing work.
- **Drift code:** crates/drift-app/src/canvas.rs:56-113; drift-render/src/renderer.rs:571-586

#### C-37 Postpone code signing and package channels
process · medium · gated tier · medium confidence

- **From:** All three projects' packaging notes, and the programmes' own pages (read).
- **Drift today:** Windows and macOS builds are not code-signed. No Linux package or store entry.
- **Change:** Later: winget first; look at signing programmes then.
- **Why:** Fewer first-install warnings.
- **Next step:** None now.
- **Notes:** Any signing must happen before the checksums.
- **Drift code:** docs/releasing.md ('Code signing (not set up)'); .github/workflows/package.yml

### Reliability, speed, AI link and process: parked

#### C-38 Keep three small speed ideas until a profile asks for them
change to existing · small · mixed tier · medium confidence · issue: #183 (vertices_on only)

- **From:** OCD's grid index, Lapin's cell walk along diagonals and CreaBIM's background-build rules (read in code).
- **Drift today:** vertices_on reads the smaller of an x or y strip of vertices. Any click or key while areas are still being found waits for the worker thread, on purpose, so fills land in the right undo step. Picking an area box-tests each region.
- **Change:** Possible: a 2D index of vertices; RegionIndex for area picks; a different rule for waiting on the worker.
- **Why:** None is a known hot spot, so each needs a measured case first.
- **Next step:** None until the slow-frame log names one of them.
- **Notes:** Changing when fills follow is risky and not recommended. Keep results bit-identical if vertices_on changes.
- **Drift code:** crates/drift-geom/src/regions.rs:787-850; drift-app/src/lib.rs:1281-1298; drift-edit/src/editor/solve.rs:915-1016

