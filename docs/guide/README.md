# Drift user guide

Drift is a tool for precision drawing in any discipline. You draw lines, arcs and curves, then
hold them in shape with relations (horizontal, tangent, equal…) and dimensions, as in a
SolidWorks sketch. Change a dimension and the drawing follows. The same drawing then goes onto
sheets with a title block and out as PDF, SVG or DXF.

It runs on Windows and macOS, and in a browser.

This guide is for **0.1.0-beta.2.0.9**. It is written for architects, designers and engineers
who already know a CAD or drawing program (Revit, AutoCAD, SolidWorks, Illustrator,
Affinity) but have never used Drift.

> **Beta software.** Save often. A file saved by a newer Drift may not open in an older one
> (see [Files and compatibility](reference/files.md#versions)), so everyone testing together
> should use the same build.

## How the guide is organised

**Start here**

- [Getting started](getting-started.md): install Drift, find your way round the window,
  open the example, navigate, and save.
- [Coming from another program](coming-from.md): what maps to what if you know Revit,
  AutoCAD, SolidWorks or Illustrator.

**Tutorials.** Short projects, each with numbered steps. Do the first three in order; the
rest stand alone.

1. [Your first sketch](tutorials/01-first-sketch.md): lines, rectangles, circles, snapping,
   typed sizes and axis locks.
2. [Constraints and dimensions](tutorials/02-constraints-and-dimensions.md): relations, the
   Dimension tool, degrees of freedom and driven dimensions.
3. [Parameters](tutorials/03-parameters.md): variables, expressions and options.
4. [Editing](tutorials/04-editing.md): selecting, moving, rotating, scaling, trim, fillet,
   offset, mirror and groups.
5. [Temporary dimensions](tutorials/05-temporary-dimensions.md): Revit-style sizing of a
   picked line.
6. [Fills and hatches](tutorials/06-fills-and-hatches.md).
7. [Blocks](tutorials/07-blocks.md): furniture and symbols drawn once, placed many times.
8. [Construction geometry](tutorials/08-construction-geometry.md).
9. [Annotation](tutorials/09-annotation.md): notes, marks and dimension text.
10. [Sheets and output](tutorials/10-sheets-and-output.md): views drawn on the canvas,
    sheets, scales, title blocks, PDF, SVG, DXF and printing.
11. [Underlays and DXF import](tutorials/11-underlays-and-dxf.md).
12. [Checking a sketch](tutorials/12-sketch-checker.md): gaps, short ends and curves of no
    length.
13. [Profiles in Blender](tutorials/13-profiles-in-blender.md): mouldings and turned shapes
    drawn in Drift, swept or lathed in Blender, updated as you draw.
14. [Walls](tutorials/14-walls.md): walls along a centreline, joined in L, T and X, curved,
    and changed from the Inspector.
15. [Doors and windows](tutorials/15-openings.md): openings hosted in walls, in US or metric
    sizes, slid, flipped and resized.
16. [Plans in Blender](tutorials/16-plans-in-blender.md): a plan standing up in Blender, with its
    walls, openings and furniture, following Drift as you draw.
17. [Trim](tutorials/17-trim.md): casing, baseboard, rails and crown on an elevation, run along
    a path with their miters.

**Reference.** One page per area, to look things up.

- [Tools](reference/tools.md)
- [Panels](reference/panels.md)
- [Preferences](reference/preferences.md)
- [Units and length formats](reference/units.md)
- [Files and compatibility](reference/files.md)
- [Keyboard shortcuts](reference/keyboard-shortcuts.md)
- [Drawing with AI assistants](ai/assistants.md): connect Claude to Drift through its MCP server.
- [Drift script](ai/script.md): the language assistants write drawings in.

## Conventions

- Names of buttons, menus and fields are in **bold**, as they appear in Drift.
- Keys are written as Ctrl+K, Shift+F, Alt+C. On a Mac, use Cmd for Ctrl and Option for Alt.
- Menu paths are written **File → Open example**. Every tool and command is also in the
  command palette (Ctrl+K).

## Reporting problems

**Help → Report a problem…** has **Copy report** and **Email…**: a report with the version,
system details and the end of Drift's log, to paste into an email or message, with no account
needed. **Help → Show logs folder** opens the folder with `drift.log` and `crash.log`, to
attach. [GitHub issues](https://github.com/chrisplange/drift-releases/issues) work too, for
those with an account.
