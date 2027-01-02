//! The canvas: pointer input, camera, and painting geometry and overlays.

use crate::*;
use drift_edit::editor::Steer;
use drift_edit::picks::BoxMode;

/// How near a press counts as on an extension line's grip (points).
const EXTENSION_GRIP_REACH: f32 = 6.0;

/// The canvas's annotations as laid out before a frame's input.
struct CanvasAnnotations {
    dims: Vec<DimLayout>,
    glyphs: Vec<annotations::GlyphLayout>,
    /// The handles the glyphs were kept clear of, and the glyphs before that.
    glyph_handles: Vec<egui::Rect>,
    glyphs_laid_out: Option<Vec<annotations::GlyphLayout>>,
    notes: Vec<crate::notes::NoteLayout>,
    temps: Vec<super::temp_dims_ui::TempLayout>,
}

/// The laid-out annotations that pick: all of them, or only those of the group or block
/// open for editing.
struct AnnotationPicks<'a> {
    dims: std::borrow::Cow<'a, [DimLayout]>,
    glyphs: std::borrow::Cow<'a, [annotations::GlyphLayout]>,
    notes: std::borrow::Cow<'a, [crate::notes::NoteLayout]>,
}

/// An in-place value field, drawn this frame: a text field centred on `at`, in an area of its
/// own above everything (ids `name` and `name`_field). `focus`: it has just opened, so it
/// takes the keyboard, with its text picked if `select_all`. `below` draws what goes under
/// the field, in the same area. Returns whether Enter and Esc were pressed, and whether the
/// pointer was pressed outside the area; what those do is the caller's.
pub(crate) fn value_field(
    ctx: &egui::Context,
    name: &str,
    at: egui::Pos2,
    text: &mut String,
    focus: bool,
    select_all: bool,
    below: impl FnOnce(&mut egui::Ui),
) -> (bool, bool, bool) {
    let field = egui::Id::new(format!("{name}_field"));
    let area = egui::Area::new(egui::Id::new(name))
        .fixed_pos(at - egui::vec2(45.0, 11.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .id(field)
                    .desired_width(90.0)
                    .horizontal_align(egui::Align::Center),
            );
            if focus {
                response.request_focus();
                if select_all && let Some(mut state) = egui::TextEdit::load_state(ctx, field) {
                    let all = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(text.chars().count()),
                    );
                    state.cursor.set_char_range(Some(all));
                    state.store(ctx, field);
                }
            }
            below(ui);
        });
    ctx.input(|i| {
        (
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p)),
        )
    })
}

impl DriftApp {
    /// The grid setting: Auto, or the fixed spacing and divisions.
    pub(crate) fn grid_spec(&self) -> drift_render::GridSpec {
        if self.grid_fixed {
            drift_render::GridSpec::Fixed {
                spacing: self.grid_spacing,
                divisions: self.grid_divisions,
            }
        } else {
            drift_render::GridSpec::Auto
        }
    }

    /// The grid as drawn now (snap and nudges follow its minor step).
    pub(crate) fn grid(&self) -> drift_render::GridInfo {
        drift_render::grid_info_for(&self.drawing.view.camera, self.imperial(), self.grid_spec())
    }

    /// Set the fixed grid's spacing from typed text (`600`, `1'`, `3.6 m`; a bare number is
    /// in the drawing's length unit). False if the text isn't a positive length.
    pub(crate) fn set_grid_spacing(&mut self, text: &str) -> bool {
        let none = |_: &str| None;
        let unit = self.drawing.editor.doc.units().length;
        match drift_core::expr::evaluate_input(text, drift_core::Kind::Length, unit, &none) {
            Ok(r) if r.value > 1e-6 && r.value.is_finite() => {
                self.grid_spacing = r.value;
                self.grid_spacing_text = r.text;
                true
            }
            _ => false,
        }
    }

    /// The grid's spacing as view preferences (#506). The typed text holds no `;`.
    pub(crate) fn grid_prefs(&self) -> [String; 4] {
        [
            format!("gfixed={}", u8::from(self.grid_fixed)),
            format!("gspace={}", self.grid_spacing),
            format!("gdiv={}", self.grid_divisions),
            format!("gtext={}", self.grid_spacing_text.replace(';', "")),
        ]
    }

    /// Read one of [`Self::grid_prefs`]; false for another key.
    pub(crate) fn apply_grid_pref(&mut self, key: &str, value: &str) -> bool {
        match key {
            "gfixed" => self.grid_fixed = value == "1",
            "gspace" => {
                if let Ok(v) = value.parse::<f64>()
                    && v.is_finite()
                    && v > 0.0
                {
                    self.grid_spacing = v;
                }
            }
            "gdiv" => {
                if let Ok(n) = value.parse::<u32>()
                    && (1..=1000).contains(&n)
                {
                    self.grid_divisions = n;
                }
            }
            "gtext" => self.grid_spacing_text = value.to_string(),
            _ => return false,
        }
        true
    }

    /// A plain Select click at `at` on an annotation (a dimension, relation or note): whether
    /// it goes on to the next of what is under the pointer there, for the select tool to
    /// pick, rather than picking the annotation (click again to pick the next; see
    /// [`drift_edit::pick_cycle`]).
    pub(crate) fn click_past_annotation(&mut self, map: &ScreenMap, at: egui::Pos2) -> bool {
        let p = Pointer::new(
            map.to_world(at),
            PICK_RADIUS / self.drawing.view.camera.scale,
        );
        if !drift_edit::tools::click_past_annotation(&mut self.drawing.editor, &p) {
            return false;
        }
        self.drawing.selected_constraint = None;
        true
    }

    pub(crate) fn make_pointer(&self, map: &ScreenMap, pos: egui::Pos2, snap: bool) -> Pointer {
        let raw = map.to_world(pos);
        let mut pointer = Pointer::new(raw, PICK_RADIUS / self.drawing.view.camera.scale);
        pointer.turn = self.drawing.view.camera.turn;
        pointer.relations = self.drawing.editor.prefs.auto_relations;
        pointer.units = self.drawing.editor.doc.units();
        pointer.alt = !snap;
        (pointer.shift, pointer.command) = self.drawing.view.keys_held;
        // Ctrl flips Auto merge for this drop or click.
        pointer.merge = self.drawing.editor.prefs.auto_merge != pointer.command;
        pointer.round_scale = self.round_scale;
        pointer.angle_step = self.angle_snap.filter(|_| snap);
        pointer.directions = self.smart_guides.points_on();
        if snap && self.tool.wants_snap() {
            let options = SnapOptions {
                tolerance: pointer.tolerance,
                grid: self.grid_snap.then(|| self.grid().minor),
                from: self.tool.snap_from(),
            };
            let ed = &self.drawing.editor;
            let tool = &self.tool;
            let snap_at = |at: DVec2, options: SnapOptions| {
                ed.snap_excluding(
                    at,
                    options,
                    |id| tool.snap_excludes(ed, id),
                    |copy| tool.snap_excludes_copy(copy),
                )
            };
            pointer.snap = snap_at(raw, options);
            // While moving or turning, last frame's snap holds against a new one for a little
            // way (#498), so a drag along the grid past a vertex doesn't flicker between them.
            // It holds only while it is still there to snap to: the same snap, found again at
            // its own spot.
            if tool.kind() == ToolKind::Select
                && let Some(prev) = self.drawing.view.pointer.and_then(|p| p.snap)
                && drift_geom::snap_holds(prev, pointer.snap, raw, pointer.tolerance)
                && let Some(again) = snap_at(
                    prev.at,
                    SnapOptions {
                        tolerance: pointer.tolerance * 1e-3,
                        ..options
                    },
                )
                && again.kind == prev.kind
                && again.at.distance(prev.at) <= pointer.tolerance * 1e-3
            {
                pointer.snap = Some(again);
            }
            // The points guides start from: none that something moving with the drag is at, or
            // was (#498).
            let tol = pointer.tolerance * 1e-3;
            let sources = self.drawing.guide_sources.iter();
            let on = self.smart_guides.points_on();
            let drawn = tool.guide_points(ed).into_iter().flatten().filter(|_| on);
            let from = sources
                .filter(|s| !s.entity.is_some_and(|id| tool.snap_excludes(ed, id)))
                .map(|s| s.at)
                .chain(drawn)
                .filter(|q| !tool.guide_excludes(ed, *q, tol));
            for (slot, q) in pointer.sources.iter_mut().zip(from) {
                *slot = Some(q);
            }
            let lines = self.drawing.guide_sources.lines();
            let still = lines.filter(|l| !l.entity.is_some_and(|id| tool.snap_excludes(ed, id)));
            for (slot, l) in pointer.lines.iter_mut().zip(still) {
                // (What a wall or an offset makes takes no relation.)
                *slot = Some(drift_edit::guides::LineSource {
                    entity: l.entity.filter(|id| !ed.is_made(*id)),
                    ..*l
                });
            }
            pointer.hold(self.drawing.view.pointer);
            pointer.line_up = self.smart_guides.objects_on();
            pointer.keep_direction = self.smart_guides.points_on();
            drift_edit::guides::decide(&mut pointer, tool.as_ref(), ed, options.grid);
        } else if snap {
            self.tool.refine_pointer(&mut pointer);
        }
        pointer
    }

    /// The canvas as it was last laid out.
    pub(crate) fn canvas_map(&self) -> ScreenMap {
        ScreenMap {
            rect: self.drawing.view.canvas_rect,
            camera: self.drawing.view.camera,
        }
    }

    /// Where dimensions and notes go on the canvas `map`: at print size for the annotation
    /// scale, kept to a size that reads on the model (#426). A view worked in on its sheet is
    /// paper: there they are at print size at any zoom.
    pub(crate) fn anno_space(&self, map: &ScreenMap) -> annotations::AnnoSpace {
        let style = self.drawing.editor.doc.draft_style();
        let mut space = if self.in_view() {
            annotations::AnnoSpace::print(map, style.scale)
        } else {
            annotations::AnnoSpace::canvas(map, style.scale, style.text_height)
        };
        // (A view worked in on its sheet is paper, which carries no editing marks.)
        space.formula_marks = !self.in_view();
        // Inside a view, its crop.
        let entered = self.entered_placed();
        space.window = entered.map(|v| annotations::Window {
            crop: v.crop(),
            round: v.is_round(),
        });
        space
    }

    /// Draw as bars the labels that have no room at the size they are shown at, but for those
    /// picked, pointed at or dragged.
    pub(crate) fn mark_bars(
        &self,
        map: &ScreenMap,
        dims: &mut [DimLayout],
        notes: &mut [crate::notes::NoteLayout],
    ) {
        crate::anno_crowding::mark_bars(&self.anno_space(map), dims, notes);
        let d = &self.drawing;
        for l in dims.iter_mut().filter(|l| l.bar) {
            l.bar = !l.id.is_some_and(|id| {
                d.hovered_constraint == Some(id)
                    || d.label_drag.is_some_and(|g| g.0 == id)
                    || self.annotation_picked(drift_core::AnnotationRef::Dimension(id))
            }) && !(l.property.is_some()
                && d.property_edit.as_ref().map(|e| e.0) == l.property);
        }
        for l in notes.iter_mut().filter(|l| l.bar) {
            l.bar = d.editor.hovered_annotation != Some(l.id)
                && d.note_drag.is_none_or(|g| g.0 != l.id)
                && !self.mark_in_hand(l.id)
                && !self.annotation_picked(drift_core::AnnotationRef::Annotation(l.id));
        }
    }

    /// Whether the drawing's dimensions and notes, at print size, would be too small to read
    /// (under [`annotations::GREEK_PT`]) with the whole drawing in a canvas `size` points big:
    /// the drawing scale likely doesn't suit it (most often a plan left at the default 1:1).
    pub(crate) fn scale_too_small(&self, size: egui::Vec2) -> bool {
        let doc = &self.drawing.editor.doc;
        let annotated =
            doc.constraints().any(|(_, c)| c.is_dimension()) || doc.annotations().next().is_some();
        if !self.show_dimensions || !annotated {
            return false;
        }
        let extent = self.fit_bounds().size().max_element();
        if !(extent.is_finite() && extent > 0.0) {
            return false;
        }
        let style = doc.draft_style();
        // Points per world mm with the drawing fitted, then the text's size there.
        let fit = f64::from(size.x.min(size.y)) / extent;
        let paper = f64::from(annotations::paper_font(style.text_height));
        let shown = paper * style.scale * fit / f64::from(annotations::PT_PER_MM);
        shown < f64::from(annotations::GREEK_PT)
    }

