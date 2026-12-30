# Coming from another program

Drift borrows from several programs. If you know one of them, this page tells you where
your habits carry over and where they don't.

Everywhere: the command palette (Ctrl+K) finds any command by name, and ? lists every key.

## From Revit

| In Revit | In Drift |
|---|---|
| Temporary dimensions on a picked wall | The same: pick one line or click a wall and dashed dimensions appear. Click a value to type a new one; the lock makes it permanent; drag the far end's square to measure to something else. [Temporary dimensions](tutorials/05-temporary-dimensions.md). |
| Tab to cycle and pick chains | Tab highlights the chain of connected curves under the pointer; click picks it. Or have every click pick the chain: the **Curve \| Chain** switch on the top bar, or Shift+Alt+C (then take the one curve, by Tab or a double-click, for its temporary dimensions). |
| Thin lines (TL) | Shift+Alt+W, or the status bar. |
| Families | Blocks, with a library of US doors, windows, cabinets, fixtures and furniture, named "Family – Type". [Blocks](tutorials/07-blocks.md). No parametric blocks yet: each size is its own block. Doors and windows hosted in walls have their own tool, **Opening** (Shift+O), with US or metric families and types ([Doors and windows](tutorials/15-openings.md)). |
| Sheets, views, view titles, scales | Views are drawn on the canvas with the **View** tool (a named crop at a scale) and dragged onto sheets from the **Views** list. Reframe a view's crop and every sheet it's on follows. Unlike Revit, a view can go on several sheets. Each placed view has a title and a number. Architectural and engineering scales are there. [Sheets and output](tutorials/10-sheets-and-output.md). |
| Keynotes and the keynote file | [Keynotes](tutorials/10-sheets-and-output.md#keynotes) on sheets. **Import…** in the Keynotes window reads your keynote file; import it again after a change. They are placed by hand, not read from a material or an element. |
| Legends | [Tables](tutorials/10-sheets-and-output.md#legends) that fill themselves with the patterns, line types, layers or block types a sheet's views draw. No legend components to place; type what each means once for all sheets. |
| Rotation on Sheet | **Angle** (On this sheet, in the Inspector), or **Turn 90°** in the view's menu. Notes and bubbles stay level instead of turning with the view. |
| Crop region, Crop Region Visible | A view's crop shows on the canvas with its name, with grips to reframe it. **View → View crops** (Shift+Alt+B) shows or hides them all, a view's **Crop** switch just that one. Crops are rectangles, not rotated, and never print. No separate annotation crop yet: dimensions and notes are cut at the crop. |
| Hide in view / hide on sheet | Each dimension and note can be off the canvas and / or off sheets. Not per view yet. |
| Drafting vs model patterns | The same distinction for hatches. |
| Dimension text: above, below, prefix / suffix, replace with text (EQ) | **Over line**, **Under line**, **Prefix** / **Suffix**, **Show instead**, and chips for TYP, EQ, VIF and others. |
| Section and elevation marks | **Section mark** and **Elevation mark**, with the sheet number in the flag. Right-click a mark → **Make view** makes a view of what it looks at, linked to the mark. Drift is 2D, so the view is a crop of the plan, not a cut. |
| Grids | **Grid line**, or **Annotate → Grid system…** for a whole grid. A grid line is a center line with a name: snap to it and dimension it as any line. |
| Spot elevations, coordinates and slopes | **Level or spot**; Space switches between them. Drift is 2D, so a level is a height in a drawn section or elevation. For a height on a plan, type it under **Instead** in the Inspector. |
| Constraints (padlocks, EQ) | Full sketch relations and driving dimensions, as in SolidWorks (below). |

What's different: Drift is 2D only. Walls are drawn as 2D walls with joins, doors and windows
([Walls](tutorials/14-walls.md)), with rooms, and with door, window, block and area schedules and legends on sheets, but there are no levels or wall types.
Each floor is a drawing of its own; the Blender add-on can [stack them as storeys](tutorials/16-plans-in-blender.md#4-stack-storeys).

## From AutoCAD

| In AutoCAD | In Drift |
|---|---|
| Command line | The command palette (Ctrl+K), plus one-key tools: L line, C circle, A arc, R rectangle, T trim, E extend, O offset, M mirror, F fillet. |
| Typing a distance after picking a direction | The same: start drawing, point the way, type the length, Enter. Tab moves to the angle. |
| Ortho (F8) / polar tracking | X and Y lock the segment to an axis; **Angle snap** in the status bar steps the angle (1°, 5°, 15°, 45°). |
| Object snaps | End, mid, centre, quadrant, nearest and the origin, on unless you turn a kind off in the snap pie (Shift+S); perpendicular and tangent while drawing lines. F3 in the AutoCAD keys turns them all off and on. Hold Alt to place without snapping. Intersection isn't a snap yet. |
| Object snap tracking | Smart guides: rest on a point until a small + marks it, move away, and a dashed guide shows when you're level with it or above it. |
| Layers, ByLayer | The same model: colour, line weight and line type by layer unless set on the object. Layer **0** always exists. |
| Blocks, INSERT, BEDIT, BASE, EXPLODE | **Make** block (then click its base point), **Place block** (I), double-click a copy to edit in place, **Set base point**, **Explode**. **Make block from group** and **Explode to group** turn groups and blocks into each other. Blocks go to and from DXF. |
| BHATCH, pick points | **Fill / hatch** (H): click inside an area. Hatches are associative. `.pat` files import. |
| DIMANGULAR, Specify vertex | **Dimension** (D), **Angle (3 points)** in the top bar: the corner, then a point on each side. |
| Paper space layouts and viewports | Sheets and views. A DXF's layouts come in as sheets. |
| MOVE, ROTATE with base point | G and R with the selection, B to pick the base point or pivot; type values. Or drag the selection and type a distance: it moves that far towards the pointer. |
| COPY | Shift+D, or Ctrl+C / Ctrl+V. |
| PEDIT join / OVERKILL | **Inspect → Check sketch…** joins gaps; the status bar finds overlapping curves. |
| REGION with UNION / SUBTRACT / INTERSECT | Pick the closed shapes, then **Modify → Combine** or the quick bar (UNION, SUBTRACT and INTERSECT in the command palette). No region is made: the result is plain curves. |
| DWG | **File → Import…** reads DWG (the AutoCAD 2000 to 2018 formats) as DXF is read; **File → Open…** opens one as a new drawing. **File → Export → DWG / DXF…** writes DWG or DXF for AutoCAD 2018 and later (or DXF R12), with your sheets as layouts. |

What's different: geometry in Drift can carry constraints. With **Auto relations** on, a
line drawn nearly level becomes exactly horizontal and stays that way. Turn **Auto
relations** off (its switch in the status bar, or Shift+Alt+R) to draw plain, unconstrained
geometry, closer to AutoCAD.

## From SolidWorks

Drift's sketcher is modelled on the SolidWorks sketch.

| In SolidWorks | In Drift |
|---|---|
| Smart Dimension | **Dimension** (D): click geometry, place the label; the kind follows. Type the value straight away. |
| Angle from three points | The tool's **Angle (3 points)** mode: the corner first, then a point on each side. |
| Add Relations | The **Inspector**'s **Add relation** buttons, the right-click menu, or the relations pie (Q). |
| Inferred relations | Lines snap straight and get Horizontal / Vertical. Drawing on from a line, arc, partial ellipse or pen curve, guides show square to the line or along the curve's tangent, and add Perpendicular or Tangent. |
| Blue / black / red status | The same colours (white instead of black on the dark theme), and the DOF count in the status bar. |
| Driven dimensions | Offered automatically when a dimension would over-define the sketch; switch with **Driven (reference)**. |
| Equations / global variables | **Parameters → Variables**, with sliders. Link a dimension by typing a variable's name into it. |
| Configurations | **Options** (values or the whole sketch), with ghosts. |
| Construction geometry (For construction) | Alt+C. |
| Sketch fillet / chamfer | F (F again for chamfer). Click a corner, or Shift+click several (or pick a shape first), then size on the canvas by moving the pointer, or type it: one size for all, one undo step. |
| Convert entities, offset, mirror, patterns | Offset (O), Mirror (M), linear and circular arrays in the **Inspector**. |
| Repair sketch | **Inspect → Check sketch…** |
| Drawings | Sheets with views, title blocks (modern, ISO 7200, ASME Y14.1, border only, or blank paper) and ISO or ASME dimension styles. A title block master is shared by sheets, with guides views snap to: Revit's title block family and guide grid, or ArchiCAD's Master Layout. |
| Splines | The pen tool (P) draws Bézier curves the Illustrator way. |

What's different: there's one sketch, no features or 3D. Drift adds Blender-style keys for
moving and rotating (G, R, X / Y, B), and Revit-style temporary dimensions.

## From Illustrator or Affinity

| In Illustrator / Affinity | In Drift |
|---|---|
| Pen tool | The pen (P) works the same: click for corners, drag for smooth points, Alt breaks a handle, click the first point to close, Enter or Esc ends an open path. Alt-click a point to make it smooth or a corner. |
| Direct selection of anchors and handles | Handles show on picked or hovered curves; drag anchors and handles directly. |
| Stroke weight and colour | The top bar's **Stroke** colour, weight and line type; **Fill** colour. A filled shape is one object in the **Inspector**, with a **Stroke** (or none) and a **Fill**. |
| Arrange (bring to front, send backward) | **Object → Arrange**: Ctrl+] and Ctrl+[ move a fill or shape one step, with Shift all the way. |
| Pathfinder (Illustrator), or Add, Subtract, Intersect and Divide (Affinity) | Pick the closed shapes, then **Modify → Combine** or the quick bar: **Add**, **Subtract** (the others cut out of the bottom one), **Intersect** and **Divide**. |
| Artboards | Sheets, at real paper sizes and true scale. |
| Align and distribute | **Align** (Shift+A) puts edges flush or parallel, and **Object → Distribute** spaces three or more objects evenly, by centers, by equal gaps or by a set gap. Relations (horizontal, vertical, symmetric, equal) keep things aligned as you edit. |
| Transform box | Corner and side handles scale and stretch; just outside a corner turns. Shift keeps the shape, Ctrl scales about the middle. |
| Smart guides | Smart guides: rest on a point to mark it, then line up with it. |
| Space to pan | Middle drag, or two fingers on a trackpad. |

What's different: everything has a real size, in millimetres or inches, and is placed by
typed values and constraints rather than by eye. Dimensions you add hold the geometry.

## Next

Start with [Your first sketch](tutorials/01-first-sketch.md).
