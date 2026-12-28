# SPDX-License-Identifier: GPL-3.0-or-later
"""What Drift has Blender do for File → Export → Open in Blender (see open_in_blender.rs).

Blender gets this text as it is, with --python-expr. The link file is the argument after "--": it is
read from there and never made part of the code.
"""


# (In one function, so nothing it needs goes when Blender clears the names of what it ran.)
def open_from_drift():
    import sys

    import addon_utils
    import bpy

    NAME = "drift_profiles"
    OLDEST = (5, 0, 0)
    DOWNLOAD = "https://github.com/chrisplange/drift-releases/releases"

    path = sys.argv[sys.argv.index("--") + 1]
    install = [
        "Download the drift_profiles zip of your version of Drift, and install it here:",
        "Edit → Preferences → Get Extensions → Install from Disk, in the menu at the top right.",
        "Then choose Open in Blender in Drift again.",
    ]

    def installed():
        """The add-on's modules: an extension's name says which repository it is from."""
        names = [m.__name__ for m in addon_utils.modules(refresh=True)]
        names = [
            n for n in names if n == NAME or (n.startswith("bl_ext.") and n.endswith("." + NAME))
        ]
        # One that is on goes first.
        return sorted(names, key=lambda n: not addon_utils.check(n)[1])

    def reads_links():
        """Whether the add-on that is on knows link files: its file browser shows them."""
        try:
            kind = bpy.ops.import_curve.drift_profiles.get_rna_type()
        except KeyError:
            return False
        shown = kind.properties.get("filter_glob")
        return shown is not None and "link.json" in shown.default

    def import_plan():
        """Import the plan. What to tell the user, when it can't be."""
        if bpy.app.version < OLDEST:
            return [
                "This is Blender {}. Drift needs 5.0 or later.".format(bpy.app.version_string),
                "Choose another in Drift: Edit → Preferences → General → Blender.",
            ]
        names = installed()
        if not names:
            return ["The Drift Profiles add-on isn't installed.", *install]
        # (Turned off, it is turned on for this session alone: the preferences stay as they are.)
        on = addon_utils.check(names[0])[1] or addon_utils.enable(names[0], persistent=True)
        if not on:
            return ["The Drift Profiles add-on could not be turned on.", *install]
        if not reads_links():
            return ["The Drift Profiles add-on is too old to open plans.", *install]
        try:
            bpy.ops.import_curve.drift_profiles(filepath=path)
        except RuntimeError as e:
            said = [line.strip() for line in str(e).splitlines() if line.strip()]
            if len(said) > 3:
                # A fault of the add-on's, with where it was: what it was comes last.
                said = [line for line in said if not line.startswith("Location:")]
                said = ["The plan could not be imported.", said[-1]]
            return said
        return []

    class DRIFT_OT_open_message(bpy.types.Operator):
        """Why Drift's plan isn't here"""

        bl_idname = "drift.open_message"
        bl_label = "Open in Blender, from Drift"
        bl_options = {"INTERNAL"}
        lines = []

        def invoke(self, context, _event):
            return context.window_manager.invoke_props_dialog(self, width=460)

        def draw(self, _context):
            for line in self.lines:
                self.layout.label(text=line, translate=False)
            if install[0] in self.lines:
                get = self.layout.operator("wm.url_open", text="Drift's releases", icon="URL")
                get.url = DOWNLOAD

        def execute(self, _context):
            return {"FINISHED"}

    def run():
        lines = import_plan()
        if not lines:
            return
        print("Open in Blender:", " ".join(lines), file=sys.stderr)
        if bpy.app.background:
            return
        DRIFT_OT_open_message.lines = lines
        bpy.utils.register_class(DRIFT_OT_open_message)
        bpy.ops.drift.open_message("INVOKE_DEFAULT")

    def when_shown():
        """Once Blender's window is there: a message needs it, and so does an undo step."""
        windows = bpy.context.window_manager.windows
        if not windows:
            return 0.1
        with bpy.context.temp_override(window=windows[0]):
            run()
        return None

    if bpy.app.background:
        run()
    else:
        bpy.app.timers.register(when_shown, first_interval=0.1)


open_from_drift()