    /// A hint at the canvas's foot while [`Self::scale_too_small`]: the drawing scale to set,
    /// and a button to Drawing settings. Closed, it stays closed for this drawing.
    pub(crate) fn scale_hint(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        if self.drawing.scale_hint_closed {
            return;
        }
        // Asked again only when what it depends on changes (not as geometry moves).
        let doc = &self.drawing.editor.doc;
        let key = [
            doc.structure(),
            doc.draft_style().scale.to_bits(),
            u64::from(self.show_dimensions),
            u64::from(rect.width().to_bits()),
            u64::from(rect.height().to_bits()),
        ];
        let too_small = match self.drawing.scale_hint_seen {
            Some((seen, answer)) if seen == key => answer,
            _ => {
                let answer = self.scale_too_small(rect.size());
                self.drawing.scale_hint_seen = Some((key, answer));
                answer
            }
        };
        if !too_small {
            return;
        }
        let doc = &self.drawing.editor.doc;
        let now = doc.draft_style().scale;
        let scale = drift_core::sheets::scale_label(now, self.imperial());
        // The scale the sheets' views all share, offered in one click (#367).
        let shared = doc
            .sheets_shared_scale()
            .filter(|n| !crate::app::scale_menu::same_scale(*n, now));
        egui::Area::new(egui::Id::new("scale_hint"))
            .fixed_pos(rect.left_bottom() + egui::vec2(12.0, -48.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Annotations print at {scale}: too small for a drawing this size."
                        ));
                        if let Some(n) = shared {
                            let label = drift_core::sheets::scale_label(n, self.imperial());
                            if ui
                                .button(format!("Set to {label} (the scale its sheets use)"))
                                .on_hover_text(
                                    "Every view on the drawing's sheets is at this scale",
                                )
                                .clicked()
                            {
                                let ed = &mut self.drawing.editor;
                                let style = ed.doc.draft_style();
                                ed.doc.begin();
                                ed.doc
                                    .set_draft_style(drift_core::DraftStyle { scale: n, ..style });
                                ed.commit("Drafting style");
                                self.drawing.scale_hint_closed = true;
                            }
                        }
                        if ui
                            .button("Set annotation scale…")
                            .on_hover_text("Drawing settings → Drafting → Annotation scale")
                            .clicked()
                        {
                            self.open_drawing_settings_at(
                                ui.ctx(),
                                crate::app::start_ui::DrawingPage::Drafting,
                            );
                            self.drawing.scale_hint_closed = true;
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text("Don't show this again for this drawing")
                            .clicked()
                        {
                            self.drawing.scale_hint_closed = true;
                        }
                    });
                });
            });
    }

    /// What tells apart the model's dimensions that aren't drawn as one chain though they
    /// line up in one style: whether driven, their own colour, whether shown.
    pub(crate) fn chain_key(doc: &drift_core::Document, l: &DimLayout) -> impl PartialEq + use<> {
        let r = l.id.map(drift_core::AnnotationRef::Dimension);
        (
            l.driven,
            r.and_then(|r| doc.style_override(r).color),
            r.is_none_or(|r| doc.shown(r).canvas),
        )
    }

    pub(crate) fn layout_dimensions(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
    ) -> Vec<DimLayout> {
        self.layout_dimensions_in(&self.drawing.editor.doc, painter, map)
    }

    /// The dimensions laid out on `doc`: the drawing's own, or a solve's frame part-way into
    /// place (#514), which is only drawn.
    fn layout_dimensions_in(
        &self,
        doc: &drift_core::Document,
        painter: &egui::Painter,
        map: &ScreenMap,
    ) -> Vec<DimLayout> {
        let space = self.anno_space(map);
        let mut out: Vec<DimLayout> = doc
            .constraints()
            .filter(|(id, c)| {
                c.is_dimension() && self.on_canvas(drift_core::AnnotationRef::Dimension(*id))
            })
            .filter_map(|(id, c)| {
                space.layout_dimension(painter, doc, Some(id), c, space.placement(doc, id))
            })
            .collect();
        // Walls' thickness dimensions (drawn as a dimension between the faces), and
        // offsets' distances (between the source and the offset).
        if self.show_dimensions {
            for (q, d) in doc.property_dims() {
                let layout = if let Some((c, at)) = drift_edit::walls::thickness_dimension(doc, d) {
                    space.layout_dimension(painter, doc, None, &c, Some(at))
                } else if let Some(gap) = drift_edit::offsets::distance_dimension(doc, d) {
                    space.layout_gap(painter, doc, &gap)
                } else if let Some(gap) = drift_edit::array_dims::row_dimension(doc, d) {
                    space.layout_gap(painter, doc, &gap)
                } else if let Some(sweep) = drift_edit::array_dims::ring_dimension(doc, d) {
                    space.layout_sweep(painter, doc, &sweep)
                } else {
                    None
                };
                out.extend(layout.map(|mut l| {
                    l.property = Some(q);
                    l
                }));
            }
        }
        // Dimensions on one line drawn as one chain (#781), among those drawn alike.
        crate::dim_merge::merge_lined_up(&mut out, |_, l| Self::chain_key(doc, l));
        out
    }

    /// The dimensions and annotations in a selection box just made (as they are drawn).
    fn take_box_pick(
        &mut self,
        map: &ScreenMap,
        dims: &[DimLayout],
        notes: &[crate::notes::NoteLayout],
    ) {
        let Some(b) = self.drawing.editor.out.box_pick.take() else {
            return;
        };
        if b.mode == BoxMode::Replace {
            // (The tool cleared the editor's picks.)
            self.drawing.selected_constraint = None;
            self.drawing.selected_leader = None;
        }
        if !self.drawing.editor.prefs.pick_filter.annotations() {
            return;
        }
        let r = egui::Rect::from_two_pos(map.to_screen(b.rect.min), map.to_screen(b.rect.max));
        // A lasso, on screen as the labels are laid out.
        let lasso = b.lasso.as_ref().and_then(|points| {
            let on_screen: Vec<drift_core::DVec2> = points
                .iter()
                .map(|p| {
                    let s = map.to_screen(*p);
                    drift_core::DVec2::new(f64::from(s.x), f64::from(s.y))
                })
                .collect();
            drift_geom::Lasso::new(&on_screen)
        });
        if b.lasso.is_some() && lasso.is_none() {
            return;
        }
        let area = match &lasso {
            Some(l) => crate::picks::Area::Lasso(l),
            None => crate::picks::Area::Rect(r),
        };
        let mut seen = std::collections::HashSet::new();
        let found: Vec<drift_core::AnnotationRef> = dims
            .iter()
            .filter(|d| crate::picks::dimension_in(d, area, b.crossing))
            .filter_map(|d| d.id.map(drift_core::AnnotationRef::Dimension))
            .chain(
                notes
                    .iter()
                    .filter(|l| crate::picks::note_in(l, area, b.crossing))
                    .map(|l| drift_core::AnnotationRef::Annotation(l.id)),
            )
            .filter(|f| seen.insert(*f))
            .collect();
        // (What was picked before the box: letting one go can make another the primary.)
        let (picked, rest): (Vec<_>, Vec<_>) =
            found.into_iter().partition(|f| self.annotation_picked(*f));
        if b.mode == BoxMode::Toggle {
            self.unpick_annotations(&picked);
        }
        for f in rest {
            // The first becomes the primary pick, as with Shift+click.
            self.toggle_annotation_pick(f);
        }
    }

    /// The relation symbols the canvas shows, where they are first laid out (before any are
    /// pushed off the transform handles): none, those of what is picked, or all.
    pub(crate) fn relation_glyphs(&self, map: &ScreenMap) -> Vec<annotations::GlyphLayout> {
        self.relation_glyphs_of(None, map)
    }

    /// The relation symbols laid out on `doc` (see [`Self::layout_dimensions_in`]).
    fn relation_glyphs_in(
        &self,
        doc: &drift_core::Document,
        map: &ScreenMap,
    ) -> Vec<annotations::GlyphLayout> {
        self.relation_glyphs_of(Some(doc), map)
    }

    /// The relation symbols laid out on the drawing, kept from frame to frame (see
    /// [`annotations::GlyphCache`]), or on `eased` (the drawing part-way through a solve's
    /// animation, a new one each frame) afresh.
    fn relation_glyphs_of(
        &self,
        eased: Option<&drift_core::Document>,
        map: &ScreenMap,
    ) -> Vec<annotations::GlyphLayout> {
        // (What "Why won't this move?" lights up shows whatever the setting.)
        let lit = self.why_lit();
        if self.show_relations == ShowRelations::Off && lit.is_empty() {
            return Vec::new();
        }
        let ed = &self.drawing.editor;
        let doc = eased.unwrap_or(&ed.doc);
        let layout = |last: &dyn Fn(&drift_core::Constraint) -> bool| match eased {
            None => self.drawing.glyph_cache.borrow_mut().layout(doc, map, last),
            Some(doc) => annotations::layout_glyphs_last(doc, map, last),
        };
        // Not on walls' centrelines unless the wall is picked. Every centreline symbol is laid
        // out after the rest, picked or not, so picking a wall moves no other symbol. A drawing
        // with no walls skips all this (it runs every frame, and listing a relation's
        // entities allocates).
        let mut glyphs = if ed.doc.has_walls() {
            let owners = ed.wall_owners();
            let on_centreline = |c: &drift_core::Constraint| {
                c.entities()
                    .any(|e| matches!(owners.of.get(&e), Some(drift_core::walls::Owner::Centre(_))))
            };
            let mut glyphs = layout(&on_centreline);
            let hidden = ed.unpicked_centrelines();
            if !hidden.is_empty() {
                glyphs.retain(|g| {
                    doc.constraint(g.id)
                        .is_none_or(|c| !c.entities().any(|e| hidden.contains(&e)))
                });
            }
            glyphs
        } else {
            layout(&|_| false)
        };
        // Picked only: the relations on the picked curves and their points, each on everything
        // it holds (so both lines of a parallel pair), and a picked relation itself. They stay
        // where they are laid out among all of them, so none moves as the picks change.
        if self.show_relations == ShowRelations::Picked {
            let mut shown = ed.selection_constraints().0;
            shown.extend(self.drawing.selected_constraint);
            shown.extend(lit.iter().copied());
            glyphs.retain(|g| shown.contains(&g.id));
        } else if self.show_relations == ShowRelations::Off {
            glyphs.retain(|g| lit.contains(&g.id));
        }
        glyphs
    }

    /// Hover, pick, drag and double-click dimensions and relation glyphs. Returns true if the
    /// pointer input was used here (so the tool shouldn't see it).
    pub(crate) fn annotation_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        dims: &[DimLayout],
        glyphs: &[annotations::GlyphLayout],
        pos: Option<egui::Pos2>,
    ) -> bool {
        let idle = self.tool.kind() == ToolKind::Select && !self.tool.is_busy();
        // Dimensions can be picked and edited between dimensions too (the text is no use to
        // the dimension tool, which picks geometry).
        let annotating = idle || (self.tool.kind() == ToolKind::Dimension && !self.tool.is_busy());
        // The select tool's filter: dimensions with Annotations (or All), relations with the
        // geometry filters.
        let filter = self.drawing.editor.prefs.pick_filter;
        let select = self.tool.kind() == ToolKind::Select;
        let (dims_ok, glyphs_ok) = (
            !select || filter.annotations(),
            !select || filter.geometry(),
        );
        // Anywhere on a dimension's text, with a little to spare around it.
        let dim_at = |p: egui::Pos2| {
            dims.iter()
                .rev()
                .filter(|_| dims_ok)
                .find(|d| d.label_rect().expand(annotations::TEXT_REACH).contains(p))
        };
        // Its text, or near one of its extension lines (as near as a curve picks, #533). Only
        // the text drags the label; a press on an extension line is left to the tool.
        // A point under the pointer comes before an extension line (which starts close by its
        // measured point).
        let reach = crate::PICK_RADIUS as f32;
        // (Looked up now, for where the pointer is and where a click lands, before the
        // editor changes below.)
        let points_under: Vec<egui::Pos2> = {
            let ed = &self.drawing.editor;
            let scale = self.drawing.view.camera.scale;
            [pos, release_pos(ui, PointerButton::Primary)]
                .into_iter()
                .flatten()
                .filter(|p| {
                    let pointer = Pointer::new(map.to_world(*p), crate::PICK_RADIUS / scale);
                    drift_edit::tools::point_under(ed, &pointer)
                })
                .collect()
        };
        // A note or mark under the pointer comes first too (it was looked for before this).
        let note_under = self.drawing.editor.hovered_annotation.is_some();
        let point_under = |p: egui::Pos2| note_under || points_under.contains(&p);
        // On a linear dimension's line (its text aside): dragging there moves the line (#780).
        let line_at = |p: egui::Pos2| {
            dims.iter()
                .filter(|_| !point_under(p))
                .rev()
                .filter(|_| dims_ok)
                .find(|d| d.line_hit(p, reach))
        };
        let dim_or_extension_at = |p: egui::Pos2| {
            dim_at(p).or_else(|| line_at(p)).or_else(|| {
                dims.iter()
                    .filter(|_| !point_under(p))
                    .rev()
                    .filter(|_| dims_ok)
                    .find(|d| d.extension_hit(p, reach))
            })
        };
        let glyph_at = |p: egui::Pos2| {
            glyphs
                .iter()
                .rev()
                .filter(|_| glyphs_ok)
                .find(|g| g.rect.contains(p))
        };
        let hit = |p: egui::Pos2| {
            dim_or_extension_at(p)
                .and_then(|d| d.id)
                .or_else(|| glyph_at(p).map(|g| g.id))
        };

        self.drawing.hovered_constraint = if let Some(prompt) = &self.drawing.swap_prompt {
            // The dimension a swap would make a reference shows as hovered while it is asked.
            prompt.candidates.get(prompt.pick).copied()
        } else if annotating && self.drawing.label_drag.is_none() {
            pos.and_then(hit)
        } else {
            None
        };

        // The grips at the starts of the picked dimension's extension lines.
        let picked = self.drawing.selected_constraint;
        let grip_at = |p: egui::Pos2| -> Option<(ConstraintId, usize, DVec2, DVec2)> {
            let id = picked?;
            let dim = dims.iter().find(|d| d.id == Some(id))?;
            dim.shape
                .extension_grips()
                .into_iter()
                .find(|(_, at, ..)| at.distance(p) <= EXTENSION_GRIP_REACH)
                .map(|(end, _, from, out)| (id, end, from, out))
        };
        // Dragging one: the extension line starts where it is dropped (along its line).
        if idle
            && self.drawing.ext_drag.is_none()
            && self.drawing.label_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some((id, end, ..)) = grip_at(origin)
        {
            self.drawing.ext_drag = Some((id, end));
            self.drawing.editor.doc.begin();
        }
        if let Some((id, end)) = self.drawing.ext_drag {
            let t = response.interact_pointer_pos().and_then(|p| {
                dims.iter()
                    .find(|d| d.id == Some(id))
                    .and_then(|d| d.shape.extension_grips().into_iter().find(|g| g.0 == end))
                    .map(|(_, _, from, out)| (map.to_world(p) - from).dot(out))
            });
            let done = !response.dragged_by(PointerButton::Primary);
            let ok = self.guarded("while moving the extension line", |app| {
                if let Some(t) = t {
                    let _ = app.drawing.editor.doc.set_extension_start(id, end, Some(t));
                }
                if done {
                    app.drawing.editor.commit("Move extension line");
                }
            });
            if done || ok.is_none() {
                self.drawing.ext_drag = None;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return true;
        }
        if idle && pos.and_then(grip_at).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // Dragging a dimension label or line: with the Dimension tool too, between
        // dimensions, so a row just placed can be moved (#782).
        // (An array row's, by its label or its line: the line goes along.)
        if annotating
            && self.drawing.label_drag.is_none()
            && self.drawing.array_dim_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(dim) = dim_at(origin).or_else(|| line_at(origin))
            && let Some(q) = dim.property
            && let Some(d) = self.drawing.editor.doc.property_dim(q).copied()
            && let Some(label) = drift_edit::array_dims::label_at(&self.drawing.editor.doc, &d)
        {
            self.drawing.array_dim_drag = Some((q, map.to_world(origin) - label));
            self.drawing.editor.doc.begin();
        }
        if let Some((q, grab)) = self.drawing.array_dim_drag {
            let at = response.interact_pointer_pos().map(|p| map.to_world(p));
            let done = !response.dragged_by(PointerButton::Primary);
            let ok = self.guarded("while moving the dimension", |app| {
                if let Some(at) = at {
                    app.drawing.editor.place_array_dimension(q, at - grab);
                }
                if done {
                    app.drawing.editor.commit("Move dimension");
                }
            });
            if done || ok.is_none() {
                self.drawing.array_dim_drag = None;
            }
            return true;
        }
        if annotating
            && self.drawing.label_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some((dim, on_line)) = dim_at(origin)
                .map(|d| (d, false))
                .or_else(|| line_at(origin).map(|d| (d, true)))
            && let Some(id) = dim.id
        {
            // Where each dimension's label offset is now (world mm from its anchor).
            let space = self.anno_space(map);
            let offset_of = |id: ConstraintId| {
                let doc = &self.drawing.editor.doc;
                let c = doc.constraint(id)?;
                Some(
                    space
                        .placement(doc, id)
                        .unwrap_or_else(|| space.default_offset(doc, c)),
                )
            };
            // By its line, a picked dimension moves the others picked with it: a row just
            // placed, or any picked together (#782).
            self.drawing.row_drag = Vec::new();
            if on_line && self.annotation_picked(drift_core::AnnotationRef::Dimension(id)) {
                let others: Vec<(ConstraintId, DVec2)> = self
                    .picked_annotations()
                    .into_iter()
                    .filter_map(|r| match r {
                        drift_core::AnnotationRef::Dimension(o) if o != id => {
                            Some((o, offset_of(o)?))
                        }
                        _ => None,
                    })
                    .collect();
                if !others.is_empty()
                    && let Some(start) = offset_of(id)
                {
                    self.drawing.row_drag = std::iter::once((id, start)).chain(others).collect();
                }
            }
            let grab = if on_line {
                // The line moves with the pointer, from where the label's place is now.
                let doc = &self.drawing.editor.doc;
                let place = doc.constraint(id).and_then(|c| {
                    Some(drift_edit::labels::dimension_anchor(doc, c)? + offset_of(id)?)
                });
                place.map_or(DVec2::ZERO, |p| map.to_world(origin) - p)
            } else if matches!(dim.shape, annotations::DimShape::Linear { .. }) {
                // A linear dimension's label moves alone, by its text's middle (#780).
                map.to_world(origin) - map.to_world(dim.text_rect.center())
            } else {
                // From where the number is drawn (it may have been centred, or moved outside
                // a tight dimension), so it doesn't jump as the drag begins.
                map.to_world(origin) - map.to_world(dim.handle)
            };
            self.drawing.label_drag = Some((id, grab, on_line));
            self.drawing.selected_constraint = Some(id);
            self.drawing.editor.doc.begin();
        }
        if let Some((id, grab, on_line)) = self.drawing.label_drag {
            let at = response.interact_pointer_pos().map(|p| map.to_world(p));
            // Ctrl places freely.
            let free = ui.input(|i| i.modifiers.command);
            let done = !response.dragged_by(PointerButton::Primary);
            // A linear dimension's label moves alone (#780): off its line where it is pulled
            // clear, else along it.
            let line = dims
                .iter()
                .find(|d| d.id == Some(id))
                .and_then(|d| match &d.shape {
                    annotations::DimShape::Linear { d: line, .. } => Some((*line, d.snap_band())),
                    _ => None,
                })
                .filter(|_| !on_line);
            if let (Some((line, band)), Some(at)) = (line, at) {
                let space = self.anno_space(map);
                let ok = self.guarded("while moving the dimension's label", |app| {
                    let label = map.to_screen(at - grab);
                    let u = (line[1] - line[0]).normalized();
                    let across = (label - line[0]).dot(u.rot90());
                    let doc = &mut app.drawing.editor.doc;
                    if across.abs() <= band {
                        // On the line: slid along it, the line where it is.
                        let foot = line[0] + u * (label - line[0]).dot(u);
                        if let Some(c) = doc.constraint(id).copied()
                            && let Some(anchor) = drift_edit::labels::dimension_anchor(doc, &c)
                        {
                            let _ = doc.set_label_spot(id, None);
                            app.drawing
                                .editor
                                .place_dimension(id, map.to_world(foot) - anchor);
                        }
                    } else {
                        let leader = doc.label_spot(id).is_none_or(|s| s.leader);
                        let spot = drift_core::LabelSpot {
                            at: annotations::spot_of(map, line, label) / space.world_per_paper,
                            leader,
                        };
                        let _ = doc.set_label_spot(id, Some(spot));
                    }
                    #[cfg(test)]
                    if crate::app::guard::PANIC_IN_DIMENSION_DRAG.get() {
                        panic!("a dimension drag's bug (injected)");
                    }
                    if done {
                        app.drawing.editor.commit("Move dimension label");
                    }
                });
                if done || ok.is_none() {
                    self.drawing.label_drag = None;
                    self.drawing.dim_guide = None;
                }
                return true;
            }
            let ok = self.guarded("while moving the dimension", |app| {
                if let (Some(at), Some(c)) = (at, app.drawing.editor.doc.constraint(id).copied())
                    && let Some(anchor) =
                        drift_edit::labels::dimension_anchor(&app.drawing.editor.doc, &c)
                {
                    let offset = at - grab - anchor;
                    let space = app.anno_space(map);
                    // Level with another dimension's line when close.
                    let (offset, guide) = if free {
                        (offset, None)
                    } else {
                        crate::app::dim_align::snap_label(
                            &app.drawing.editor.doc,
                            id,
                            &c,
                            offset,
                            &space,
                        )
                    };
                    app.drawing.dim_guide = guide;
                    app.drawing.editor.place_dimension(id, offset);
                    // The rest of the row (or of what is picked) by as much.
                    if let Some(&(_, start)) = app.drawing.row_drag.first() {
                        let by = offset - start;
                        for &(o, was) in &app.drawing.row_drag.clone()[1..] {
                            app.drawing.editor.place_dimension(o, was + by);
                        }
                    }
                    #[cfg(test)]
                    if crate::app::guard::PANIC_IN_DIMENSION_DRAG.get() {
                        panic!("a dimension drag's bug (injected)");
                    }
                }
                if done {
                    app.drawing.editor.commit("Move dimension");
                }
            });
            if done || ok.is_none() {
                self.drawing.label_drag = None;
                self.drawing.dim_guide = None;
                self.drawing.row_drag = Vec::new();
            }
            return true;
        }
        if !annotating {
            return false;
        }
        let at = release_pos(ui, PointerButton::Primary).or(pos);
        // A double-click on a grip starts its extension line automatically again; a click on
        // one keeps the dimension picked.
        if idle && let Some((id, end, ..)) = at.and_then(grip_at) {
            if self.canvas_double_clicked(response) {
                self.guarded("while resetting the extension line", |app| {
                    let ed = &mut app.drawing.editor;
                    ed.doc.begin();
                    let _ = ed.doc.set_extension_start(id, end, None);
                    ed.commit("Reset extension line");
                });
                return true;
            }
            if response.clicked_by(PointerButton::Primary) {
                return true;
            }
        }
        if self.canvas_double_clicked(response)
            && let Some(id) = at.and_then(|p| dim_at(p).and_then(|d| d.id))
        {
            self.open_dimension_edit(id);
            return true;
        }
        // A wall's thickness dimension, an offset's distance: typing into it sets that.
        if self.canvas_double_clicked(response)
            && let Some(q) = at.and_then(|p| dim_at(p).and_then(|d| d.property))
        {
            self.open_property_edit(q);
            return true;
        }
        if response.clicked_by(PointerButton::Primary) {
            let shift = crate::app::visibility_ui::shift_click(ui);
            if let Some(id) = at.and_then(hit) {
                let is_dimension = self
                    .drawing
                    .editor
                    .doc
                    .constraint(id)
                    .is_some_and(|c| c.is_dimension());
                let plain = !shift && !ui.input(|i| i.modifiers.command);
                if shift && is_dimension {
                    // Added to what is picked, geometry and all.
                    self.toggle_annotation_pick(drift_core::AnnotationRef::Dimension(id));
                } else if select
                    && plain
                    && let Some(at) = at
                    && self.click_past_annotation(map, at)
                {
                    // Clicked again: the select tool picks what's under the dimension.
                    return false;
                } else {
                    self.drawing.editor.annotation_picks.clear();
                    self.drawing.editor.selected_annotation = None;
                    self.drawing.editor.selected_texts.clear();
                    self.drawing.selected_constraint = Some(id);
                    self.drawing.editor.selection.clear();
                }
                return true;
            }
            // Shift or Ctrl adds geometry to the picked dimensions (the tool sees the click).
            if !shift && !ui.input(|i| i.modifiers.command) {
                self.drawing.selected_constraint = None;
                self.drawing.editor.annotation_picks.clear();
            }
        }
        false
    }

    /// Grips at the starts of a picked dimension's extension lines: hollow while the start is
    /// automatic, filled once it is set by hand.
    fn paint_extension_grips(
        &self,
        painter: &egui::Painter,
        dim: &DimLayout,
        id: ConstraintId,
        colors: &AnnotationColors,
    ) {
        let color = colors.selected;
        let manual = self.drawing.editor.doc.extension_starts(id);
        for (end, at, ..) in dim.shape.extension_grips() {
            let square = egui::Rect::from_center_size(at, egui::Vec2::splat(7.0));
            let fill = if manual[end].is_some() {
                color
            } else {
                colors.text_background
            };
            painter.rect_filled(square, 1.0, fill);
            painter.rect_stroke(
                square,
                1.0,
                egui::Stroke::new(1.2, color),
                egui::StrokeKind::Middle,
            );
        }
    }

    pub(crate) fn open_dimension_edit(&mut self, id: ConstraintId) {
        self.open_dimension_editor(id, true);
    }

    /// Open the in-place value editor of the model's dimension `id` on a sheet, at `at`
    /// (screen): a dimension that drives the model is set from the sheet too (#426).
    /// `extras`: with the text round the value (the model's own, seen through a view).
    pub(crate) fn open_dimension_edit_at(
        &mut self,
        id: ConstraintId,
        at: egui::Pos2,
        extras: bool,
    ) {
        self.open_dimension_editor(id, extras);
        if let Some(edit) = self.drawing.dimension_edit.as_mut() {
            edit.at = Some(at);
        }
    }

    /// Open the in-place value editor, with or without the text around the value.
    pub(crate) fn open_dimension_editor(&mut self, id: ConstraintId, extras: bool) {
        if self.drawing.editor.doc.measures_block_copy(id) {
            self.drawing.editor.out.notice = Some(
                "A dimension to a block copy only measures: edit the block to change its \
                 size, or move the copy"
                    .into(),
            );
            return;
        }
        if self.drawing.editor.doc.is_driven(id) {
            self.drawing.editor.out.notice = Some(
                "A driven dimension follows the geometry: turn off Ref in the constraint list \
                 to set its value"
                    .into(),
            );
            return;
        }
        if let Some(text) = self.drawing.editor.dimension_edit_text(id) {
            self.drawing.dimension_edit = Some(DimensionEdit {
                id,
                text,
                focus: true,
                extras,
                at: None,
            });
        }
    }

    /// Open the in-place editor of a property dimension (a wall's thickness, an offset's
    /// distance).
    pub(crate) fn open_property_edit(&mut self, q: drift_core::PropertyDimId) {
        let doc = &self.drawing.editor.doc;
        let Some(d) = doc.property_dim(q) else {
            return;
        };
        let (expr, value) = match d.target {
            drift_core::PropertyRef::WallThickness(w) => {
                let Some(wall) = doc.wall(w) else {
                    return;
                };
                (wall.thickness_expr.clone(), wall.thickness)
            }
            drift_core::PropertyRef::OffsetDistance(x) => {
                let Some(o) = doc.offset(x) else {
                    return;
                };
                (o.distance_expr.clone(), o.distance)
            }
            drift_core::PropertyRef::ArrayRow { array, across } => {
                let Some(a) = self.drawing.editor.array_row_amount(array, across) else {
                    return;
                };
                (a.expr, a.value)
            }
            drift_core::PropertyRef::ArrayAngle(array) => {
                let Some(a) = self.drawing.editor.array_row_amount(array, false) else {
                    return;
                };
                (a.expr, a.value)
            }
        };
        let angle = matches!(d.target, drift_core::PropertyRef::ArrayAngle(_));
        let text = expr.unwrap_or_else(|| {
            if angle {
                doc.units().format_angle(value)
            } else {
                doc.units().format_length(value)
            }
        });
        self.drawing.property_edit = Some((q, text, true));
    }

    /// The in-place editor of a property dimension: Enter sets the wall's thickness or the
    /// offset's distance.
    pub(crate) fn property_editor(&mut self, ctx: &egui::Context, dims: &[DimLayout], now: f64) {
        let Some((q, mut text, focus)) = self.drawing.property_edit.take() else {
            return;
        };
        let Some(at) = dims
            .iter()
            .find(|d| d.property == Some(q))
            .map(|d| d.text_rect.center())
        else {
            return;
        };
        let (enter, escape, outside) =
            value_field(ctx, "property_edit", at, &mut text, focus, false, |_| {});
        if !focus && enter {
            let target = self.drawing.editor.doc.property_dim(q).map(|d| d.target);
            let set = self.guarded("while setting the size", |app| match target {
                Some(drift_core::PropertyRef::WallThickness(w)) => {
                    app.drawing.editor.set_wall_thickness(&[w], &text)
                }
                Some(drift_core::PropertyRef::OffsetDistance(x)) => {
                    app.drawing.editor.set_offset_distance(&[x], &text)
                }
                Some(drift_core::PropertyRef::ArrayRow { array, across }) => {
                    app.drawing.editor.set_array_row(array, across, &text)
                }
                Some(drift_core::PropertyRef::ArrayAngle(array)) => {
                    app.drawing.editor.set_array_row(array, false, &text)
                }
                None => Ok(()),
            });
            if let Some(Err(e)) = set {
                self.set_status(format!("Can't use {text}: {e}"), true, now);
            }
            return;
        }
        if focus || !(escape || outside) {
            self.drawing.property_edit = Some((q, text, false));
        }
    }

    /// The in-place dimension value editor.
    pub(crate) fn dimension_editor(&mut self, ctx: &egui::Context, dims: &[DimLayout], now: f64) {
        let Some(mut edit) = self.drawing.dimension_edit.take() else {
            return;
        };
        // One opened on a sheet is closed by leaving it; one opened for the canvas waits for
        // it while a sheet is shown.
        match (edit.at.is_some(), self.drawing.view.sheet_preview) {
            (true, false) => return,
            (false, true) => {
                self.drawing.dimension_edit = Some(edit);
                return;
            }
            _ => {}
        }
        let Some(at) = edit
            .at
            .or_else(|| {
                dims.iter()
                    .find(|d| d.id == Some(edit.id))
                    .map(|d| d.text_rect.center())
            })
            .or_else(|| {
                self.drawing
                    .view
                    .pointer
                    .map(|_| self.drawing.view.canvas_rect.center())
            })
        else {
            return;
        };
        let first = edit.focus;
        // The text around the value is edited here too: before and after it, and the
        // common notes (TYP, EQ…) a click away.
        let mut note = self
            .drawing
            .editor
            .doc
            .dim_note(edit.id)
            .cloned()
            .unwrap_or_default();
        let was = note.clone();
        let extras = edit.extras;
        let (enter, escape, outside) = value_field(
            ctx,
            "dimension_edit",
            at,
            &mut edit.text,
            first,
            true,
            |ui| {
                if !extras {
                    return;
                }
                ui.add_space(2.0);
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_max_width(250.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut note.prefix)
                                    .hint_text("before")
                                    .desired_width(70.0),
                            )
                            .on_hover_text("Text before the value (4×)");
                            ui.add(
                                egui::TextEdit::singleline(&mut note.suffix)
                                    .hint_text("after")
                                    .desired_width(110.0),
                            )
                            .on_hover_text("Text after the value (THRU)");
                        });
                        super::drafting_ui::dimension_chips(ui, &mut note);
                    });
            },
        );
        edit.focus = false;
        // Enter applies the value and finishes; Esc, or a press anywhere else, finishes.
        let mut keep = first || !(enter || escape || outside);
        // The value edit hit a bug: the text edit isn't made over what it left.
        let mut failed = false;
        if !first
            && enter
            && Some(&edit.text) != self.drawing.editor.dimension_edit_text(edit.id).as_ref()
        {
            let set = self.guarded("while setting the dimension", |app| {
                app.drawing.editor.type_dimension_text(edit.id, &edit.text)
            });
            match set {
                // Typed into a dimension a swap just made driving: one step with the swap.
                Some(Ok(())) => self.drawing.editor.join_swap(edit.id),
                Some(Err(e)) => {
                    self.set_status(format!("Can't use {}: {e}", edit.text), true, now);
                    keep = false;
                }
                None => {
                    keep = false;
                    failed = true;
                }
            }
        }
        if note != was && !failed {
            self.guarded("while editing the dimension text", |app| {
                let ed = &mut app.drawing.editor;
                ed.doc.begin();
                ed.doc.set_dim_note(edit.id, Some(note));
                ed.commit("Dimension text");
            });
        }
        if keep {
            self.drawing.dimension_edit = Some(edit);
        } else {
            // A swap whose value wasn't typed stays a step of its own.
            self.drawing.editor.out.joins_swap = None;
        }
    }

    /// The canvas as laid out this frame, in a window (`screen`) laid out so. When it moved
    /// or changed size (a dock opened, closed or was resized, the rail changed width, the
    /// window was resized), the drawing stays where it was on screen and only the canvas's
    /// edges move, in the model and in the sheet preview alike.
    ///
    /// A fit that is asked for (a drawing opened, Zoom to Fit) and not yet shown is still
    /// made, to the new canvas; and one already shown is made again while the window itself
    /// changes size (a window maximised as it opens, a browser laying out the page). One
    /// already shown is given up when only the panels change the canvas: fitting again
    /// would move and scale the drawing.
    pub(crate) fn set_canvas_rect(&mut self, rect: egui::Rect, screen: egui::Rect) {
        let view = &mut self.drawing.view;
        let was = view.canvas_rect;
        let window_resized = view.screen_rect.is_positive() && view.screen_rect != screen;
        view.screen_rect = screen;
        if was.is_positive() && rect.is_positive() && was != rect {
            let shown = view.fit_target.is_some() && view.fitted == view.fit_target;
            let fit_again = view.fit_target.is_some() && (!shown || window_resized);
            // (The view is measured from the canvas's centre.)
            let d = rect.center() - was.center();
            let d = DVec2::new(f64::from(d.x), f64::from(d.y));
            if !fit_again {
                view.fit_target = None;
                view.camera.pan(-d);
            }
            view.zoom.shift(d);
            if view.preview.zoom > 0.0 {
                view.preview.center += DVec2::new(d.x, -d.y) / f64::from(view.preview.zoom);
            }
        }
        view.canvas_rect = rect;
    }

    pub(crate) fn canvas(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        self.set_canvas_rect(rect, ui.ctx().content_rect());
        self.canvas_body(ui, None, rect, &response, false);
    }

    /// The model canvas in `rect`, taking its input from `response`. `entered`: it is seen
    /// through a view on a sheet (see `enter_view`), where the camera is the view's and is
    /// not panned, zoomed or fitted here; `hud` is then the Ui of the whole canvas, which
    /// the status message is shown in (`ui` is clipped to the view's frame).
    pub(crate) fn canvas_body(
        &mut self,
        ui: &mut egui::Ui,
        hud: Option<&egui::Ui>,
        rect: egui::Rect,
        response: &egui::Response,
        entered: bool,
    ) {
        self.drawing.editor.drawing_curves = self.tool.kind().draws_curves();
        // The Wall and Dimension tools snap to walls' centrelines: they show (faintly).
        self.drawing.editor.show_centrelines = self.show_wall_centrelines
            || matches!(self.tool.kind(), ToolKind::Wall | ToolKind::Dimension);
        let view_size = DVec2::new(f64::from(rect.width()), f64::from(rect.height()));
        self.drawing.editor.update_underlays();
        // A point the pointer snaps to lights up like a hovered one (as in Illustrator).
        self.drawing.editor.snapped_point =
            self.drawing.view.pointer.and_then(|p| p.snapped_point());

        if !entered {
            if response.double_clicked_by(PointerButton::Middle) {
                self.ease_zoom();
                self.drawing.view.fit_target = Some(self.fit_bounds());
            }
            self.look_at_profile();
            self.pan_and_zoom(ui, response, rect);
            if let Some(bounds) = self.drawing.view.fit_target {
                self.drawing.view.camera.fit(bounds, view_size, FIT_MARGIN);
            }
            self.drawing.view.fitted = self.drawing.view.fit_target;
            self.step_zoom(ui.ctx(), false);
        }

        let map = ScreenMap {
            rect,
            camera: self.drawing.view.camera,
        };
        let mods = ui.input(|i| Modifiers {
            shift: i.modifiers.shift,
            command: i.modifiers.command,
            alt: i.modifiers.alt,
        });
        self.drawing.view.keys_held = (mods.shift, mods.command);

        // Annotations are laid out first so they can take pointer input before the tool.
        let annotation_painter = ui.painter_at(rect);
        let laid = self.lay_out_annotations(ui, response, &annotation_painter, &map);
        let pos = self.pointer_input(ui, response, &map, mods, &laid);
        let CanvasAnnotations {
            dims,
            glyphs,
            glyph_handles,
            glyphs_laid_out,
            notes,
            temps,
        } = laid;
        self.canvas_right_click(response);
        let crosshair_at = self.settle_input(ui, response);

        // A solve just landed eases into place (#514): what this frame draws while it does.
        // (Everything above, which picks and snaps, has used the solved geometry.)
        let motion = self.solve_frame(ui.ctx(), response, rect);

        // Fills and hatches under the geometry (GPU).
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        let view = {
            let (a, b) = (
                map.to_world(rect.left_top()),
                map.to_world(rect.right_bottom()),
            );
            Bounds {
                min: a.min(b),
                max: a.max(b),
            }
        };
        // (In a view on a sheet this is paper, whatever the app's theme: `ui`'s look there.)
        let dark = ui.visuals().dark_mode;
        let (show_grid, show_axes) = self.grid_and_axes();
        let mut fills = drift_edit::fills::fill_graphics(
            &mut self.drawing.editor,
            &mut self.drawing.fill_meshes,
            &self.hatch_patterns,
            view,
            self.drawing.view.camera.scale,
            dark,
        );
        let fill_shapes = self.drawing.editor.fill_shapes();
        let fill_motions = match &motion {
            Some(frame) => frame.fill_motions(&self.drawing.editor.doc, &fill_shapes),
            None => std::collections::HashMap::new(),
        };
        if !fill_motions.is_empty() {
            self.ease_fills(&mut fills, &fill_shapes, &fill_motions, view, dark);
        }
        // Geometry (GPU): underlays under everything else.
        let underlays = self.drawing.editor.underlay_items(view, dark);
        let stacked = self.drawing.editor.doc.rules().stacked_fills;
        let pictures = self.drawing.editor.underlay_pictures();
        let pictures = self.fade_traced(pictures);
        let mut items = Vec::new();
        if self.show_dimensions {
            items.extend(crate::notes::centre_items(
                &self.drawing.editor.doc,
                self.drawing.editor.selected_annotation,
                self.drawing.editor.hovered_annotation,
                &|id| self.on_canvas(drift_core::AnnotationRef::Annotation(id)),
            ));
        }
        // Stacked: one draw group per step of the drawing's stack (the same order prints and
        // exports follow): a fill with the curves of its outline, placed pictures, or a run
        // of loose curves, each over every group before it. Points, text and copies' curves
        // go at the top of their layer. Lit-up curves, handles and previews go over
        // everything.
        let mut groups: Vec<DrawContent> = Vec::new();
        let mut images = Vec::new();
        self.drawing.editor.preview_hidden = self.tool.preview_hides(&self.drawing.editor);
        let text = self
            .drawing
            .editor
            .text_items_tagged(self.status_colors, dark);
        let stack = stacked.then(|| self.drawing.editor.stack());
        // (What stays is drawn heavier, as the relations' switch has it.)
        self.drawing.editor.marks_once = self.relate_once;
        // The sketch's items, kept from frame to frame: one list per stack group (or one),
        // and what is lit up, over everything.
        let lit = self.drawing.sketch_items.prepare(
            &self.drawing.editor,
            self.status_colors,
            dark,
            stack.as_deref(),
        );
        let top = self.drawing.sketch_items.top();
        items.extend_from_slice(&self.drawing.sketch_items.lists()[top]);
        items.extend(lit);
        // The picked picture's outline, over the drawing.
        items.extend(self.drawing.editor.picked_picture_outline());
        // A trace being looked at, over its picture.
        items.extend(self.trace_preview());
        // Without a stack, but with curves tucked under copies' fills (their list before
        // the top one): drawn as groups, to put those between the sketch's fills and the
        // copies'.
        let tucked = !stacked && top > 0;
        // Fills under every curve (their hatch lines under the sketch too), taken apart:
        // all of them, or tucked, the others and then those of the copies with such curves.
        let mut parts: [(Vec<drift_core::FillMesh>, Vec<drift_core::SketchItem>); 2] =
            Default::default();
        if let Some(stack) = &stack {
            let mut fill_groups: std::collections::HashMap<
                drift_edit::stack::FillRef,
                drift_edit::fills::FillGroup,
            > = fills.groups.into_iter().map(|g| (g.fill, g)).collect();
            let shown = |layer: Option<drift_core::LayerId>| {
                layer.is_none_or(|l| self.drawing.editor.doc.layer(l).is_none_or(|l| l.visible))
            };
            for g in &stack.groups {
                let mut content = DrawContent::default();
                if let Some(f) = g.fill.and_then(|f| fill_groups.remove(&f)) {
                    content.fills = f.meshes;
                    content.items = f.lines;
                }
                let placed = pictures
                    .iter()
                    .filter(|(u, _)| shown(g.layer) && g.pictures.contains(u))
                    .map(|(_, image)| image.clone());
                if g.layer.is_some() {
                    content.images.extend(placed);
                } else {
                    images.extend(placed);
                }
                groups.push(content);
            }
            // (Text isn't kept: it goes over the sketch's items in its group, as they would.)
            for t in text {
                let at = (t.item.emphasis == drift_core::Emphasis::Normal)
                    .then(|| stack.group_of(t.entity, t.layer))
                    .flatten()
                    .filter(|k| *k < groups.len());
                match at {
                    Some(k) => self.drawing.sketch_items.push(k, t.item),
                    None => items.push(t.item),
                }
            }
        } else {
            images.extend(pictures.into_iter().map(|(_, image)| image));
            items.extend(text.into_iter().map(|t| t.item));
            let under = self.drawing.editor.tucked();
            // (A copy's fills under its curves under its other fills stay beneath them.)
            let copy_fills = self.drawing.editor.copy_fills();
            let beneath = |i: drift_core::InstanceId, k: usize| {
                copy_fills
                    .binary_search_by_key(&(i, k), |c| (c.instance, c.index))
                    .is_ok_and(|at| copy_fills[at].fill.under)
            };
            for g in std::mem::take(&mut fills.groups) {
                let over = matches!(
                    g.fill,
                    drift_edit::stack::FillRef::Copy(i, k) if under.contains(&i) && !beneath(i, k)
                );
                let (meshes, lines) = &mut parts[usize::from(over)];
                meshes.extend(g.meshes);
                lines.extend(g.lines);
            }
        }
        // Bézier handles around picked curves (their curvature combs are an overlay).
        let handle_grey = if dark {
            [0x8a, 0x90, 0x9a]
        } else {
            [0x8a, 0x8e, 0x96]
        };
        items.extend(self.drawing.editor.handle_lines(handle_grey));
        let construction =
            self.drawing.editor.prefs.draw_construction && self.tool.kind().draws_curves();
        items.extend(
            self.tool
                .preview(
                    self.drawing
                        .view
                        .pointer
                        // Off the canvas (on the bar, say, to change Geometry to
                        // Construction): what is being drawn stays as it was.
                        .or(self
                            .drawing
                            .view
                            .last_pointer
                            .filter(|_| self.tool.is_busy()))
                        .as_ref(),
                )
                .into_iter()
                .map(|item| {
                    if construction && item.kind == drift_core::LineKind::Solid {
                        item.with_kind(drift_core::LineKind::Construction)
                    } else {
                        item
                    }
                }),
        );
        items.extend(self.tool.editor_preview(&self.drawing.editor));
        // The picked copies as the type lit in the type picker.
        items.extend(self.type_picker_preview());
        // The copies a type edit applies to, while the types table edits it.
        items.extend(self.types_table_outline());
        // The array being set up in the Inspector, until it's applied (#455).
        let frame = ui.ctx().cumulative_frame_nr();
        self.arrays.drop_unseen(frame);
        if let Some(copies) = self.arrays.preview_items(frame) {
            items.extend(copies.iter().copied());
        }
        self.drawing.editor.preview_hidden.clear();
        let ppp = f64::from(ui.ctx().pixels_per_point());
        // Part-way into place: the kept lists are copied to draw from (they stay as solved).
        let eased_lists = motion.as_ref().map(|frame| {
            frame.patch_items(&mut items);
            let mut lists = self.drawing.sketch_items.lists().to_vec();
            for list in &mut lists {
                frame.patch_items(list);
            }
            lists
        });
        let lists = eased_lists
            .as_deref()
            .unwrap_or(self.drawing.sketch_items.lists());
        let group_refs: Vec<drift_render::DrawGroup<'_>> = groups
            .iter()
            .enumerate()
            .map(|(k, g)| drift_render::DrawGroup {
                fills: &g.fills,
                images: &g.images,
                items: &g.items,
                more: lists
                    .get(k)
                    .filter(|_| k + 1 < lists.len())
                    .map_or(&[], Vec::as_slice),
            })
            .collect();
        let [(meshes, hatch_lines), copies] = parts;
        // Underlays, then hatch lines.
        let under: Vec<&[drift_core::SketchItem]> = underlays
            .iter()
            .map(|run| run.as_slice())
            .chain((!tucked).then_some(hatch_lines.as_slice()))
            .collect();
        // Tucked: the other fills (with the pictures, underlays and their hatch lines), the
        // curves under copies' fills, then those fills and their hatch lines.
        let mut tucked_groups = Vec::new();
        if tucked {
            let group = drift_render::DrawGroup::default;
            tucked_groups.push(drift_render::DrawGroup {
                fills: &meshes,
                images: &images,
                ..group()
            });
            for run in under
                .iter()
                .copied()
                .chain([hatch_lines.as_slice(), &lists[0]])
            {
                tucked_groups.push(drift_render::DrawGroup {
                    items: run,
                    ..group()
                });
            }
            tucked_groups.push(drift_render::DrawGroup {
                fills: &copies.0,
                items: &copies.1,
                ..group()
            });
        }
        let content = if tucked {
            crate::canvas::CanvasContent {
                under: &[],
                items: &items,
                fills: &[],
                images: &[],
                groups: &tucked_groups,
            }
        } else {
            crate::canvas::CanvasContent {
                under: &under,
                items: &items,
                fills: &meshes,
                images: &images,
                groups: &group_refs,
            }
        };
        let callback = self.painter.callback(
            rect,
            ppp,
            content,
            &self.drawing.view.camera,
            crate::canvas::CanvasOptions {
                dark_mode: dark,
                imperial_grid: self.imperial(),
                grid: self.grid_spec(),
                thin_lines: self.thin_lines,
                show_grid,
                show_axes,
                // Dashes at their printed length.
                dash_world: Some(self.drawing.editor.doc.draft_style().scale),
            },
        );
        ui.painter().add(callback);
        self.drawing.sketch_items.restore();

        // Overlays (egui).
        let painter = ui.painter_at(rect);
        let colors = OverlayColors::new(dark);
        if self.show_combs {
            let d = &mut self.drawing;
            let curves = d.pick_memo.combed(&d.editor);
            if !curves.is_empty() {
                let corners = [rect.min, rect.max, rect.left_bottom(), rect.right_top()]
                    .map(|c| map.to_world(c));
                let view = drift_edit::combs::CombView {
                    gain: f64::from(self.comb_gain),
                    normalize: true,
                    px: map.camera.scale,
                    window: Some([
                        corners.into_iter().reduce(DVec2::min).unwrap_or_default(),
                        corners.into_iter().reduce(DVec2::max).unwrap_or_default(),
                    ]),
                };
                let comb = d.editor.curvature_combs_of(&curves, &view);
                overlay::curvature_comb(&painter, &map, &comb, dark);
                let joints: Vec<_> = d
                    .pick_memo
                    .meetings(&d.editor)
                    .iter()
                    .filter_map(|m| d.editor.joint(m))
                    .collect();
                overlay::continuity_tags(&painter, &map, &joints, dark);
            }
        }
        self.paint_tool_overlay(&painter, &map, &colors);
        self.paint_fill_marks(&painter, &map, &colors, &fill_shapes, &fill_motions);
        self.paint_rooms(&painter, &map, &colors);
        // Drawn where the handles are now (a drag this frame has moved them).
        if let Some(h) = self.hatch_handles(&map) {
            self.paint_hatch_handles(&painter, &map, &h, &colors);
        }
        self.paint_ghosts(&painter, &map);
        #[cfg(not(target_arch = "wasm32"))]
        self.paint_proposal(&painter, &map);
        self.paint_check_markers(&painter, &map);
        let mut trim_handles: Vec<DVec2> = Vec::new();
        let shown_box = if self.pie.is_none() {
            let frame = self.paint_transform_box(&painter, &map, &colors, dark);
            trim_handles = self.paint_trim_handles(&painter, &map, &colors, dark);
            self.paint_opening_arrows(&painter, &map, &colors);
            self.paint_array_handles(&painter, &map, &colors);
            frame
        } else {
            None
        };
        let handles = shown_box
            .as_ref()
            .map_or(Vec::new(), |f| transform_handle_rects(f, &map))
            .into_iter()
            .chain(trim_handle_rects(&trim_handles, &map))
            .collect::<Vec<_>>();
        // Relation glyphs keep clear of the handles as drawn now: pushed afresh from where
        // they were laid out when the handles have changed since (a pick this frame), so
        // they're never drawn over them. Kept for the next frame's layout, which picks.
        let shown_glyphs = if handles == glyph_handles {
            std::borrow::Cow::Borrowed(&glyphs[..])
        } else {
            let mut shown = glyphs_laid_out.unwrap_or_else(|| glyphs.clone());
            annotations::push_glyphs_clear(&mut shown, &handles, map.rect);
            std::borrow::Cow::Owned(shown)
        };
        let keep_clear = glyph_keep_clear_id(response.id);
        ui.ctx().data_mut(|d| d.insert_temp(keep_clear, shown_box));
        let keep_clear = trim_keep_clear_id(response.id);
        ui.ctx()
            .data_mut(|d| d.insert_temp(keep_clear, trim_handles));
        if let Some(region) = self.drawing.editor.region() {
            overlay::region_fill(&painter, &map, &region, colors.window.gamma_multiply(0.22));
        }
        // Part-way into place, dimensions and relation symbols are drawn where the geometry is
        // shown; they pick where it is.
        let eased = motion.map(|frame| {
            let mut eased_dims = if self.show_dimensions {
                self.layout_dimensions_in(&frame.doc, &annotation_painter, &map)
            } else {
                Vec::new()
            };
            // (As they are at rest, so none changes on the way.)
            let bars: std::collections::HashSet<_> = dims
                .iter()
                .filter(|d| d.bar)
                .map(|d| (d.id, d.property))
                .collect();
            for d in &mut eased_dims {
                if bars.contains(&(d.id, d.property)) {
                    d.make_bar();
                }
            }
            let mut glyphs = self.relation_glyphs_in(&frame.doc, &map);
            annotations::push_glyphs_clear(&mut glyphs, &handles, map.rect);
            (eased_dims, glyphs)
        });
        let (painted_dims, painted_glyphs) = match &eased {
            Some((d, g)) => (&d[..], &g[..]),
            None => (&dims[..], &shown_glyphs[..]),
        };
        self.paint_annotations(&painter, &map, painted_dims, painted_glyphs, dark);
        drop(eased);
        self.paint_temp_dims(&painter, &map, &temps, dark);
        self.paint_view_crops(&painter, &map, dark);
        // A dragged dimension snapped level with another: a guide between them.
        if let Some([a, b]) = self.drawing.dim_guide {
            let (a, b) = (map.to_screen(a), map.to_screen(b));
            let along = (b - a).normalized() * 16.0;
            crate::overlay::dashed(
                &painter,
                &[a - along, b + along],
                egui::Stroke::new(1.0, colors.snap),
                4.0,
                3.0,
            );
        }
        if let Some(at) = crosshair_at {
            let color = ui.visuals().strong_text_color().gamma_multiply(0.9);
            self.crosshair.paint(&painter, at, rect, color);
            if self.picking_up_fill_style(ui) {
                crate::colour::paint_dropper_cursor(&painter, at, ui.visuals());
            }
        }
        self.paint_notes(&painter, &map, &notes, dark);
        self.paint_mark_sights(&painter, &map, dark);
        self.paint_note_grips(&painter, &notes, dark);
        self.paint_groups(&painter, &map, dark);
        self.paint_free_directions(&painter, &map);
        self.why_held_card(ui.ctx(), &map);
        // The quick-constrain bar, and a message clear of it.
        // (It keeps off the dimensions' labels, the temporary dimensions and the relations'
        // symbols, which are read and clicked.)
        let clicked_on: Vec<egui::Rect> = dims
            .iter()
            .map(DimLayout::label_rect)
            .chain(shown_glyphs.iter().map(|g| g.rect))
            .chain(temps.iter().flat_map(|t| t.keep_clear()))
            .collect();
        // (Seen through a view, the message is the whole canvas's: not clipped to the frame.)
        let hud_painter = hud.map(|h| h.painter_at(rect));
        let quick_bar = self.toast_and_quick_bar(
            hud.unwrap_or(&*ui),
            response,
            &map,
            hud_painter.as_ref().unwrap_or(&painter),
            &clicked_on,
        );
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.dimension_editor(&ctx, &dims, now);
        self.property_editor(&ctx, &dims, now);
        self.temp_dim_editor(&ctx, &temps, now);
        // The notes as laid out now (a tool may have just placed one).
        let notes = self.layout_notes(&annotation_painter, &map);
        self.note_editor(&ctx, &notes);
        self.scale_hint(&ctx, rect);
        if let Some(bar) = quick_bar {
            self.quick_bar(&ctx, rect, bar);
        }
        self.type_chip(&ctx, response, &map);
        self.text_editor(ui, &map, &painter);
        self.paint_add_view_prompt(&painter, &map);
        self.paint_cursor_hud(&painter, &map, &colors, pos);
    }

    /// The dimensions, relation symbols, notes and temporary dimensions as laid out before
    /// this frame's input, which they take ahead of the tool.
    fn lay_out_annotations(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        annotation_painter: &egui::Painter,
        map: &ScreenMap,
    ) -> CanvasAnnotations {
        let mut dims = if self.show_dimensions {
            self.layout_dimensions(annotation_painter, map)
        } else {
            Vec::new()
        };
        // The handles glyphs were kept clear of, and the glyphs before that.
        let mut glyph_handles: Vec<egui::Rect> = Vec::new();
        let mut glyphs_laid_out = None;
        let glyphs = if self.show_relations != ShowRelations::Off {
            let mut glyphs = self.relation_glyphs(map);
            // (Never over a transform handle: pushed aside so the handle stays in reach. The
            // handles are where the box was last drawn; finding the box here, before the
            // input is handled, would disturb the picked area.)
            // (Kept as the box in the drawing, so a pan or zoom this frame maps it afresh.)
            let kept: Option<drift_edit::transform::TransformBox> = ui
                .ctx()
                .data(|d| d.get_temp(glyph_keep_clear_id(response.id)))
                .flatten();
            let trim: Vec<DVec2> = ui
                .ctx()
                .data(|d| d.get_temp(trim_keep_clear_id(response.id)))
                .unwrap_or_default();
            if kept.is_some() || !trim.is_empty() {
                glyph_handles = kept.map_or(Vec::new(), |f| transform_handle_rects(&f, map));
                glyph_handles.extend(trim_handle_rects(&trim, map));
                glyphs_laid_out = Some(glyphs.clone());
                annotations::push_glyphs_clear(&mut glyphs, &glyph_handles, map.rect);
            }
            glyphs
        } else {
            Vec::new()
        };
        let mut notes = self.layout_notes(annotation_painter, map);
        self.mark_bars(map, &mut dims, &mut notes);
        let temps = self.layout_temp_dims(annotation_painter, map);
        CanvasAnnotations {
            dims,
            glyphs,
            glyph_handles,
            glyphs_laid_out,
            notes,
            temps,
        }
    }

    /// What of the laid-out annotations picks.
    fn annotation_picks<'a>(&self, laid: &'a CanvasAnnotations) -> AnnotationPicks<'a> {
        let CanvasAnnotations {
            dims,
            glyphs,
            notes,
            ..
        } = laid;
        // While a group or block is open for editing, only its own dimensions, relations and
        // notes pick (all are drawn).
        let ed = &self.drawing.editor;
        let (dims, glyphs, notes) = if ed.edit_scope().is_some() {
            let dims: Vec<_> = dims
                .iter()
                .filter(|d| ed.constraint_in_scope(&d.constraint))
                .cloned()
                .collect();
            let glyphs: Vec<_> = glyphs
                .iter()
                .filter(|g| {
                    ed.doc
                        .constraint(g.id)
                        .is_some_and(|c| ed.constraint_in_scope(c))
                })
                .cloned()
                .collect();
            let notes: Vec<_> = notes
                .iter()
                .filter(|n| ed.annotation_in_scope(n.id))
                .cloned()
                .collect();
            (
                std::borrow::Cow::Owned(dims),
                std::borrow::Cow::Owned(glyphs),
                std::borrow::Cow::Owned(notes),
            )
        } else {
            (
                std::borrow::Cow::Borrowed(&dims[..]),
                std::borrow::Cow::Borrowed(&glyphs[..]),
                std::borrow::Cow::Borrowed(&notes[..]),
            )
        };
        AnnotationPicks {
            dims,
            glyphs,
            notes,
        }
    }

    /// Feeds the pointer to what takes it this frame: an annotation's own input, or else the
    /// active tool. Returns where the pointer is on the canvas.
    fn pointer_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        mods: Modifiers,
        laid: &CanvasAnnotations,
    ) -> Option<egui::Pos2> {
        // (The hover lights the chain under the pointer again, if it gets this frame's input.)
        self.drawing.editor.clear_chain_hover();
        self.drawing.editor.pointer_down = ui.input(|i| i.pointer.primary_down());
        let snap = !mods.alt; // hold Alt to place freely
        let picks = self.annotation_picks(laid);
        let dragging = response.dragged_by(PointerButton::Primary);
        let pos = if let Some(at) = self.modal_pointer(ui, map) {
            Some(at)
        } else if dragging {
            response.interact_pointer_pos()
        } else {
            response.hover_pos()
        };
        // While a note's text is being typed, a click on the canvas only finishes it.
        let typing_note = self.drawing.note_edit.is_some()
            && (response.clicked() || response.drag_started() || response.dragged());
        let hatch = self.hatch_handles(map);
        let consumed = typing_note
            || self.text_pointer(ui, response, map)
            || self.align_edge_input(ui, response, map, pos)
            || self.hatch_input(ui, response, map, hatch.as_ref(), snap)
            || self.note_input(
                ui,
                response,
                map,
                &picks.notes,
                &picks.dims,
                &picks.glyphs,
                pos,
            )
            || self.temp_dim_input(ui, response, map, &laid.temps, pos)
            || self.annotation_input(ui, response, map, &picks.dims, &picks.glyphs, pos)
            || self.room_input(ui, response, map, pos)
            || self.view_crop_input(ui, response, map, pos, snap);
        // Away from the last click's spot, click again picks afresh.
        // (Not with the button down: a drag from the spot takes what it picked.)
        if let Some(pos) = pos
            && !ui.input(|i| i.pointer.primary_down())
        {
            self.drawing.editor.pick_cycle.pointer_at(map.to_world(pos));
        }
        // What a move, or a block being placed, could line up with.
        if self.tool.wants_snap() && self.smart_guides.objects_on() {
            let (a, b) = (map.to_world(map.rect.min), map.to_world(map.rect.max));
            let view = drift_core::Bounds {
                min: a.min(b),
                max: a.max(b),
            };
            self.with_tool(|tool, ed| tool.look_around(ed, view));
        }
        if !consumed
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            // (A press that confirms a modal move is where its pointer is, carried on.)
            let origin = if self.drawing.view.wrap.is_some() {
                pos.unwrap_or(origin)
            } else {
                origin
            };
            let p = self.make_pointer(map, origin, snap);
            if self.refuse_on_closed_layer() {
                self.drawing.refused_drag = true;
            } else {
                self.drag_array_handle(&p);
                self.tool_input(Input::DragStart(p, mods));
            }
        }
        self.drawing.view.pointer = pos.map(|pos| self.make_pointer(map, pos, snap));
        if self.drawing.view.pointer.is_some() {
            self.drawing.view.last_pointer = self.drawing.view.pointer;
        }
        // (Consumed: the annotation took this frame's input.)
        if !consumed {
            self.feed_tool(ui, response, map, mods, snap, dragging);
        }
        self.take_box_pick(map, &picks.dims, &picks.notes);
        self.take_filtered_out(map, &picks.dims, &picks.notes);
        // A click that didn't step click-again-to-pick-the-next went elsewhere: the next
        // starts again.
        self.drawing.editor.pick_cycle.end_frame(
            response.clicked_by(PointerButton::Primary)
                || response.drag_started_by(PointerButton::Primary),
        );
        pos
    }

    /// The pointer's hover, drag, release and clicks, to the active tool.
    /// During a modal move, rotate or scale, or a move by a mouse drag: the pointer wherever
    /// it is (over a panel too, so nothing interrupts it), put back at the canvas's other side
    /// when it reaches an edge and carried on from there (Blender's continuous grab). None
    /// otherwise (drawing tools never wrap).
    fn modal_pointer(&mut self, ui: &egui::Ui, map: &ScreenMap) -> Option<egui::Pos2> {
        // (On the canvas: clear of the edge where a pointer would be put back.)
        const EDGE_IN: f32 = 4.0;
        let moving = self.tool.kind() == ToolKind::Select && self.tool.wants_snap();
        if !(self.tool.is_modal() || moving) {
            self.drawing.view.wrap = None;
            return None;
        }
        // (Out of the window the system stops reporting the pointer: where it was last seen
        // this frame, if it was.)
        let (raw, moved, focused, window) = ui.input(|i| {
            let moved = i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerMoved(at) => Some(*at),
                _ => None,
            });
            (i.pointer.latest_pos(), moved, i.focused, i.content_rect())
        });
        let wrap = self.drawing.view.wrap.get_or_insert_default();
        // Begun from the rail or a menu, the pointer is off the canvas: the operation has no
        // pointer until it comes onto the canvas (a scale would otherwise take the rail as
        // its 100%), as before wrapping.
        if !wrap.is_armed() && !raw.is_some_and(|r| map.rect.shrink(EDGE_IN).contains(r)) {
            return None;
        }
        let (at, put_back) = match raw {
            Some(raw) => {
                let (at, put_back) = wrap.step(map.rect, raw);
                (Some(at), put_back)
            }
            // It left the window: brought back in at the canvas's other side.
            None if focused => wrap.left_window(map.rect, window, moved),
            None => (None, None),
        };
        if let Some(to) = put_back {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CursorPosition(to));
        }
        at
    }

    fn feed_tool(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        mods: Modifiers,
        snap: bool,
        dragging: bool,
    ) {
        // A drag the tool didn't start (#692) goes nowhere until the button comes up.
        if self.drawing.refused_drag {
            if response.drag_stopped_by(PointerButton::Primary)
                || !ui.input(|i| i.pointer.primary_down())
            {
                self.drawing.refused_drag = false;
            }
            return;
        }
        if let Some(p) = self.drawing.view.pointer {
            if dragging {
                self.tool_input(Input::Drag(p));
            } else {
                self.tool_input(Input::Hover(p));
                // The next click goes past the annotation to what the hover shows.
                if self.drawing.editor.pick_cycle.hover_passes_annotation() {
                    self.drawing.hovered_constraint = None;
                }
            }
            // Use the exact release position: if a slow frame batched the release with later
            // pointer motion, the current position is no longer where the user clicked.
            // (During a modal move, rotate or scale the pointer is carried on past the edges:
            // the click is where it is.)
            let released = match release_pos(ui, PointerButton::Primary) {
                Some(pos) if self.drawing.view.wrap.is_none() => self.make_pointer(map, pos, snap),
                _ => p,
            };
            if response.drag_stopped_by(PointerButton::Primary) {
                self.tool_input(Input::DragEnd(released, mods));
            }
            if response.clicked_by(PointerButton::Primary) && !self.refuse_on_closed_layer() {
                self.tool_input(Input::Click(released, mods));
            }
            if self.canvas_double_clicked(response) && !self.refuse_on_closed_layer() {
                self.tool_input(Input::DoubleClick(p));
            }
        } else {
            self.drawing.editor.hovered = None;
            self.drawing.editor.reach = None;
            if !self.drawing.editor.pointer_down {
                self.drawing.editor.forget_chain_hover();
            }
            // A drag released off the canvas (e.g. over a side panel) still ends, where the
            // button came up, so a selection box or move doesn't stay stuck.
            if response.drag_stopped_by(PointerButton::Primary)
                && let Some(at) = release_pos(ui, PointerButton::Primary)
                    .or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                let released = self.make_pointer(map, at, snap);
                self.tool_input(Input::DragEnd(released, mods));
            }
        }
    }

    /// A right-click on the canvas: the menu for what's under the pointer, or the tool's
    /// finish or cancel.
    fn canvas_right_click(&mut self, response: &egui::Response) {
        // With the select tool, right-click opens a menu for what's under the pointer (picking
        // it first, as in Illustrator) or for the view.
        let menu_tool = self.tool.kind() == ToolKind::Select && !self.tool.is_busy();
        // Shift+right-click sets the coordinate base there (Blender's places its 3D cursor).
        let (shift, now) = response.ctx.input(|i| (i.modifiers.shift_only(), i.time));
        if menu_tool && self.shift_click_base && shift && response.secondary_clicked() {
            self.set_base_at_pointer(now);
            return;
        }
        if menu_tool
            && response.secondary_clicked()
            && let Some(h) = self.drawing.editor.hovered
            && !self.drawing.editor.selection.contains(&h)
        {
            // (A wall's face: its segment, unless that is picked.)
            let ed = &mut self.drawing.editor;
            if ed.is_made(h) {
                let set = ed.click_set(h);
                if !set.is_subset(&ed.selection) {
                    ed.selection = set;
                }
            } else if !ed.pick_chain_at(h) {
                ed.selection = [h].into_iter().collect();
            }
        }
        // On a dimension or annotation: pick it (unless it already is), for its menu.
        if menu_tool && response.secondary_clicked() && self.drawing.editor.hovered.is_none() {
            let hovered = self
                .drawing
                .hovered_constraint
                .filter(|id| {
                    self.drawing
                        .editor
                        .doc
                        .constraint(*id)
                        .is_some_and(|c| c.is_dimension())
                })
                .map(drift_core::AnnotationRef::Dimension)
                .or(self
                    .drawing
                    .editor
                    .hovered_annotation
                    .map(drift_core::AnnotationRef::Annotation));
            if let Some(r) = hovered
                && !self.annotation_picked(r)
            {
                self.drawing.editor.annotation_picks.clear();
                self.drawing.editor.selection.clear();
                match r {
                    drift_core::AnnotationRef::Dimension(id) => {
                        self.drawing.selected_constraint = Some(id);
                        self.drawing.editor.selected_annotation = None;
                    }
                    drift_core::AnnotationRef::Annotation(id) => {
                        self.drawing.editor.selected_annotation = Some(id);
                        self.drawing.selected_constraint = None;
                    }
                }
            }
        }
        // A click or drag on the canvas ends "Why won't this move?" (the card is above it).
        if response.clicked_by(PointerButton::Primary)
            || response.drag_started_by(PointerButton::Primary)
        {
            self.drawing.why_held = None;
        }
        if menu_tool || response.context_menu_opened() {
            response.context_menu(|ui| self.canvas_menu(ui));
        }
        // A right-click finishes or cancels the tool. The right button doesn't pan, so a press
        // that wobbled past the click distance, or was held a moment, still counts as one.
        if response.clicked_by(PointerButton::Secondary)
            || (!menu_tool && response.drag_stopped_by(PointerButton::Secondary))
        {
            if self.tool.is_modal() {
                // Right-click cancels a grab, as in Blender.
                self.tool_cancel();
            } else if self.tool.kind() == ToolKind::Block {
                // Placing a block has nothing to finish: a right-click ends it, as Esc does.
                self.set_tool(ToolKind::Select);
            } else {
                self.with_tool(|tool, ed| tool.secondary_click(ed));
            }
        }
    }

    /// A point the pointer rests on becomes a guide source; the sources follow the drawing,
    /// and go when the tool is done.
    fn keep_guide_sources(&mut self, ui: &egui::Ui) {
        let sources = &mut self.drawing.guide_sources;
        if !self.smart_guides.points_on() {
            sources.clear();
            return;
        }
        sources.tool_busy(self.tool.is_busy());
        sources.follow(&self.drawing.editor);
        let pointer = self.drawing.view.pointer.filter(|_| self.tool.wants_snap());
        if let Some(guide) = pointer.and_then(|p| p.guide) {
            sources.used(guide.from);
        }
        let ed = &self.drawing.editor;
        let moving = self.tool.kind() == ToolKind::Select && self.tool.is_busy();
        sources.keep_lines(moving);
        let points = (sources.iter().count(), sources.iter().last().copied());
        let lines = sources.lines().last().copied();
        let left = sources.rest(pointer.as_ref(), ed, ui.input(|i| i.time));
        // Moving: a line's middle gives its direction too.
        // (Not when one is dropped, and an older one is the last again.)
        let added =
            sources.iter().count() >= points.0 && sources.iter().last().copied() != points.1;
        if moving && added {
            sources.add_line_of_middle(ed);
        }
        // What X and Y follow changed: shown at once, not when the pointer next moves.
        if sources.lines().last().copied() != lines {
            ui.ctx().request_repaint();
        }
        if let Some(left) = left {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    /// What follows the frame's input: the document synced, what the tool asked for opened,
    /// and what is lit up. Returns where Drift's own crosshair is drawn, if it is.
    fn settle_input(&mut self, ui: &egui::Ui, response: &egui::Response) -> Option<egui::Pos2> {
        if !self.tool.is_busy() {
            self.drawing.editor.region_motion = None;
        }
        // Tool events may have changed the document (and the pointer's snap targets).
        self.drawing.editor.sync();
        // A move that went nowhere: explained at once, shown next frame (#513).
        if self.drawing.editor.out.stuck.is_some() {
            self.update_why_held();
            ui.ctx().request_repaint();
        }
        // Just placed: only its value (the next pick of a chain may be under the rest).
        if let Some(id) = self.drawing.editor.out.pending_edit.take() {
            self.open_dimension_editor(id, false);
        }
        if let Some(id) = self.drawing.editor.out.pending_note_edit.take() {
            self.open_note_edit(id, true);
        }
        // The tool is done (a base point picked, say): back to the select tool.
        if std::mem::take(&mut self.drawing.editor.out.tool_done) {
            self.set_tool(ToolKind::Select);
            self.take_array_from_canvas(ui.input(|i| i.time));
        }
        // A view just drawn: picked, with the select tool, to name and reframe.
        // (Asked for from a sheet: it goes on that sheet.)
        if let Some(id) = self.drawing.editor.out.new_view.take()
            && !self.view_drawn(id)
        {
            self.set_tool(ToolKind::Select);
            self.pick_view_alone(id);
        }
        self.keep_guide_sources(ui);
        // Show what a hovered or picked relation/dimension applies to.
        if self.tool.kind() != ToolKind::Dimension {
            self.drawing.editor.highlight = match self
                .drawing
                .hovered_constraint
                .or(self.drawing.selected_constraint)
            {
                Some(id) => self
                    .drawing
                    .editor
                    .doc
                    .constraint(id)
                    .map(|c| c.entities().collect())
                    .unwrap_or_default(),
                // What holds the geometry asked about (#513).
                None => self
                    .why_lit()
                    .iter()
                    .filter_map(|id| self.drawing.editor.doc.constraint(*id))
                    .flat_map(|c| c.entities())
                    .collect(),
            };
            // A picked fill shows the curves that move with it.
            if self.drawing.editor.selection.is_empty()
                && !self.drawing.editor.selected_fills.is_empty()
                && !self.tool.is_busy()
                && let Some((curves, _)) = self.drawing.editor.selected_fill_curves()
            {
                self.drawing.editor.highlight.extend(curves);
            }
        }
        // Drawing and editing tools: Drift's own crosshair in place of the system cursor (whose
        // size and weight can't be set), drawn last.
        let crosshair_at = (self.tool.kind() != ToolKind::Select && response.hovered())
            .then(|| response.hover_pos())
            .flatten();
        if crosshair_at.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        } else if response.hovered()
            && !self.tool.is_modal()
            && let Some(icon) = (self.trim_cursor())
                .or_else(|| self.transform_cursor())
                .or_else(|| self.fillet_cursor())
        {
            ui.ctx().set_cursor_icon(icon);
        }
        crosshair_at
    }

    /// The fills on what eases into place (#514), remade in `fills` for where they are shown.
    fn ease_fills(
        &mut self,
        fills: &mut drift_edit::fills::FillGraphics,
        fill_shapes: &std::collections::BTreeMap<drift_core::FillId, drift_edit::fills::FillShape>,
        fill_motions: &std::collections::HashMap<drift_core::FillId, crate::motion::FillMotion>,
        view: Bounds,
        dark: bool,
    ) {
        let editor = &self.drawing.editor;
        let fill_meshes = &mut self.drawing.fill_meshes;
        let patterns = &self.hatch_patterns;
        let px_per_mm = self.drawing.view.camera.scale;
        // A fill on what eases in, made for where it is shown, not culled and cut to
        // the view where it lands. `landed` is what was made for where it lands, if it
        // shows there. None if it doesn't show as shown.
        let mut eased = |id: drift_core::FillId,
                         motion: &crate::motion::FillMotion,
                         landed: Option<drift_edit::fills::FillGroup>| {
            match motion {
                crate::motion::FillMotion::Remade(region) => drift_edit::fills::fill_graphics_over(
                    editor, patterns, id, region, view, px_per_mm, dark,
                ),
                // Made where it was solved, over what the map carries into the view.
                crate::motion::FillMotion::Carried(carry) => {
                    let hatched =
                        matches!(editor.doc.fill(id)?.kind, drift_core::FillKind::Hatch(_));
                    let mut g = match landed {
                        // Nothing in it is cut to the view: its triangles as made.
                        Some(g) if !hatched => g,
                        // Its hatch cut to what is shown; its triangles the kept ones.
                        _ => drift_edit::fills::fill_graphics_kept(
                            editor,
                            fill_meshes,
                            patterns,
                            id,
                            &fill_shapes.get(&id)?.region,
                            carry.pull_back(view).unwrap_or(view),
                            px_per_mm,
                            dark,
                        )?,
                    };
                    carry.carry(&mut g.meshes, &mut g.lines);
                    Some(g)
                }
            }
        };
        for g in &mut fills.groups {
            let drift_edit::stack::FillRef::Fill(id) = g.fill else {
                continue;
            };
            // Out of view as shown: not drawn (not left where it lands).
            if let Some(motion) = fill_motions.get(&id) {
                let landed = drift_edit::fills::FillGroup {
                    layer: g.layer,
                    fill: g.fill,
                    meshes: std::mem::take(&mut g.meshes),
                    lines: std::mem::take(&mut g.lines),
                };
                (g.meshes, g.lines) = eased(id, motion, Some(landed))
                    .map(|eased| (eased.meshes, eased.lines))
                    .unwrap_or_default();
            }
        }
        // A fill out of view where it lands but in view as shown: drawn in its place
        // among the fills.
        let order = self.drawing.editor.fills_in_order();
        let rank: std::collections::HashMap<drift_core::FillId, usize> =
            order.iter().enumerate().map(|(k, id)| (*id, k)).collect();
        let drawn: std::collections::HashSet<drift_core::FillId> = fills
            .groups
            .iter()
            .filter_map(|g| match g.fill {
                drift_edit::stack::FillRef::Fill(id) => Some(id),
                drift_edit::stack::FillRef::Copy(..) => None,
            })
            .collect();
        for (k, id) in order.iter().enumerate() {
            let Some(motion) = fill_motions.get(id) else {
                continue;
            };
            if drawn.contains(id) {
                continue;
            }
            let Some(group) = eased(*id, motion, None) else {
                continue;
            };
            let at = fills
                .groups
                .iter()
                .position(|g| match g.fill {
                    drift_edit::stack::FillRef::Fill(f) => rank.get(&f).is_none_or(|r| *r > k),
                    drift_edit::stack::FillRef::Copy(..) => true,
                })
                .unwrap_or(fills.groups.len());
            fills.groups.insert(at, group);
        }
    }

    /// The active tool's own overlay, and a block's base point.
    fn paint_tool_overlay(
        &mut self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
    ) {
        match self.tool.overlay() {
            Some(Overlay::SelectionBox { rect: r, crossing }) => {
                overlay::selection_box(painter, map, &r, crossing, colors);
            }
            Some(Overlay::SelectionLasso { points, crossing }) => {
                overlay::selection_lasso(painter, map, &points, crossing, colors);
            }
            Some(Overlay::Move { base, to }) => {
                overlay::move_guide(painter, map, base, to, colors);
            }
            Some(Overlay::Scale {
                base,
                pointer,
                reference,
                factor,
            }) => {
                let guide = overlay::ScaleGuide {
                    base,
                    pointer,
                    reference,
                    factor,
                };
                overlay::scale_guide(painter, map, &guide, colors);
            }
            Some(Overlay::Rotate {
                pivot,
                from,
                degrees,
                pointer,
                picking_reference,
                referenced,
            }) => {
                let guide = overlay::RotateGuide {
                    pivot,
                    from,
                    degrees,
                    pointer,
                    picking_reference,
                    referenced,
                };
                overlay::rotate_guide(painter, map, &guide, colors);
            }
            Some(Overlay::Stays { edge }) => {
                let pointer = self.drawing.view.pointer.map(|p| p.raw);
                overlay::stays(painter, map, edge, pointer, colors);
            }
            Some(Overlay::Room { at }) => {
                if let Some(area) = self.drawing.editor.room_preview(at) {
                    let lit = colors.snap.gamma_multiply(0.25);
                    overlay::region_fill(painter, map, &area.region, lit);
                }
            }
            Some(Overlay::Region { at }) => {
                let regions = self.drawing.editor.regions();
                if let Some(region) = drift_geom::regions::region_at(&regions, at) {
                    overlay::region_fill(painter, map, region, colors.snap.gamma_multiply(0.25));
                }
            }
            None => {}
        }
        // The centroid of what moves, while a new base point is picked: nothing else shows
        // where it is.
        let centres = self.drawing.editor.prefs.snap_kinds;
        if let Some(at) = self.tool.own_centre()
            && centres.has(drift_geom::SnapKind::Center)
        {
            let faint = colors.snap.gamma_multiply(0.55);
            overlay::snap_glyph(
                painter,
                map.to_screen(at),
                drift_geom::SnapKind::Center,
                faint,
            );
        }
        // A block's base point, while it is edited or picked.
        if let Some(at) = self
            .drawing
            .editor
            .base_point_cross(self.tool.kind() == ToolKind::BasePoint)
        {
            overlay::base_point(painter, map, at, colors);
        }
    }

    /// Picked and hovered fills lit up, and the badges on fills an edit divided.
    fn paint_fill_marks(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
        fill_shapes: &std::collections::BTreeMap<drift_core::FillId, drift_edit::fills::FillShape>,
        fill_motions: &std::collections::HashMap<drift_core::FillId, crate::motion::FillMotion>,
    ) {
        let dark = colors.dark;
        let rect = map.rect;
        // Picked and hovered fills, lit over the shapes their fills were drawn from.
        for (id, alpha) in self
            .drawing
            .editor
            .selected_fills
            .iter()
            .map(|id| (*id, 0.3))
            // (A wall's poché spans the walls joined to it: its segment's faces light up
            // instead, as that is what a click picks.)
            .chain(
                self.drawing
                    .editor
                    .hovered_fill
                    .filter(|_| self.drawing.editor.hovered_seg.is_none())
                    .map(|id| (id, 0.14)),
            )
        {
            if let Some(shape) = fill_shapes.get(&id) {
                let color = if shape.lost {
                    crate::theme::error_color(dark)
                } else {
                    colors.window
                };
                // A fill easing into place is lit where it is shown.
                let color = color.gamma_multiply(alpha);
                match fill_motions.get(&id) {
                    Some(crate::motion::FillMotion::Remade(region)) => {
                        overlay::region_fill(painter, map, region, color);
                    }
                    Some(crate::motion::FillMotion::Carried(carry)) => {
                        overlay::region_fill_carried(painter, map, &shape.region, color, &|p| {
                            carry.apply(p)
                        });
                    }
                    None => overlay::region_fill(painter, map, &shape.region, color),
                }
            }
        }
        // Fills an edit divided, kept whole: marked at their seed until fitted, split or
        // kept.
        for (id, fill) in self.drawing.editor.doc.fills() {
            let Some(shape) = fill_shapes.get(&id).filter(|s| fill.divided && s.parts > 1) else {
                continue;
            };
            if self
                .drawing
                .editor
                .doc
                .layer(fill.layer)
                .is_some_and(|l| !l.visible)
            {
                continue;
            }
            let at = map.to_screen(fill.seed);
            if rect.expand(40.0).contains(at) {
                let bg = if dark {
                    egui::Color32::from_rgb(0x41, 0x24, 0x02)
                } else {
                    egui::Color32::from_rgb(0xfa, 0xee, 0xda)
                };
                let text = format!("Covers {} areas", shape.parts);
                overlay::badge(painter, at, &text, theme::warning_color(dark), bg);
            }
        }
    }

    /// The status message, clear of the quick-constrain bar, which is returned to be shown
    /// once the editors are.
    fn toast_and_quick_bar(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        painter: &egui::Painter,
        clicked_on: &[egui::Rect],
    ) -> Option<app::quick_bar::QuickBar> {
        let rect = map.rect;
        let quick_bar = self.quick_bar_wanted(response, map, painter, clicked_on);
        let toast_id = overlay::toast_rect_id();
        ui.ctx().data_mut(|d| d.remove::<egui::Rect>(toast_id));
        if quick_bar.is_none() {
            let bar_id = app::quick_bar::rect_id();
            ui.ctx().data_mut(|d| d.remove::<egui::Rect>(bar_id));
        }
        let mut offer = None;
        let mut layer_offer = None;
        if let Some(status) = &self.status {
            let now = ui.input(|i| i.time);
            if now < status.until {
                let fade = ((status.until - now) / 0.4).clamp(0.0, 1.0) as f32;
                let shown = overlay::toast(
                    painter,
                    rect,
                    quick_bar.as_ref().map(|bar| bar.rect),
                    &status.text,
                    overlay::ToastKind::of(&status.text, status.error),
                    ui.visuals().dark_mode,
                    fade,
                );
                ui.ctx().data_mut(|d| d.insert_temp(toast_id, shown));
                if self.drawing.pick_all_offer.as_deref() == Some(status.text.as_str()) {
                    offer = Some(shown);
                }
                if let Some((text, layer)) = &self.drawing.layer_offer
                    && *text == status.text
                {
                    layer_offer = Some((shown, *layer));
                }
                // Sleep until the fade starts, then animate it.
                let remaining = status.until - now;
                let wait = if remaining > 0.4 {
                    remaining - 0.4
                } else {
                    0.016
                };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
        }
        // The Selection filter's message (#496): a click on it picks everything again.
        if let Some(shown) = offer {
            let response = ui
                .interact(shown, ui.id().with("pick_all_offer"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    "Pick everything (Selection filter message)",
                )
            });
            if response.clicked() {
                self.set_pick_filter(drift_edit::editor::PickFilter::ALL);
                self.status_next = Some("Selection filter off: everything can be picked".into());
            }
        }
        // The locked or hidden layer's message (#692): a click on it opens the layer.
        if let Some((shown, layer)) = layer_offer {
            let response = ui
                .interact(shown, ui.id().with("layer_offer"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    "Open the layer (locked or hidden layer message)",
                )
            });
            if response.clicked() {
                self.open_offered_layer(layer);
            }
        }
        quick_bar
    }

    /// Where the HUD marks a snap, and with which kind's marker: none when a guide took the
    /// point off the grid point snapped to, so the mark is only where the click lands.
    pub(crate) fn snap_mark(&self) -> Option<(DVec2, Option<drift_geom::SnapKind>)> {
        let p = self.drawing.view.pointer?;
        let snap = p.snap?;
        let held = p.exact_snap().is_some() || p.pos() == snap.at;
        Some(if held {
            (snap.at, Some(snap.kind))
        } else {
            (p.pos(), None)
        })
    }

    /// Whether a segment ending on `guide` gets its relation.
    fn guide_relates(&self, guide: &drift_edit::editor::Guide) -> bool {
        self.drawing.editor.prefs.auto_relations && relation_name(guide.kind).is_some()
    }

    /// The direction a guide gives the segment being drawn that no relation will hold, by
    /// name: there is no relation's badge to say it is in use. (Level and plumb show for
    /// themselves.)
    pub(crate) fn steered_only(&self, p: &Pointer) -> Option<&'static str> {
        let guide = p.guide.filter(|g| !self.guide_relates(g))?;
        if !self.tool.reached_guide(&self.drawing.editor, &guide) {
            return None;
        }
        match p.steered()? {
            Steer::Perpendicular => Some("Perpendicular"),
            Steer::Tangent => Some("Tangent"),
            Steer::Parallel => Some("Parallel"),
            Steer::Horizontal | Steer::Vertical => None,
        }
    }

    /// The HUD at the pointer: what was snapped to, the measurement, and the values being
    /// typed. (What can be typed is in the status bar's prompt.)
    fn paint_cursor_hud(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
        pos: Option<egui::Pos2>,
    ) {
        let (Some(p), Some(pos)) = (self.drawing.view.pointer, pos) else {
            return;
        };
        let mut info = overlay::CursorInfo::default();
        let meets = p.at_intersection();
        overlay::intersection_marker(painter, map, meets.then(|| p.pos()), colors.snap);
        if meets {
            let relation = p
                .guide
                .and_then(|g| relation_name(g.kind))
                .filter(|_| self.drawing.editor.prefs.auto_relations)
                .or(self.steered_only(&p));
            info.snap = Some(match relation {
                Some(relation) => format!("Intersection \u{b7} {relation}"),
                None => "Intersection".to_owned(),
            });
        } else if p.snap.is_none()
            && let Some(name) = self.steered_only(&p)
        {
            info.snap = Some(name.to_owned());
        } else if let Some(name) = p.line_guide_name()
            && p.guide
                .is_some_and(|g| self.tool.reached_guide(&self.drawing.editor, &g))
        {
            info.snap = Some(name.to_owned());
        } else if let Some((at, None)) = self.snap_mark() {
            // A guide took the point off the grid: the marker is where the click lands.
            overlay::landing_marker(painter, map, at, colors.snap);
            info.snap = p.guide.map(|g| {
                relation_name(g.kind)
                    .filter(|_| self.drawing.editor.prefs.auto_relations)
                    .or(self.steered_only(&p))
                    .unwrap_or("Aligned")
                    .to_owned()
            });
        } else if let Some(snap) = p.snap {
            overlay::snap_marker(painter, map, &snap, colors.snap);
            let mut label = snap.kind.label().to_owned();
            if self.tool.own_centre() == Some(snap.at) {
                label = "Centroid".to_owned();
            }
            // A click or drop here joins the point: say so, and fill the marker. (Not a
            // point on another layer: that is only snapped to, #428.)
            if let Some(onto) = p.merge_point()
                && self.tool.would_join(&self.drawing.editor, onto)
            {
                overlay::join_marker(painter, map, &snap, colors.snap);
                label = format!("{label} · Join");
            }
            // The relation the segment ending here gets too (#204).
            if let Some(relation) = p
                .exact_snap()
                .and(p.guide)
                .and_then(|g| relation_name(g.kind))
                .filter(|_| self.drawing.editor.prefs.auto_relations)
            {
                label = format!("{label} · {relation}");
            }
            info.snap = Some(label);
        } else if let Some(held) = p.overridden {
            // An axis lock (or an arc's circle) moved the point off what was hovered:
            // mark that, and where the click lands, in line with it (#200).
            overlay::snap_marker(painter, map, &held, colors.snap.gamma_multiply(0.55));
            overlay::landing_marker(painter, map, p.pos(), colors.snap);
            let how = if self.tool.axis_lock().is_some() {
                "In line with"
            } else {
                "Toward"
            };
            info.snap = Some(format!("{how} {}", held.kind.label().to_lowercase()));
        }
        if let Some(m) = self.tool.measurement(&p) {
            info.notes.push(m);
        }
        if let Some(t) = &self.drawing.typing {
            let results = t.evaluate(&self.drawing.editor);
            let units = self.drawing.editor.doc.units();
            for (i, field) in t.fields.iter().enumerate() {
                let (note, error) = match &results[i] {
                    // Show what an expression comes to.
                    Ok(Some((v, _)))
                        if t.values[i]
                            .chars()
                            .any(|c| c.is_ascii_alphabetic() || "*/+^('\"".contains(c)) =>
                    {
                        (format!("= {}", units.format(field_kind(field), *v)), false)
                    }
                    Err(e) if !t.values[i].trim().is_empty() => (e.to_string(), true),
                    _ => (String::new(), false),
                };
                info.fields.push(overlay::HudField {
                    name: field.to_string(),
                    value: t.values[i].clone(),
                    note,
                    active: i == t.active,
                    error,
                });
            }
        }
        overlay::cursor_hud(painter, pos, &info, colors);
    }

    pub(crate) fn paint_annotations(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
        dims: &[DimLayout],
        glyphs: &[annotations::GlyphLayout],
        dark: bool,
    ) {
        let colors = AnnotationColors::new(dark);
        let space = self.anno_space(map);
        let thin = annotations::LinesPen {
            inner: painter,
            lines: annotations::Lines::Thin,
        };
        let pen: &dyn annotations::Pen = if self.thin_lines { &thin } else { painter };
        let dim_colors =
            AnnotationColors::drafting(dark, self.drawing.editor.doc.draft_style().color);
        // A dimension with a colour of its own is drawn in it.
        let colors_of = |id: ConstraintId| {
            let r = drift_core::AnnotationRef::Dimension(id);
            match self.drawing.editor.doc.style_override(r).color {
                Some(c) => AnnotationColors::drafting(dark, c),
                None => dim_colors,
            }
        };
        let conflicts = &self.drawing.editor.analysis().conflicts;
        let lit = self.why_lit();
        let state = |id: ConstraintId| {
            if self.annotation_picked(drift_core::AnnotationRef::Dimension(id))
                || self.drawing.label_drag.is_some_and(|d| d.0 == id)
                || lit.contains(&id)
            {
                AnnotationState::Selected
            } else if self.drawing.hovered_constraint == Some(id) {
                AnnotationState::Hovered
            } else if conflicts.contains(&id) {
                AnnotationState::Conflict
            } else {
                AnnotationState::Normal
            }
        };
        // Those drawn in a state of their own last, whole, over a chain they are in (#781).
        let (rest, lit_dims): (Vec<&DimLayout>, Vec<&DimLayout>) = dims
            .iter()
            .partition(|d| d.id.is_none_or(|id| state(id) == AnnotationState::Normal));
        for dim in rest.into_iter().chain(lit_dims) {
            // A wall's thickness, an offset's distance, an array row's spacing.
            if let Some(q) = dim.property
                && self.drawing.property_edit.as_ref().is_none_or(|e| e.0 != q)
            {
                let state = if self.drawing.array_dim_drag.is_some_and(|d| d.0 == q) {
                    AnnotationState::Selected
                } else {
                    AnnotationState::Normal
                };
                space.paint_dimension(pen, dim, state, &dim_colors);
            }
            if let Some(id) = dim.id
                && self
                    .drawing
                    .dimension_edit
                    .as_ref()
                    .is_none_or(|e| e.id != id)
            {
                // Hidden on the canvas (drawn only while hidden ones are shown): faded.
                let shown = self
                    .drawing
                    .editor
                    .doc
                    .shown(drift_core::AnnotationRef::Dimension(id));
                let own = colors_of(id);
                let faded = own.faded();
                let look = if shown.canvas { &own } else { &faded };
                space.paint_dimension(pen, dim, state(id), look);
                if self.drawing.selected_constraint == Some(id)
                    && self.tool.kind() == ToolKind::Select
                {
                    self.paint_extension_grips(painter, dim, id, &colors);
                }
                if !shown.sheets {
                    Self::paint_off_sheets_badge(painter, dim.text_rect.right_top(), look.normal);
                }
                // Mark midpoints the dimension measures to (a line in a point slot).
                for (e, slot) in dim.constraint.slots() {
                    if slot == drift_core::Slot::PointOrMidpoint
                        && matches!(
                            self.drawing.editor.doc.get(e).map(|x| x.kind),
                            Some(drift_core::EntityKind::Line { .. })
                        )
                        && let Some(m) = self.drawing.editor.doc.ref_point(e)
                    {
                        let color = match state(id) {
                            AnnotationState::Normal => own.normal,
                            AnnotationState::Hovered => colors.hovered,
                            AnnotationState::Selected => colors.selected,
                            AnnotationState::Conflict => colors.conflict,
                            AnnotationState::Preview => colors.preview,
                        };
                        annotations::paint_midpoint_marker(painter, map.to_screen(m), color, false);
                    }
                }
            }
        }
        let pending = self
            .tool
            .pending_dimensions(&self.drawing.editor, self.drawing.view.pointer.as_ref());
        for (c, offset) in pending {
            if let Some(dim) =
                space.layout_dimension(painter, &self.drawing.editor.doc, None, &c, Some(offset))
            {
                space.paint_dimension(pen, &dim, AnnotationState::Preview, &colors);
            }
        }
        // Relation badges are quiet at rest, and at full strength on the picked geometry or
        // under the pointer, so they don't crowd the drawing.
        let quiet = AnnotationColors {
            normal: colors.normal.gamma_multiply(0.85),
            glyph_background: colors.glyph_background.gamma_multiply(0.9),
            ..colors
        };
        let selection = &self.drawing.editor.selection;
        for glyph in glyphs {
            let touches = self
                .drawing
                .editor
                .doc
                .constraint(glyph.id)
                .is_some_and(|c| c.entities().any(|e| selection.contains(&e)));
            let look = if touches { &colors } else { &quiet };
            annotations::paint_glyph(painter, glyph.rect, glyph.kind, state(glyph.id), look);
        }
        // Picked and hovered line midpoints.
        let ed = &self.drawing.editor;
        let midpoint_at = |line| match ed.index.shape(line) {
            Some(drift_core::Shape::Line { a, b }) => Some(map.to_screen((*a + *b) * 0.5)),
            _ => None,
        };
        for line in &ed.selected_midpoints {
            if let Some(at) = midpoint_at(*line) {
                annotations::paint_midpoint_marker(painter, at, colors.selected, true);
            }
        }
        if let Some(at) = ed.hovered_midpoint.and_then(midpoint_at) {
            annotations::paint_midpoint_marker(painter, at, colors.hovered, false);
        }
        // What the last Simplify changed, as it was: dashed, with a dot at each end, so a
        // curve that moved shows beside itself and pieces that became one show their joints.
        // A file just imported is shown being cleaned up: each pass's originals stand solid
        // until its turn, then fade, the passes one after the other.
        if let Some(from) = self.simplified_from() {
            let now = painter.ctx().input(|i| i.time);
            // The passes begin to land at the first frame that shows them, with no report
            // of the import over the canvas.
            if from.landing
                && from.landing_from.get().is_none()
                && self.drawing.import_report.is_none()
            {
                from.landing_from.set(Some(now));
            }
            let waits = self.simplify_landing_waits();
            let landing = self.simplify_landing(now);
            let color = crate::theme::amber(painter.ctx().global_style().visuals.dark_mode);
            let tol = drift_core::tolerance::FLATTEN_PX / map.camera.scale;
            let (a, b) = (map.to_world(map.rect.min), map.to_world(map.rect.max));
            let seen = drift_core::Bounds {
                min: a.min(b),
                max: a.max(b),
            };
            let mut path = Vec::new();
            let mut flat = Vec::new();
            let in_view = |shape: &drift_core::Shape| shape.bounds().intersects(&seen);
            let mut draw = |shape: &drift_core::Shape, strength: f32, dashed: bool| {
                if !in_view(shape) {
                    return;
                }
                flat.clear();
                match *shape {
                    drift_core::Shape::Line { a, b } => flat.extend([a, b]),
                    _ => shape.flatten_into(tol, &mut flat),
                }
                path.clear();
                path.extend(flat.iter().map(|p| map.to_screen(*p)));
                let color = color.gamma_multiply(strength);
                if dashed {
                    overlay::dashed(painter, &path, egui::Stroke::new(1.0, color), 5.0, 4.0);
                } else {
                    painter.add(egui::Shape::line(
                        path.clone(),
                        egui::Stroke::new(1.6, color),
                    ));
                }
                // (The joints show once it has settled: while passes land, the lines alone.)
                if dashed && !matches!(shape, drift_core::Shape::Circle { .. }) {
                    for end in path.first().into_iter().chain(path.last()) {
                        painter.circle_filled(*end, 1.8, color);
                    }
                }
            };
            match landing {
                _ if waits => {
                    for (_, shapes) in &from.stages {
                        for shape in shapes {
                            draw(shape, 1.0, false);
                        }
                    }
                }
                Some((stage, along)) => {
                    for (k, (_, shapes)) in from.stages.iter().enumerate().skip(stage) {
                        // (Eased: quick at first, settling.)
                        let strength = if k == stage {
                            (1.0 - along as f32).powi(2)
                        } else {
                            1.0
                        };
                        for shape in shapes {
                            draw(shape, strength, false);
                        }
                    }
                    painter.ctx().request_repaint();
                }
                // (Only where few enough are in view to draw every frame.)
                None if !from.hidden
                    && (from.before.len() <= crate::app::simplify_ui::MOST_ORIGINALS
                        || from.before.iter().filter(|s| in_view(s)).count()
                            <= crate::app::simplify_ui::MOST_ORIGINALS) =>
                {
                    for shape in &from.before {
                        draw(shape, 1.0, true);
                    }
                }
                None => {}
            }
        }
        // Preferences → Editing → Show where a move, rotate or scale began.
        if self.show_began {
            let faint = egui::Stroke::new(1.2, colors.selected.gamma_multiply(0.45));
            for shape in self.tool.began_at() {
                crate::parameters::paint_shape(painter, map, shape, faint);
            }
        }
        // An axis lock: a full-width line through the segment's start, red for X, green for Y.
        if let Some((through, axis)) = self.tool.axis_lock() {
            let slot = usize::from(axis == Axis::Y);
            overlay::axis_line(painter, map, through, self.tool.axis_dirs()[slot], slot);
        }
        // The points guides start from.
        if self.tool.wants_snap() {
            for l in self.drawing.guide_sources.lines() {
                overlay::source_line(painter, map, [l.a, l.b], colors.preview);
            }
            for s in self.drawing.guide_sources.iter() {
                overlay::source_marker(painter, map, s.at, colors.preview);
            }
        }
        // Inference guide lines and the automatic relation about to be added. On an exact
        // snap only the relation shows: the snap decides the position (#204).
        if let Some(p) = self.drawing.view.pointer
            && let Some(guide) = p.guide
            && self.tool.reached_guide(&self.drawing.editor, &guide)
        {
            let at = map.to_screen(guide.at);
            let stroke = egui::Stroke::new(1.0, colors.preview.gamma_multiply(0.8));
            // (Where it crosses a curve, the guide decides too.)
            if p.exact_snap()
                .is_none_or(|s| s.kind == drift_geom::SnapKind::OnCurve)
            {
                for from in guide.from.iter().flatten() {
                    crate::overlay::dashed(painter, &[map.to_screen(*from), at], stroke, 4.0, 3.0);
                }
                // The direction a line pulled by its end keeps: on to the edge of the view.
                // (Drawn from there, so its dashes stay put as the end moves.)
                if let Some([from, _]) = p.along
                    && let Some(edge) = overlay::edge_along(map.rect, map.to_screen(from), at)
                {
                    crate::overlay::dashed(painter, &[edge, at], stroke, 4.0, 3.0);
                }
                // From the objects what moves lines up with, to it.
                for with in p.objects.iter().flatten() {
                    let ends = with.line.map(|q| map.to_screen(q));
                    crate::overlay::dashed(painter, &ends, stroke, 4.0, 3.0);
                }
            }
            if let Some(steer) = p.steered() {
                let kind = match steer {
                    Steer::Horizontal => GlyphKind::Horizontal,
                    Steer::Vertical => GlyphKind::Vertical,
                    Steer::Perpendicular => GlyphKind::Perpendicular,
                    Steer::Tangent => GlyphKind::Tangent,
                    Steer::Parallel => GlyphKind::Parallel,
                };
                // (A relation to come is on a tile; a direction only, the symbol alone.)
                let paint = if self.guide_relates(&guide) {
                    annotations::paint_auto_relation
                } else {
                    annotations::paint_steer
                };
                paint(painter, at + egui::vec2(-14.0, -16.0), kind, &colors);
            }
        }
        // While a move is locked to a line rested on: which way X and Y go, the locked one lit.
        // Over the lit line and the guides, which run the same way from the same place.
        if let Some(at) = self.tool.local_axes() {
            let locked = self.tool.axis_lock().map(|(_, axis)| axis);
            overlay::local_axes(painter, map, at, self.tool.axis_dirs(), Ok(locked));
        }
        // The coordinate base's stay on what was picked for it, dim while X and Y don't follow
        // it: with a tool in hand that has no use for it, or a move locked to a line rested on.
        if let Some(base) = self.drawing.coordinate_base
            && let (Some(at), Some(dirs)) = (base.at(ed), base.axes(ed))
        {
            let lock = self.tool.axis_lock().map(|(_, axis)| axis);
            let followed = self.tool.follows_base();
            let look = if followed { Ok(lock) } else { Err(()) };
            overlay::local_axes(painter, map, at, dirs, look);
            overlay::base_centre(painter, map, at, dark, followed);
        }
    }

    /// The transform box, when the select tool has one to show (not while a modal move or
    /// turn is under way): a thin frame with square handles.
    fn transform_box_shown(&mut self) -> Option<drift_edit::transform::TransformBox> {
        (self.tool.kind() == ToolKind::Select && !self.tool.is_modal())
            .then(|| self.drawing.editor.transform_box())
            .flatten()
    }

    /// Draw the transform box, if one shows, and give it back.
    fn paint_transform_box(
        &mut self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
        dark: bool,
    ) -> Option<drift_edit::transform::TransformBox> {
        let frame = self.transform_box_shown()?;
        let pad = PICK_RADIUS / self.drawing.view.camera.scale;
        let b = frame.padded(pad);
        let (a, c) = (map.to_screen(b.min), map.to_screen(b.max));
        let stroke = egui::Stroke::new(1.0, colors.window);
        painter.rect_stroke(
            egui::Rect::from_two_pos(a, c),
            0.0,
            stroke,
            egui::StrokeKind::Middle,
        );
        let fill = crate::theme::canvas(dark);
        for (_, at) in frame.scale_handles(pad) {
            let square = egui::Rect::from_center_size(map.to_screen(at), egui::vec2(7.0, 7.0));
            painter.rect_filled(square, 0.0, fill);
            painter.rect_stroke(square, 0.0, stroke, egui::StrokeKind::Middle);
        }
        // Over a turn handle: a curved arrow by the pointer.
        if let Some(p) = self.drawing.view.pointer
            && let Some(drift_edit::transform::Handle::Turn { .. }) = frame.handle_at(
                p.raw,
                drift_edit::transform::handle_reach(p.tolerance),
                p.tolerance,
            )
        {
            let at = map.to_screen(p.raw) + egui::vec2(14.0, -14.0);
            overlay::turn_glyph(painter, at, colors.window);
        }
        Some(frame)
    }

    /// Draw the handles of picked trim, the one the pointer would take filled, and give back
    /// where they are.
    fn paint_trim_handles(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
        dark: bool,
    ) -> Vec<DVec2> {
        use drift_edit::trim_handles::TrimSpot;
        if self.tool.kind() != ToolKind::Select || self.tool.is_modal() {
            return Vec::new();
        }
        let ed = &self.drawing.editor;
        let tolerance = PICK_RADIUS / self.drawing.view.camera.scale;
        let handles = ed.trim_handles(tolerance);
        let over = (self.drawing.view.pointer)
            .filter(|_| !self.tool.is_busy())
            .and_then(|p| ed.trim_handle_at(p.raw, tolerance));
        let empty = crate::theme::canvas(dark);
        for h in &handles {
            let lit = over.as_ref() == Some(h);
            let stroke = egui::Stroke::new(1.5, colors.window);
            let fill = if lit { colors.window } else { empty };
            let c = map.to_screen(h.at);
            match h.spot {
                // Longer the way its run goes, as what moves is the run.
                TrimSpot::Leg => {
                    let across = h.along.unwrap_or(DVec2::X);
                    let step = map.to_screen(h.at + across * tolerance) - c;
                    let u = step.normalized();
                    let (u, v) = (u * 3.0, egui::vec2(-u.y, u.x) * 6.0);
                    painter.add(egui::Shape::convex_polygon(
                        vec![c + u + v, c + u - v, c - u - v, c - u + v],
                        fill,
                        stroke,
                    ));
                }
                TrimSpot::Corner | TrimSpot::End => {
                    let square = egui::Rect::from_center_size(c, egui::vec2(8.0, 8.0));
                    painter.rect_filled(square, 0.0, fill);
                    painter.rect_stroke(square, 0.0, stroke, egui::StrokeKind::Middle);
                }
            }
        }
        handles.into_iter().map(|h| h.at).collect()
    }

    /// The cursor over a handle of picked trim: the way it goes.
    fn trim_cursor(&self) -> Option<egui::CursorIcon> {
        if self.tool.kind() != ToolKind::Select || self.tool.is_modal() {
            return None;
        }
        let p = self.drawing.view.pointer?;
        let h = self.drawing.editor.trim_handle_at(p.raw, p.tolerance)?;
        let Some(along) = h.along else {
            return Some(egui::CursorIcon::Move);
        };
        Some(resize_along(self.drawing.view.camera.turn.apply(along)))
    }

    /// The cursor over a transform handle, or inside a picked area a drag would move.
    fn transform_cursor(&mut self) -> Option<egui::CursorIcon> {
        use drift_edit::transform::Handle;
        let p = self.drawing.view.pointer?;
        if let Some(frame) = self.transform_box_shown() {
            match frame.handle_at(
                p.raw,
                drift_edit::transform::handle_reach(p.tolerance),
                p.tolerance,
            ) {
                // Screen y is down: a handle on the same side along both axes is on the
                // rising diagonal.
                Some(Handle::Scale { x, y }) => {
                    let (x, y) = self.drawing.view.camera.turn.back().side((x, y));
                    return Some(match (x, y) {
                        (0, _) => egui::CursorIcon::ResizeVertical,
                        (_, 0) => egui::CursorIcon::ResizeHorizontal,
                        _ if x == y => egui::CursorIcon::ResizeNeSw,
                        _ => egui::CursorIcon::ResizeNwSe,
                    });
                }
                Some(Handle::Turn { .. }) => return Some(egui::CursorIcon::Default),
                None => {}
            }
        }
        if self.tool.kind() == ToolKind::Select
            && !self.tool.is_busy()
            && self.drawing.editor.hovered.is_none()
            && self
                .drawing
                .editor
                .region()
                .is_some_and(|r| r.contains(p.raw))
        {
            return Some(egui::CursorIcon::Move);
        }
        None
    }

    /// Over a fillet's arc that a drag would re-size (rather than move): a resize cursor
    /// along the way it grows, towards its corner.
    fn fillet_cursor(&self) -> Option<egui::CursorIcon> {
        let ed = &self.drawing.editor;
        let arc = ed.hovered?;
        // (Not one a drag would pick with its whole chain.)
        let f = ed.fillet_at(arc).filter(|_| ed.drags_alone(arc))?;
        let Some(drift_core::Shape::Arc { center, .. }) = ed.doc.shape(arc) else {
            return None;
        };
        let v = self.drawing.view.camera.turn.apply(f.corner - center);
        Some(resize_along(v))
    }

    pub(crate) fn pan_and_zoom(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
    ) {
        let to_view = |pos: egui::Pos2| {
            let v = pos - rect.center();
            DVec2::new(f64::from(v.x), f64::from(v.y))
        };
        // Pan with the middle button (the right button is for right-click, which finishes a
        // tool). Track positions from the press origin rather than per-frame deltas, which
        // include the pointer jump of a touch or pen press.
        let panning = response.dragged_by(PointerButton::Middle);
        if response.drag_started_by(PointerButton::Middle) {
            self.drawing.view.pan_anchor = ui.input(|i| i.pointer.press_origin());
        }
        if panning
            && let (Some(from), Some(to)) = (
                self.drawing.view.pan_anchor,
                response.interact_pointer_pos(),
            )
        {
            let delta = to - from;
            if delta != egui::Vec2::ZERO {
                self.drawing
                    .view
                    .camera
                    .pan(DVec2::new(f64::from(delta.x), f64::from(delta.y)));
                self.drawing.view.fit_target = None;
            }
            self.drawing.view.pan_anchor = Some(to);
        }
        if !panning {
            self.drawing.view.pan_anchor = None;
        }

        if let Some(pos) = response.hover_pos() {
            let (pan, factor) = self.wheel.read(ui);
            if pan != egui::Vec2::ZERO {
                self.drawing
                    .view
                    .camera
                    .pan(DVec2::new(f64::from(pan.x), f64::from(pan.y)));
                self.drawing.view.fit_target = None;
            }
            if factor != 1.0 {
                self.drawing.view.camera.zoom_at(to_view(pos), factor);
                self.drawing.view.fit_target = None;
            }
        }
    }
}

