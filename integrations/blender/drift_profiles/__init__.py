# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Christopher Lange
#
# This add-on is free software under the GNU General Public License, version 3 or later
# (see LICENSE). It only reads the files Drift writes for it, and writes models for Drift to read;
# Drift itself is a separate program under its own licence.
"""Drift in Blender: profiles and whole plans drawn in Drift, updated as Drift changes them.

Profiles: in Drift, mark a block as a Blender profile, and its curves are kept beside the
drawing as ``<name>.drift-profiles.json``. Import the drawing here (File → Import → Drift, or drop
it on the 3D view), and sweep or lathe with them from the 3D view's Drift tab.

Plans: in Drift, choose File → Export → Link to Blender, and the drawing is kept beside itself
as ``<name>.drift-link.json``. Imported here, its walls stand up with their openings cut, and
its block copies can show models of your own. The model can go back, as ``<name>.drift-model.obj``,
for Drift to draw sections and elevations from.

What is imported follows Drift's changes in place, until that is paused in the Drift tab's menu.
Each save of a .blend with a plan says beside the drawing which .blend it is
(``<name>.drift-blend.json``), for Drift's Open in Blender to open that one again, and not while it is open here.
"""

from . import ui


def register():
    ui.register()


def unregister():
    ui.unregister()
