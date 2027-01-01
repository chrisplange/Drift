# Plans in Blender

**What you'll make:** a plan drawn in Drift, standing up in Blender: walls with their doors and
windows cut, furniture in place, and linework by layer. When you change the plan in Drift, Blender
follows.

Time: about 10 minutes. You need Blender 5.0 or later and the desktop version of Drift. Drift installs
its [add-on](13-profiles-in-blender.md#3-install-the-add-on) in Blender the first time, after asking. Start from any plan with
[walls](14-walls.md) and [openings](15-openings.md).

## In one click

1. Save the drawing.
2. Choose **File → Export → Open in Blender**.

Drift links the drawing and starts Blender with the plan in it, as steps 1 and 2 below do by hand. A
click closes Blender's splash screen.

Once you have saved the .blend, **Open in Blender** opens that .blend again, as you left it, and not a new
one. The add-on notes which .blend follows the drawing in `Plan.drift-blend.json` beside it, each time the
.blend is saved. Where two .blends follow one drawing, it is the one saved last. Move the .blend with the
drawing and it is still found; delete that file to start from a new Blender again.

While a drawing is linked, the status bar says **Linked to Blender**. Click it for **Open in Blender**,
**Update views** (once Blender has [sent a model](#7-sections-and-elevations-from-the-model)) and
**Stop following**. It reads **Blender model changed** when that model has views to draw again.

- **Which Blender:** Drift starts the newest one it finds. To choose another, or if none is found, go
  to **Edit → Preferences → General → Blender** and click **Browse…**.
- **The add-on:** if that Blender has none, it asks whether to install Drift's. An older one that was
  installed so is brought up to date by itself. If it is turned off, Drift turns it on for that session only.
- **While Blender has that .blend open**, **Open in Blender** starts no second one: Drift says that it is
  open already, and you go on in the Blender that is there. (The add-on says every two seconds that it
  still has the .blend open. A Blender too busy to say so for a while, in the middle of a long bake for
  instance, isn't seen, and another one opens.)

## 1. Link the drawing

1. Save the drawing.
2. Choose **File → Export → Link to Blender**. The item is ticked while the link is on.

Drift writes `Plan.drift-link.json` beside `Plan.drift`, and keeps it up to date as you draw. The
file is the link: choosing **Link to Blender** again deletes it, and so can you. Nothing about it is
kept in the drawing, so it is off for anyone you send the drawing to.

- **Save As** leaves the link with the old file, and says so. Link the new file to follow that one: in
  Blender, import it, or click the folder in the **Drift** tab to have the same plan follow it. (**Open in
  Blender** from the new drawing starts a new Blender: no .blend follows it yet.)
- If you close the drawing without saving, Blender goes back to the saved one.

## 2. Import it

In Blender, drop `Plan.drift` on the 3D view, or choose **File → Import → Drift (.drift)** and pick it.
The drawing stands for the link file beside it (picking `Plan.drift-link.json` itself does the same); a
drawing that isn't linked says so. You get:

- **Plan**, an empty at the drawing's origin. Everything else moves with it.
- **A collection for each layer**, with the layer's lines as one object. Construction and center
  lines are left out. So are texts, dimensions, fills and underlays.
- **The block copies**, in place, on their layers.
- **The walls**, as solids. Walls that join are one object.
- **A door or a window in each opening**, simple ones sized from Drift, on the opening's layer and named by
  its mark (`D01`). Doors are closed. A plain or a cased opening has nothing in it.
- **A floor for each [room](14-walls.md)**, named as the room is (`101 Kitchen`), and a piece of floor under
  each doorway (`D01 floor`), in a collection of their own.
- **A material for each layer**, in the layer's color and with its name, on the walls, lines, doors and
  windows of that layer.

## 3. Set the heights

Set them in Drift, and every .blend that follows the drawing has them:

- **Every wall:** the **Wall height** in **File → Drawing settings… → Walls**.
- **One wall:** its own **Height** in the Inspector. See
  [How high walls are](14-walls.md#how-high-walls-are).
- **A window's sill**, or a step under a door: **Sill** in the opening's Inspector, with its **Height**.

What the drawing doesn't say has a usual height: walls are 2.4 m high, windows start at 0.9 m, a door or
an opening is 2.1 m tall and a window 1.2 m.

### Set them in Blender instead

A height you set in Blender goes before Drift's, in that .blend only. What is for the whole plan is in the
**Drift** tab, under **Plan**, with anything of the plan selected. What is for one run of walls is with
that object's own properties: **Properties → Object → Drift**.

| Setting | Where | For |
|---|---|---|
| **Wall Height** | Drift tab | Every wall, those with a height of their own in Drift too |
| **Window Sill** | Drift tab | Every window |
| **Height**, with walls selected | Object properties | That run of walls alone |
| **W01 Sill**, with walls selected | Object properties | That window alone |

Type a height and it is ticked. Untick it to go by Drift again. Beside each field is where its height comes
from: **set here**, **the plan's** (set for the whole plan), **from Drift**, or **usual**, where nobody has
said. If Drift has another one, a line under it says so.

**A plan from before Drift had heights** keeps the ones you set in it: they come up ticked. A height still
at 2.4 m or 0.9 m isn't, so it goes by Drift as soon as the drawing says how high it is.

### Walls of different heights

A wall lower than the one it joins stops against it. At a corner they part along the miter, and where two
cross, the taller goes through. The run is still one object and one closed solid. In a few joints Drift's
outline can't be parted (a very short wall between two others, say): that piece is as high as its tallest
wall.

### Ceilings

Tick **Ceilings** in the **Drift** tab to give each room a ceiling at the plan's **Wall Height**. Walls with a
height of their own don't change it. Untick it and they are hidden, with the materials you gave them, until
you tick it again.

## 4. Stack storeys

Drift has no levels: draw each floor of a building in a drawing of its own, all over the same origin so
that their walls line up. Blender puts them on top of each other.

1. Link and import each drawing.
2. Select the lowest plan. In the **Drift** tab, under **Storeys**, type a name in **Building**: `House`, say.
3. Do the same with the next one up, and so on. The names already there are offered as you type.

Each goes on top of those already in the building, and stands on the walls of the one below: its **Floor
Level** is that one's level and its **Wall Height**. A run of walls with a height of its own doesn't count.
Make the lower storey higher, in Drift or in Blender, and all above it move up. Each plan goes on following
its own drawing.

- **To set a level yourself**, type it in **Floor Level**: 2.7 m for walls of 2.4 m and a slab of 0.3 m,
  or -2.4 m for a cellar. It keeps that level through every update and **Reload All**, and the storeys above
  go from it. Untick it to stack the plan again.
- **To change the order**, select a storey and use the arrows beside it in the list, which has the highest at
  the top.
- **To rename the building**, type the new name on each of its storeys. They keep their order, whichever you
  start with. Until you have done the last one, they are two buildings, each standing on the ground.
- **Move a storey sideways** as you like: it stays there. Raised or lowered by hand, it stays that far off
  its level, and the tab says how far. Tick or untick **Floor Level** to put it back.
- **Delete a storey's** plan and those above it come down. Clear its **Building** and it stays where it is,
  a plan on its own.

A building is of the plans that share a scene: one with the same name in another scene is another building.
There is no thickness between storeys but what you type.

## 5. Put models in place of symbols

1. Model the piece in a collection of its own, with the block's base point at the world origin.
2. Select a copy of the block in the plan. In **Properties → Object → Drift**, set **Model** to that
   collection.

Every copy of the block shows the model, and copies you add in Drift later do too. Each type of a
parametric block has a model of its own, so a Queen's doesn't stand in for a King. A copy whose
values you changed shows its type's model.

### Doors and windows

A simple door or window can give way to a model of your own in the same way.

1. Model the door closed, in a collection of its own. The world origin is the foot of the hinge jamb, on
   the face the door swings to. X runs along the wall to the other jamb, Y into the wall, and Z up. For a
   window, the origin is on its sill, on the room side.
2. Select a door in the plan. In **Properties → Object → Drift**, set **Model** to that collection. Every door of that
   family (**Door – Single Swing**, say) shows it, mirrored where the hinge is on the other side.
3. If the door was placed as a type, **Model for This Type** is for those doors alone, and goes before the
   family's.

Models aren't scaled, as that would squash handles and frames. Give each type that has a size of its
own a model of that size. An opening no model fits is best left with the simple one, which always fits.

To give the simple ones materials, show the **Plan openings** collection in the Outliner and select them
there. They keep them.

### Paint the walls

A wall object has four material slots, in this order. Set them in **Properties → Object → Drift** with the walls
selected, or in **Properties → Material**:

| Slot | Its faces |
|---|---|
| **Outside** | Wall faces that look out |
| **Inside** | Wall faces that look into a room, or into any area the walls close round |
| **Tops** | The tops and the undersides. Starts in the color of the wall's **Fill**, if that is solid and has a color of its own |
| **Reveals** | The sides, heads and sills of openings |

All four start with the layer's material, so make a new one for a side before you change it. What you put
in a slot stays on the same side through every change in Drift. Keep the four in their order: you
can add slots after them, and Drift leaves those alone.

Image textures need no setup: walls, floors, ceilings and the simple doors and windows have UVs where 1 is
1 m. On a wall, they run along it, over its openings and round its curves and corners.

## 6. Change the plan

Move a wall, slide a door or add a chair in Drift: Blender follows as you work.

- **Kept:** names, materials, modifiers, heights and sills you set in Blender, and anything you add.
- **Copies**, doors and windows you move up or down stay at that height (a window, that far off its
  sill). One you move sideways stays there until it moves in Drift.
- **What you duplicate in Blender is yours.** It stays where you put it and doesn't follow Drift. A
  duplicated block copy still shows its block, model and all. To add one that follows, add it in Drift.
- **What you delete in Blender stays deleted.** **Reload All**, in the menu at the right of the **Drift**
  tab's header, brings it back.
- **What you convert** (lines to a curve, say) is yours from then on. **Reload All** makes the lines
  again beside it.
- **Deleted in Drift:** hidden in Blender, so an undo in Drift brings it back as it was. **Delete … Gone
  from Drift** in the Drift tab, under **Plan**, clears these out.
- **A room that isn't closed** for the moment, because you deleted a wall to draw it again, keeps the floor
  it had. The floor goes when the room itself is deleted.
- **Joining or parting walls** changes which walls are one object. Each object goes on with the run
  that has most of its walls.
- **Editing by hand** the shape of walls or lines lasts until that shape next changes in Drift. Use a
  modifier for what should last.
- **Ctrl+Z in Blender** may first take back what Drift last added, or moved to another layer. That stays
  undone until Drift next changes the drawing, or until **Reload All**.

A plan waits while any part of it is open in Edit Mode, and while something is being moved or a render
runs. **Reload All**, and importing the file again, put everything back to what Drift has: copies you
moved sideways, shapes you edited and parts you deleted.

## 7. Sections and elevations from the model

Model the roof, the stairs and the site round the plan in Blender, and send it all back: Drift draws
sections and elevations from it.

### Send the model from Blender

1. Put what you built round the plan in the **Plan** collection, or in a collection of its own.
2. Select anything of the plan. In the **Drift** tab, under **Send Model to Drift**, if you made a
   collection of its own, choose it in **With**. (With a camera selected the panel is there too, with
   each plan of the scene to tick.)
3. Tick **Send Model to Drift** (the box in that panel's header), and save the .blend.

A plan you opened with **Open in Blender** needs no tick where Drift draws views from the model (the
preference [below](#back-in-drift-sections-and-elevations)) and the drawing has a section or an elevation
mark, or a camera is [sent as a view](#cameras-as-views): it is sent by itself, until you tick or untick
the box, which then stays as you set it.

From then on, each time you save, the add-on writes `Plan.drift-model.obj` beside `Plan.drift`. To send it
without saving, click **Send Now**. A model that hasn't changed leaves the file alone.

- **What goes:** all in the **Plan** collection and in the one in **With**, as it renders: with
  modifiers as they are set for renders (whatever is off or coarser in the 3D view), curves and text as they
  show, and your models in place of the symbols, doors and windows.
- **What stays out:** objects and collections whose camera icon is off in the Outliner, collections that
  are unticked there, and what has no faces, such as the layers' lines. A block copy without a model has
  only lines. What you only hide in the 3D view (**H**) still goes.
- **Another storey** has a drawing and a model of its own. To have the whole building in one model, put
  the storeys above in a collection and choose that in **With**.
- **How much:** Drift takes a model of up to 2,000,000 triangles. Over that nothing is sent, and the **Drift**
  tab says what most of them are in: turn off its camera icon, or use a simpler model. Each save writes the
  model again, which takes a few seconds for a million triangles.
- **Where it is:** in the drawing's coordinates, in meters, wherever you moved the **Plan** empty and
  whatever the scene's units are.
- **Names:** Drift knows the model's parts by their names, and its materials by theirs. Give the roof a
  name that stays. A model of several objects in a door is `D01 Leaf`, `D01 Handle` and so on.

If the file can't be written (a read-only folder, say), the .blend is saved all the same, and the **Drift**
tab says why the model wasn't sent. If two .blends follow one drawing, tick it in only one of them: they
would write the same file.

### Back in Drift: sections and elevations

Drift draws the model it is sent at the drawing's own [section and elevation marks](09-annotation.md): each section cut where its
line is, each elevation seen from where its mark stands. This part is experimental. Turn it on in Drift
once, in **Edit → Preferences… → Experimental → Draw views from 3D models**.

1. In Drift, place a section or an elevation mark on the plan, if it has none.
2. In Blender, with **Send Model to Drift** ticked, save. When the model comes, or changes, Drift says so at the bottom right.
3. Click **Update views**.

Each mark that points at no view gets one: its lines to the right of the drawing, a view round them, and
the mark pointed at that view. Put the view on a sheet as you would any other, and dimension it there. The
lines are on the layers **Model edges** and **Model cut**, and what a section cuts is hatched.

After that, **Update views** draws the same views again in place. Dimensions and notes stay on what is still
there, and what can't be kept is listed. It is one undo step. Move or turn a mark and Drift offers to cut
its view again there. **Not now** leaves things as they are until the next change;
**File → Update 3D views…** does it at any time. (If the drawing also has views of a model you imported, it
goes on to ask for that model's file.)

- **A section shows what its line passes**, from one end to the other, so run the line out past the walls.
  Along a jogged line each stretch is cut at its own depth and they are drawn as one, with no line where it
  jogs. The corners have to be square: a line that slants or goes back on itself isn't drawn, and Drift says
  so.
- **An elevation shows what is before its mark**, nothing behind it. Outside the building that is the whole
  side; inside a room it is the wall the mark looks at, with the walls beside it cut. A mark that looks
  several ways gets a view for each.
- **A mark that already points at a view of yours** is left alone, and so is that view. To have it drawn from
  the model, take the view away from the mark in the Inspector.
- **Delete a mark** and its view stays as it was last drawn. Delete the view and its lines but not the mark, and
  the next update draws them again.
- **To have it done without asking**, tick **Update the views from Blender by itself** under the same
  preference. Drift still asks when a dimension or a note would be lost, and after you have undone an update.
- The sections and elevations aren't sent to Blender with the plan. Nor is anything you draw inside such a
  view on the model's layers.

### What you built, in the plan

A section or an elevation never shows what you added in Blender where you most expect it: in the plan. So
with them Drift draws it there: everything in the model that isn't the plan's own (its walls, doors,
floors and block copies have their lines already), from above, where the model has it, at full size, on
the layer **Model edges**. A table you put in the kitchen is a rectangle in the kitchen.

- It comes with **Update views**, in the same step, and is offered even where the drawing has no mark.
- Moved in Blender, it moves in the drawing at the next update. Dimensions on it stay on what is still
  there, as on any view of a model.
- It is the outline of what is seen from above, with nothing hidden drawn: not a symbol, and not solved.
- A model sent by an add-on from before this doesn't say which objects are the plan's own, so nothing is
  drawn over the plan from it: update the add-on (**Open in Blender** does).

### Cameras as views

An orthographic camera in Blender can be a view in Drift: an elevation from just where you want it, an
axonometric, a look down at one room.

1. Select the camera. In **Properties → Object → Drift**, tick **Send as a View**. (A perspective camera
   has no such tick: set its **Type** to **Orthographic** there.)
2. Save, or click **Send Now** under **Send Model to Drift**. In Drift, click **Update views**. The
   drawing needs no mark for this.

Each such camera gets a view to the right of the drawing, called as the camera is, with a view round it to
put on a sheet. It shows what is in the camera's frame, from where the camera looks: a line that goes on
past the frame ends at it, and a circle it cuts is an arc. Turn the camera in Blender, move it, or change
its **Orthographic Scale**, and the same view shows that at the next update; rename it and Drift draws a new view, and leaves the old
one as it was. A copy of the camera is ticked too, so it gets a view of its own. Delete the camera and its view stays.

**To have the view move as you move the camera,** tick **Update the views from Blender by itself** in Drift
(under the same preference as above). While you drag, turn or resize a camera, Drift draws its view again,
without the .blend being saved. All of one such move is one undo step in Drift. A view waits, and Drift says so, where a dimension on it
would read something else, or you changed its lines by hand: **File → Update 3D views…** draws it all the
same. After an undo in Drift, views stay as they are until you change something in the drawing. The rest of the model still
goes when you save. A big model is drawn less often, so that Drift stays usable. (Not for a scene without a
plan, below: that waits for the next save.) The camera's properties say whether its view follows it, and what
it waits for if it doesn't.

**Limit What Is Sent**, the tick beside it, is apart from that: only the objects that reach into that
camera's frame, between its clip start and end, go into the model at all, each of them whole. Use it to
keep a big site out of the sections of one house. With several such cameras, what any of them sees goes. Moved, such a camera lets through what it did until the
model is sent again.

- The frame is the camera's, as the render's shape has it: change the scene's resolution and it is another
  shape. For a frame that stays, tick **Own Frame** and set its **Width** and **Height**. It is shown in
  orange in the 3D view, and your renders are as before. The camera's **Orthographic Scale** doesn't change
  it either.
- To fit that frame to the model, select the camera and drag a side or a corner of the frame by its handle:
  it snaps to the nearest corner to the pointer, also of something behind, and the opposite side stays. Hold
  **Ctrl** to drag it freely; **Esc** puts it back. Looking through the camera (Numpad 0) is the easiest way
  to do it. Or select some objects and then the camera, and click **Fit Frame to Selected**.
- Its clip start and end cut nothing off: what is in front of the frame is drawn, however near or
  far. To see less of that, limit what is sent.
- A camera that has nothing of the model in its frame draws nothing, and Drift says so. One that had a
  view keeps it as it was.
- Hidden lines aren't drawn in these views.

## 8. Any Blender scene, without a plan

A .blend that has nothing of Drift's in it can be sent too: a piece of furniture, a building modelled in
Blender, a site. This part is experimental as well: turn on **Draw views from 3D models** in Drift first.

1. Save the .blend. In the **Drift** tab, open **Send Scene to Drift**.
2. To send one collection and not the whole scene, choose it in **Only**.
3. Click **Open in Drift**. The add-on writes `House.drift-model.obj` beside `House.blend`, and Drift opens
   it with the views to choose from: front, top, sides, sections. The file says its unit and which way is
   up, so Drift asks neither.
4. Tick **Send Scene to Drift** (the box in the panel's header) to have the file written again with each
   save of the .blend. **Send Now** writes it without saving.

From then on the drawing knows where that file is. When it has changed, Drift says so and the status bar
reads **Model changed**: click it for **Update views**, which says what will change before anything does,
and keeps your dimensions and notes on what is still there. **File → Update 3D views…** does the same.

- **Open in Drift** starts the Drift that last opened a drawing in this Blender (**Open in Blender** tells
  Blender where Drift is). Until one has, it says to drop the file on Drift's window, which does the same.
- **Where the file is** is kept in the drawing as the way to it from the drawing's own folder, never the
  whole path: move the drawing and the model together and they are still found. So save the drawing, and
  keep the two on one disk. A file Drift can't find that way after a restart is asked for once, as before.
- **What goes** is what is rendered, as for a plan's model: see [above](#send-the-model-from-blender).
- **[Cameras](#cameras-as-views)** work here too: each one ticked **Send as a View** is drawn beside the
  views you chose, and again with each update; **Limit What Is Sent** keeps the rest of the scene out.
  Nothing is drawn over a plan from a scene: it is in no drawing's coordinates.
- A .blend named as a linked drawing beside it (`Plan.blend` and `Plan.drift`) would write over that plan's
  own model: it is refused, and says to send the plan's instead.
- Drift never draws these views again by itself: you ask for the update.

## Good to know

- Following is paused for each scene (**Pause Following**, in the menu at the right of the **Drift** tab's
  header), and a plan goes by the scene it is in: whether that follows, and its unit scale. **Open in
  Blender** sets the plan's scene following again.
- A plan linked into another .blend, as it is or as a library override, shows what is in its own .blend and
  follows Drift only there. Save that one and reload the link to have its changes.
- If you delete the **Plan** empty, import the file again: it takes up the parts that are left. Set its
  heights and its building again.
- Curved walls are cut into straight pieces of 7.5° or less.
- A courtyard that walls close round counts as inside, and so does a free-standing wall in a room. A
  free-standing wall outdoors is all outside. A stretch of wall that a room bounds only in part is inside
  for all of its length.
- Going round a building, the UVs meet at one corner, where a pattern may not match up.
- A layer's material follows the layer's name and color in Drift until you change it. From then on it
  follows nothing. Delete it and it stays deleted. **Reload All** makes it again, for slots that are
  empty. Block copies don't get one: give your models their own. The color of the walls' **Fill** is
  taken when the walls are first made.
- A floor is flat, with no thickness, and stops at the wall faces. The piece under a doorway is an object of
  its own, so it can have either room's material or a threshold's.
- A window whose sill Drift has at 0 gets a piece of floor, as a door does. One set to 0 in Blender doesn't.
- An opening as tall as the walls leaves a gap between the ceilings on either side of it.
- Faces you give to a slot of your own in Edit Mode go back to theirs when the walls change. For
  something that lasts, use the four slots.
- Walls imported with an older add-on that had one material keep it on every side.
- Drift writes the file at most ten times a second, and less often in a very big drawing.
- A drawing far from its origin (site coordinates) loses precision in Blender. Draw near the origin.

## If the plan doesn't come in

| What you see | What to do |
|---|---|
| **Drift's add-on isn't in this Blender yet. Install it?** | Click **Install**. Each version of Blender has its own add-ons |
| **Drift add-on is too old to open plans**, or, importing by hand, **not a Drift profiles file** | The add-on is from before plans, and isn't one Drift updates (it was put somewhere of your own). [Install](13-profiles-in-blender.md#3-install-the-add-on) the one that matches your copy of Drift over it |
| Blender's **File → Import** says only **Drift Profiles (.drift-profiles.json)** | The same |
| **update the Drift add-on** | Your Drift is newer than the add-on. Choose **Open in Blender**, or install the matching one |
| **Drift add-on isn't installed** | You answered no, or it could not be installed: install it by hand in the Blender that opened |
| **Plan.drift isn't linked to Blender yet** | In Drift, choose **File → Export → Link to Blender** for that drawing, or **Open in Blender** |
| **This is Blender 4…** | Choose Blender 5.0 or later in Drift's Preferences |

## Next

[Profiles in Blender](13-profiles-in-blender.md): mouldings to run along those walls.