/// Which relations show their symbols on the canvas (View → Relations, Alt+R steps through).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowRelations {
    Off,
    /// Only the relations of what is picked, on every curve and point each one holds.
    Picked,
    #[default]
    All,
}

impl ShowRelations {
    pub const ALL: [ShowRelations; 3] = [
        ShowRelations::Off,
        ShowRelations::Picked,
        ShowRelations::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ShowRelations::Off => "Off",
            ShowRelations::Picked => "Picked only",
            ShowRelations::All => "All",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ShowRelations::Off => "off",
            ShowRelations::Picked => "picked",
            ShowRelations::All => "all",
        }
    }

    /// From saved preferences; `0` and `1` are the on/off switch this was.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "0" => Some(ShowRelations::Off),
            "1" => Some(ShowRelations::All),
            _ => Self::ALL.into_iter().find(|m| m.key() == key),
        }
    }

    /// The next one, as Alt+R steps: off, picked only, all, and round again.
    pub fn next(self) -> Self {
        match self {
            ShowRelations::Off => ShowRelations::Picked,
            ShowRelations::Picked => ShowRelations::All,
            ShowRelations::All => ShowRelations::Off,
        }
    }

    /// What the status bar says when it becomes this.
    pub fn status(self) -> &'static str {
        match self {
            ShowRelations::Off => "Relations hidden (Alt+R shows them)",
            ShowRelations::Picked => "Relations shown for what is picked only",
            ShowRelations::All => "Relations shown",
        }
    }
}

