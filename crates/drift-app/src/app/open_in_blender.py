# SPDX-License-Identifier: GPL-3.0-or-later
"""What Drift has Blender do for File → Export → Open in Blender (see open_in_blender.rs).

Blender gets this text as it is, with --python-expr. What Drift says comes after "--", and is read
from there and never made part of the code: the link file, then ``addon=`` with Drift's own add-on as
a file to install, ``wants-model`` where Drift draws views from the model, and ``drift=`` with the
Drift that is asking, for the add-on's Open in Drift to start.
"""


# (In one function, so nothing it needs goes when Blender clears the names of what it ran.)
def open_from_drift():
    import os
    import sys

    import addon_utils
    import bpy

    NAME = "drift_profiles"
    MANIFEST = "blender_manifest.toml"
    # Where Blender keeps what its user installs from a file.
    REPO = "user_default"
    OLDEST = (5, 0, 0)
    DOWNLOAD = "https://github.com/chrisplange/drift-releases/releases"

    said = sys.argv[sys.argv.index("--") + 1 :]
    path = said[0]
    ours = next((a[len("addon=") :] for a in said[1:] if a.startswith("addon=")), None)
    wants_model = "wants-model" in said[1:]
    drift = next((a[len("drift=") :] for a in said[1:] if a.startswith("drift=")), None)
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

    def version_in(manifest):
        """The version a manifest gives, as numbers: ``0.1.0-beta.2.0.8`` is (0, 1, 0, 2, 0, 8)."""
        import re
        import tomllib

        try:
            version = tomllib.loads(manifest).get("version", "")
        except (tomllib.TOMLDecodeError, UnicodeDecodeError):
            return ()
        return tuple(int(n) for n in re.findall(r"\d+", str(version)))

    def version_of(name):
        """The version of the add-on installed as ``name``. None where it doesn't say."""
        module = next((m for m in addon_utils.modules() if m.__name__ == name), None)
        try:
            folder = os.path.dirname(module.__file__)
            with open(os.path.join(folder, MANIFEST), encoding="utf-8") as f:
                return version_in(f.read()) or None
        except (AttributeError, TypeError, OSError):
            return None

    def our_version():
        """The version of Drift's own add-on. None where Drift gave none that can be read."""
        import zipfile

        if not ours:
            return None
        try:
            with zipfile.ZipFile(ours) as z:
                return version_in(z.read(MANIFEST).decode("utf-8")) or None
        except (OSError, KeyError, zipfile.BadZipFile, UnicodeDecodeError):
            return None

    def wanting():
        """What Drift's own add-on is wanted for: "install" where there is none here, "update"
        where the one here is older and is where Blender keeps what is installed from a file (one
        from anywhere else is somebody's own to look after). Else None."""
        new = our_version()
        if new is None or bpy.app.version < OLDEST:
            return None
        names = installed()
        if not names:
            return "install"
        if not names[0].startswith("bl_ext.{}.".format(REPO)):
            return None
        old = version_of(names[0])
        return "update" if old is not None and old < new else None

    def install_ours():
        """Install Drift's own add-on, over an older one if there is one. Whether it is there."""
        try:
            bpy.ops.extensions.package_install_files(
                filepath=ours, repo=REPO, enable_on_install=True
            )
        except (RuntimeError, TypeError, AttributeError) as e:
            print("Open in Blender: the add-on could not be installed:", e, file=sys.stderr)
        names = installed()
        return bool(names) and (version_of(names[0]) or ()) >= (our_version() or ())

    def plan_here():
        """The plan of Drift's link file in what is open: the .blend that follows the drawing has
        it already."""
        want = os.path.normpath(os.path.abspath(path))

        def follows(obj):
            try:
                there = os.path.normpath(bpy.path.abspath(obj["drift_source"]))
            except (KeyError, TypeError):
                return False
            return obj.get("drift_part") == "root" and there == want and obj.library is None

        return next((o for o in bpy.data.objects if follows(o)), None)

    def import_plan():
        """Import the plan, or go on with the one that is here. What to tell the user, when it
        can't be."""
        if bpy.app.version < OLDEST:
            return [
                "This is Blender {}. Drift needs 5.0 or later.".format(bpy.app.version_string),
                "Choose another in Drift: Edit → Preferences → General → Blender.",
            ]
        # (Kept up to date without asking: installing it was the asking.)
        if wanting() == "update":
            install_ours()
        names = installed()
        if not names:
            return ["The Drift add-on isn't installed.", *install]
        # (Turned off, it is turned on for this session alone: the preferences stay as they are.)
        on = addon_utils.check(names[0])[1] or addon_utils.enable(names[0], persistent=True)
        if not on:
            return ["The Drift add-on could not be turned on.", *install]
        if not reads_links():
            return ["The Drift add-on is too old to open plans.", *install]
        root = plan_here()
        if root is None:
            try:
                bpy.ops.import_curve.drift_profiles(filepath=path)
            except RuntimeError as e:
                said = [line.strip() for line in str(e).splitlines() if line.strip()]
                if len(said) > 3:
                    # A fault of the add-on's, with where it was: what it was comes last.
                    said = [line for line in said if not line.startswith("Location:")]
                    said = ["The plan could not be imported.", said[-1]]
                return said
            root = plan_here()
        else:
            # The .blend's own plan, as it was left: only that it follows Drift again.
            for scene in root.users_scene:
                if "drift_auto_reload" in scene.bl_rna.properties:
                    scene.drift_auto_reload = True
        if root is not None:
            # Whether Drift draws views from the model: the add-on sends one by itself then.
            if wants_model:
                root["drift_model_wanted"] = True
            elif "drift_model_wanted" in root:
                del root["drift_model_wanted"]
        return []

    def reads_links():
        """Whether the add-on that is on knows link files: its file browser shows them."""
        try:
            kind = bpy.ops.import_curve.drift_profiles.get_rna_type()
        except KeyError:
            return False
        shown = kind.properties.get("filter_glob")
        return shown is not None and "link.json" in shown.default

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

    class DRIFT_OT_open_install(bpy.types.Operator):
        """Install the add-on that Drift's plans need, from Drift itself"""

        bl_idname = "drift.open_install"
        bl_label = "Open in Blender, from Drift"
        bl_options = {"INTERNAL"}

        def invoke(self, context, _event):
            return context.window_manager.invoke_props_dialog(
                self, width=460, confirm_text="Install"
            )

        def draw(self, _context):
            for line in (
                "Drift's add-on isn't in this Blender yet. Install it?",
                "Drift keeps it up to date from then on.",
            ):
                self.layout.label(text=line, translate=False)

        def execute(self, _context):
            install_ours()
            # (Once this is done with: what comes next may have a message of its own.)
            bpy.app.timers.register(when_shown, first_interval=0.1)
            return {"FINISHED"}

    def remember_drift():
        """Note which Drift this is, among Blender's settings: see the add-on's ``source``."""
        import json

        if not drift or not os.path.isabs(drift):
            return
        try:
            note = os.path.join(bpy.utils.user_resource("CONFIG"), "drift.json")
            with open(note, "w", encoding="utf-8", newline="\n") as f:
                json.dump({"program": drift}, f)
        except (OSError, TypeError):
            pass

    asked = []

    def run():
        remember_drift()
        # Nothing is installed without a yes, asked for once: after a no nothing more is done, and
        # where installing fails the message says how to do it by hand. (Without a window there is
        # nobody to ask, and nobody but a test to have started it so.)
        if not asked and wanting() == "install":
            asked.append(True)
            if not bpy.app.background:
                bpy.utils.register_class(DRIFT_OT_open_install)
                bpy.ops.drift.open_install("INVOKE_DEFAULT")
                return
            install_ours()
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