/// What the scroll wheel, or two fingers on a trackpad, do over the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WheelMode {
    /// A mouse wheel zooms and a trackpad pans, as far as the two can be told apart.
    #[default]
    Auto,
    Zoom,
    /// Scrolling pans; Ctrl + scroll (and a pinch) zooms.
    Pan,
}

impl WheelMode {
    pub const ALL: [WheelMode; 3] = [WheelMode::Auto, WheelMode::Zoom, WheelMode::Pan];

    pub fn label(self) -> &'static str {
        match self {
            WheelMode::Auto => "Automatic",
            WheelMode::Zoom => "Zoom",
            WheelMode::Pan => "Pan",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            WheelMode::Auto => "auto",
            WheelMode::Zoom => "zoom",
            WheelMode::Pan => "pan",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

/// Scroll input for a view that pans and zooms (the canvas, the sheet preview).
#[derive(Clone, Copy, Debug, Default)]
pub struct Wheel {
    pub mode: WheelMode,
    /// The scroll gesture in progress is taken for a trackpad's.
    trackpad: bool,
    /// The gesture so far is a tilted wheel's, sideways: it pans.
    tilt: bool,
    /// Events in a row that looked like the other device's than the one it is taken for.
    against: u32,
    /// When the last scroll event arrived (events close together are one gesture).
    last: f64,
}

/// Scroll events this close together (s) are one gesture.
const GESTURE_GAP: f64 = 0.3;

/// How many events in a row change what a gesture in progress is taken for.
const GESTURE_CHANGE: u32 = 3;

/// Whether one scroll event looks like a trackpad's rather than a wheel's. Trackpads report
/// in points on macOS, and as uneven fractions of a notch elsewhere; a wheel reports whole
/// notches, or (a high-resolution one) even parts of one: eighths, as drivers step them. (A
/// wheel stepping more finely, or a touch mouse, can look like a trackpad, hence the
/// preference.)
fn looks_like_trackpad(unit: egui::MouseWheelUnit, delta: egui::Vec2) -> bool {
    match unit {
        egui::MouseWheelUnit::Point => {
            // Browsers report wheels in points too, a notch being 100 or so.
            !cfg!(target_arch = "wasm32") || delta.x != 0.0 || delta.y.abs() < 50.0
        }
        egui::MouseWheelUnit::Line => {
            let uneven = |v: f32| (v * 8.0 - (v * 8.0).round()).abs() > 1e-2;
            uneven(delta.x) || uneven(delta.y)
        }
        egui::MouseWheelUnit::Page => false,
    }
}

impl Wheel {
    /// Take a scroll event into its gesture. A gesture is what its first event looks like:
    /// the odd event that looks otherwise (a wheel nudged sideways or stopped between
    /// notches, a trackpad's fast middle in whole numbers) doesn't change it, only a run.
    fn take(&mut self, looks: bool, delta: egui::Vec2, now: f64) {
        let sideways = delta.x.abs() > delta.y.abs();
        if now - self.last >= GESTURE_GAP {
            self.trackpad = looks;
            self.tilt = !looks && sideways;
            self.against = 0;
        } else if looks != self.trackpad {
            self.against += 1;
            if self.against >= GESTURE_CHANGE {
                self.trackpad = looks;
                self.tilt = false;
                self.against = 0;
            }
        } else {
            self.against = 0;
        }
        // Turned after a tilt, the wheel zooms.
        self.tilt &= sideways;
        self.last = now;
    }

    /// This frame's pan (in points, the way the content moves) and zoom factor.
    pub fn read(&mut self, ui: &egui::Ui) -> (egui::Vec2, f64) {
        // With no touchpad a finely stepping wheel can't be taken for one. (Tests are the same
        // on every computer.)
        let none = !cfg!(test) && drift_platform::no_touchpad();
        ui.input(|i| {
            for event in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = event {
                    let looks = !none && looks_like_trackpad(*unit, *delta);
                    self.take(looks, *delta, i.time);
                }
            }
            // Ctrl + scroll and pinches arrive as a zoom factor, with no scroll left over.
            let pinch = f64::from(i.zoom_delta());
            let scroll = i.smooth_scroll_delta;
            let pans = match self.mode {
                WheelMode::Auto => self.trackpad || self.tilt,
                WheelMode::Zoom => false,
                WheelMode::Pan => true,
            };
            if pans {
                (scroll, pinch)
            } else {
                (
                    egui::Vec2::ZERO,
                    (f64::from(scroll.y) * SCROLL_ZOOM_SPEED).exp() * pinch,
                )
            }
        })
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::*;
    use egui::{MouseWheelUnit::Line, vec2};

    /// Whether the wheel pans after each event, `gap` seconds apart.
    fn pans(events: &[(f32, f32)], gap: f64) -> Vec<bool> {
        let mut w = Wheel {
            last: -10.0,
            ..Default::default()
        };
        events
            .iter()
            .enumerate()
            .map(|(k, (x, y))| {
                let d = vec2(*x, *y);
                w.take(looks_like_trackpad(Line, d), d, k as f64 * gap);
                w.trackpad || w.tilt
            })
            .collect()
    }

    #[test]
    fn a_wheel_keeps_zooming_through_odd_events() {
        // Nudged sideways, and stopped between notches, part-way through.
        let e = [(0.0, 1.0), (1.0, 0.0), (0.0, 1.0), (0.0, 0.37), (0.0, 2.0)];
        assert_eq!(pans(&e, 0.05), [false; 5]);
        // A high-resolution wheel's eighths and quarters.
        let e = [(0.0, 0.125), (0.0, 0.25), (0.0, -0.375), (0.0, 1.0)];
        assert_eq!(pans(&e, 0.05), [false; 4]);
        assert_eq!(pans(&e, 1.0), [false; 4]);
    }

    #[test]
    fn a_trackpad_keeps_panning_and_a_tilt_pans_until_the_wheel_turns() {
        let e = [(0.0, 0.03), (0.0, 1.0), (0.1, 0.0), (0.0, 1.0), (0.0, 0.9)];
        assert_eq!(pans(&e, 0.05), [true; 5]);
        // Taken wrongly at first, a run puts it right.
        let e = [(0.0, 0.37), (0.0, 1.0), (0.0, 1.0), (0.0, 1.0)];
        assert_eq!(pans(&e, 0.05), [true, true, true, false]);
        let e = [(1.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 0.0)];
        assert_eq!(pans(&e, 0.05), [true, true, false, false]);
    }
}

/// What one draw group of the canvas holds (see [`drift_render::DrawGroup`]).
#[derive(Default)]
struct DrawContent {
    fills: Vec<drift_core::FillMesh>,
    images: Vec<drift_core::CanvasImage>,
    items: Vec<drift_core::SketchItem>,
}

/// The automatic relation a guide adds, as the HUD names it.
fn relation_name(kind: GuideKind) -> Option<&'static str> {
    match kind {
        GuideKind::Horizontal => Some("Horizontal"),
        GuideKind::Vertical => Some("Vertical"),
        GuideKind::Perpendicular(_) => Some("Perpendicular"),
        GuideKind::Tangent(_) => Some("Tangent"),
        GuideKind::Parallel(_) => Some("Parallel"),
        GuideKind::Aligned | GuideKind::Direction => None,
    }
}

/// Where a canvas keeps the transform box it drew, for the next frame's relation glyphs to
/// keep clear of (egui's frame-to-frame memory). (Per canvas: drawing tabs share it, so the
/// first frame after a tab switch lays out against the other tab's box; paint corrects it.)
pub(crate) fn glyph_keep_clear_id(canvas: egui::Id) -> egui::Id {
    canvas.with("relation_glyphs_keep_clear")
}

/// Where a canvas keeps the places of the trim handles it drew, likewise.
fn trim_keep_clear_id(canvas: egui::Id) -> egui::Id {
    canvas.with("relation_glyphs_keep_clear_of_trim")
}

/// The resize cursor nearest the direction `v` on the view (y up).
fn resize_along(v: DVec2) -> egui::CursorIcon {
    // Screen directions: y is down.
    let eighth = (v.y.atan2(v.x) / std::f64::consts::FRAC_PI_4).round() as i64;
    match eighth.rem_euclid(4) {
        0 => egui::CursorIcon::ResizeHorizontal,
        1 => egui::CursorIcon::ResizeNeSw,
        2 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeNwSe,
    }
}

/// Where trim handles take the pointer, on screen.
fn trim_handle_rects(at: &[DVec2], map: &ScreenMap) -> Vec<egui::Rect> {
    let side = egui::Vec2::splat(1.5 * PICK_RADIUS as f32);
    (at.iter())
        .map(|at| egui::Rect::from_center_size(map.to_screen(*at), side))
        .collect()
}

/// Where a transform box's handles take the pointer, on screen: a square the handle reach
/// across around each scale handle (the drawn square is 7 pt).
pub(crate) fn transform_handle_rects(
    frame: &drift_edit::transform::TransformBox,
    map: &ScreenMap,
) -> Vec<egui::Rect> {
    let pad = PICK_RADIUS / map.camera.scale;
    let half = (drift_edit::transform::handle_reach(PICK_RADIUS) as f32).max(3.5);
    frame
        .scale_handles(pad)
        .into_iter()
        .map(|(_, at)| {
            egui::Rect::from_center_size(map.to_screen(at), egui::Vec2::splat(2.0 * half))
        })
        .collect()
}
