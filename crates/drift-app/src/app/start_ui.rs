//! The start panel over an empty sketch (new, open, recent files, a few tips), the About
//! window, and Preferences.

use std::sync::LazyLock;

use crate::app::new_drawing::NewUnits;
use crate::*;

/// The graphics backend as people know it ("DirectX 12" for wgpu's `Dx12`).
fn renderer_name(backend: &str) -> String {
    match backend {
        "Dx12" => "DirectX 12".to_owned(),
        "Vulkan" => "Vulkan".to_owned(),
        "Metal" => "Metal".to_owned(),
        "Gl" => "OpenGL".to_owned(),
        "BrowserWebGpu" => "WebGPU".to_owned(),
        other => other.to_owned(),
    }
}

/// The operating system and processor, as people write them ("Windows · x64").
fn system_name() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        "wasm32" => "WebAssembly",
        other => other,
    };
    format!("{os} · {arch}")
}

/// The version shown to users, e.g. "0.1.0-alpha.1".
pub(crate) const VERSION: &str = drift_platform::VERSION;

/// The licences and copyright notices of the fonts and crates built into Drift, made by
/// scripts/notices.py. They also ship as a file beside the program. Kept packed (build.rs),
/// and unpacked when first shown.
static NOTICES: LazyLock<String> = LazyLock::new(|| {
    let packed = include_bytes!(concat!(env!("OUT_DIR"), "/notices.z"));
    let text = miniz_oxide::inflate::decompress_to_vec_zlib(packed).unwrap_or_default();
    String::from_utf8(text).unwrap_or_default()
});

/// A hairline across the start panel.
fn rule(ui: &mut egui::Ui) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0, theme::hairline(ui)),
    );
}

/// Drift's wordmark, `height` points tall, read out as "Drift".
fn wordmark(ui: &mut egui::Ui, height: f32, ink: egui::Color32) {
    let (rect, response) =
        ui.allocate_exact_size(icons::wordmark_size(height), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Drift"));
    icons::wordmark(ui.painter(), rect, ink);
}

/// A recent sketch on the start panel: a small file tile, its name and the folder it is in
/// (both cut short to fit). It is called by the file's name.
fn recent_row(ui: &mut egui::Ui, path: &std::path::Path) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let n = theme::neutrals(dark);
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (r, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let hot = response.hovered();
    if response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(r, theme::radius::CONTROL, n.pressed);
    } else if hot {
        ui.painter().rect_filled(r, theme::radius::CONTROL, n.hover);
    }
    // The tile: a sheet with a folded corner.
    let tile = egui::Rect::from_center_size(
        egui::pos2(r.left() + 20.0, r.center().y),
        egui::Vec2::splat(28.0),
    );
    ui.painter().rect_filled(
        tile,
        theme::radius::CONTROL,
        if hot { n.pressed } else { n.control },
    );
    let ink = if hot {
        theme::accent(dark)
    } else {
        n.secondary
    };
    let c = tile.center();
    let (w, h, fold) = (5.0, 6.5, 4.0);
    let stroke = egui::Stroke::new(1.3, ink);
    ui.painter().add(egui::Shape::closed_line(
        vec![
            c + egui::vec2(-w, -h),
            c + egui::vec2(w - fold, -h),
            c + egui::vec2(w, -h + fold),
            c + egui::vec2(w, h),
            c + egui::vec2(-w, h),
        ],
        stroke,
    ));
    ui.painter().add(egui::Shape::line(
        vec![
            c + egui::vec2(w - fold, -h),
            c + egui::vec2(w - fold, -h + fold),
            c + egui::vec2(w, -h + fold),
        ],
        stroke,
    ));
    let painter = ui.painter_at(r);
    let left = tile.right() + 10.0;
    let width = r.right() - 8.0 - left;
    let line = |text: String, size: f32, color| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(size), color);
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        painter.layout_job(job)
    };
    let g = line(name.clone(), theme::size::BODY, n.text);
    painter.galley(egui::pos2(left, r.top() + 5.0), g, n.text);
    let g = line(folder, theme::size::CAPTION, n.tertiary);
    painter.galley(egui::pos2(left, r.top() + 22.0), g, n.tertiary);
    response.on_hover_text(path.to_string_lossy())
}

impl DriftApp {
    /// Whether the start panel should show: nothing drawn, nothing opened, nothing under way.
    fn start_wanted(&self) -> bool {
        self.show_start
            && self.drawing.editor.doc.is_empty()
            && self.drawing.editor.doc.texts().next().is_none()
            && self.drawing.editor.doc.underlays().next().is_none()
            && self.drawing.file.path.is_none()
            && self.tool.kind() == ToolKind::Select
            && !self.drawing.view.sheet_preview
            && self.pending.is_none()
            && self.palette.is_none()
    }

    /// The start panel, centred on the canvas. It goes as soon as there's something to work
    /// on, a tool is picked, or the canvas is clicked.
    pub(crate) fn start_panel(&mut self, ctx: &egui::Context) {
        if !self.show_start {
            return;
        }
        if !self.start_wanted() {
            // Hidden while a prompt or the palette is up; gone for good once work starts.
            if self.pending.is_none() && self.palette.is_none() {
                self.show_start = false;
            }
            return;
        }
        let canvas = self.drawing.view.canvas_rect;
        if !canvas.is_positive() || canvas.width() < 460.0 || canvas.height() < 380.0 {
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut action = None;
        let mut close = false;
        let style = ctx.style_of(ctx.theme());
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        // A card 640 wide (less on a canvas that hasn't the room): the name, what to start
        // from beside what was open lately, and a line of keys at the foot.
        const MARGIN: f32 = 24.0;
        const LEFT: f32 = 216.0;
        const GAP: f32 = 28.0;
        let width = 640.0_f32.min(canvas.width() - 32.0) - 2.0 * MARGIN;
        let shown = egui::Area::new(egui::Id::new("start_panel"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(canvas.center())
            .show(ctx, |ui| {
                theme::dialog_frame(&style)
                    .inner_margin(egui::Margin::same(MARGIN as i8))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            // The wordmark alone: its open D is the icon's, so no tile.
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                wordmark(ui, 40.0, n.text);
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Precision drawing · {VERSION}"
                                    ))
                                    .size(theme::size::LABEL)
                                    .color(n.secondary),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                if theme::close_button(ui).clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(14.0);
                        rule(ui);
                        ui.add_space(12.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            // Create: a new sketch (in metric or imperial), or open one.
                            ui.allocate_ui_with_layout(
                                egui::vec2(LEFT, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(LEFT);
                                    theme::section(ui, "Create");
                                    ui.add_space(2.0);
                                    if ui
                                        .add_sized(
                                            [LEFT, 30.0],
                                            theme::primary_button("New sketch", dark),
                                        )
                                        .on_hover_text(
                                            &match crate::commands::key_of("draw.line").as_str() {
                                                "" => "Start drawing: pick a tool".to_owned(),
                                                k => format!("Start drawing: pick a tool, or press {k} for a line"),
                                            },
                                        )
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                    ui.add_space(4.0);
                                    let units = self.drawing.editor.doc.units();
                                    let options = [(true, "Metric"), (false, "Imperial")];
                                    if let Some(metric) =
                                        theme::segmented(ui, units.length.is_metric(), &options)
                                        && metric != units.length.is_metric()
                                    {
                                        // A blank sketch stays clean: nothing to save yet.
                                        let clean = !self.is_dirty();
                                        self.drawing.editor.set_units(if metric {
                                            drift_core::Units::default()
                                        } else {
                                            drift_core::Units::architectural()
                                        });
                                        if clean {
                                            self.drawing.file.clean_revision =
                                                Some(self.drawing.editor.doc.revision());
                                        }
                                        // And the next new drawings start in them too.
                                        self.new_drawing.units =
                                            NewUnits::of(self.drawing.editor.doc.units());
                                    }
                                    // As tall as the taller of the two, so switching units
                                    // never moves what is below (one wraps, the other not).
                                    let captions = [
                                        "Millimeters; more in File → Drawing settings.",
                                        "Feet and inches; more in File → Drawing settings.",
                                    ];
                                    let caption = |t: &str| {
                                        egui::RichText::new(t)
                                            .size(theme::size::CAPTION)
                                            .color(n.tertiary)
                                    };
                                    let wide = ui.available_width();
                                    let tall = captions
                                        .iter()
                                        .map(|t| {
                                            egui::WidgetText::from(caption(t))
                                                .into_galley(
                                                    ui,
                                                    Some(egui::TextWrapMode::Wrap),
                                                    wide,
                                                    egui::TextStyle::Body,
                                                )
                                                .size()
                                                .y
                                        })
                                        .fold(0.0_f32, f32::max);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(wide, tall),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_min_height(tall);
                                            ui.label(caption(
                                                captions[usize::from(!units.length.is_metric())],
                                            ));
                                        },
                                    );
                                    ui.add_space(10.0);
                                    if ui
                                        .add_sized([LEFT, 28.0], egui::Button::new("Open…"))
                                        .clicked()
                                    {
                                        action = Some(Pending::Open);
                                    }
                                    ui.add_space(1.0);
                                    if ui
                                        .add_sized(
                                            [LEFT, 28.0],
                                            egui::Button::new("Open the example"),
                                        )
                                        .on_hover_text("A dimensioned mounting plate to explore")
                                        .clicked()
                                    {
                                        action = Some(Pending::Example);
                                    }
                                },
                            );
                            ui.add_space(GAP);
                            // Recent sketches: a row each, with a small file tile.
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                theme::section(ui, "Recent");
                                ui.add_space(2.0);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                if self.recent.is_empty() {
                                    ui.label(
                                        egui::RichText::new(
                                            "Sketches you open or save will be listed here.",
                                        )
                                        .color(n.secondary),
                                    );
                                }
                                for (i, path) in self.recent.iter().take(7).enumerate() {
                                    if recent_row(ui, path).clicked() {
                                        action = Some(Pending::Recent(i));
                                    }
                                }
                            });
                        });
                        // A few things worth knowing, on one quiet line at the foot.
                        ui.add_space(18.0);
                        rule(ui);
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            for (k, (keys, what)) in [
                                (app::panels::shortcut("K", false), "finds any command"),
                                ("?".to_owned(), "lists every shortcut"),
                                ("Right-click".to_owned(), "for the selection's menu"),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if k > 0 {
                                    ui.add_space(14.0);
                                }
                                ui.spacing_mut().item_spacing.x = 6.0;
                                theme::keycap(ui, &keys);
                                ui.label(
                                    egui::RichText::new(what)
                                        .size(theme::size::CAPTION)
                                        .color(n.tertiary),
                                );
                            }
                        });
                    });
            });
        // A press on the canvas beside the panel starts work.
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| canvas.contains(p) && !shown.response.rect.contains(p))
        });
        if close || pressed_outside {
            self.show_start = false;
        }
        if let Some(action) = action {
            self.request(action);
            let _ = now;
        }
    }

    /// Version and system details, for bug reports (About shows them).
    fn details(&self) -> String {
        format!(
            "Drift {VERSION}\nRenderer: {}\nSystem: {}\nMemory: {} MB in use",
            renderer_name(&self.backend),
            system_name(),
            self.memory.0 / (1024 * 1024)
        )
    }

    /// A problem report to paste into an email or message: the details and the end of the log
    /// (which holds file names, never drawing contents).
    fn report_text(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        let log = drift_platform::log_file::tail(REPORT_LOG_BYTES);
        #[cfg(target_arch = "wasm32")]
        let log = String::new();
        let mut text = format!(
            "What happened, and what did you expect?\n\n\n--- About ---\n{}\n",
            self.details()
        );
        if !log.is_empty() {
            text.push_str(&format!("\n--- The end of Drift's log ---\n{log}"));
        }
        text
    }

    /// Help → Report a problem: a report to send by email (or paste anywhere), with the details
    /// and the end of the log; or GitHub, for those with an account.
    pub(crate) fn report_window(&mut self, ctx: &egui::Context) {
        if !self.show_report {
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut copied = false;
        theme::dialog(ctx, "Report a problem")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                close = theme::dialog_title(ui, "Report a problem", true);
                ui.add(
                    egui::Label::new(
                        "Copy the report and paste it into an email or message to whoever gave \
                         you Drift, with what happened. It has Drift's version, your system and \
                         the end of Drift's log: file names, never what is in your drawings.",
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let dark = ui.visuals().dark_mode;
                    if ui.add(theme::primary_button("Copy report", dark)).clicked() {
                        ui.ctx().copy_text(self.report_text());
                        copied = true;
                    }
                    if ui
                        .button("Email…")
                        .on_hover_text("A new email with the report in it")
                        .clicked()
                    {
                        ui.ctx()
                            .open_url(egui::OpenUrl::new_tab(mailto(&self.report_text())));
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui
                        .button("Show logs folder")
                        .on_hover_text("To attach the whole log, or crash.log")
                        .clicked()
                    {
                        show_logs_folder();
                    }
                    ui.hyperlink_to("On GitHub…", crate::links::REPORT)
                        .on_hover_text("Bug reports and feature requests, with a GitHub account");
                });
            });
        if close {
            open = false;
        }
        if copied {
            let now = ctx.input(|i| i.time);
            self.set_status(
                "Copied the report: paste it into an email or message".into(),
                false,
                now,
            );
        }
        self.show_report = open;
    }

    /// Help → About Drift: version and system details, for bug reports.
    pub(crate) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let mut open = true;
        let details = self.details();
        let mut copied = false;
        let mut close = false;
        theme::dialog(ctx, "About Drift")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(340.0);
                close = theme::dialog_title(ui, "About Drift", true);
                ui.horizontal(|ui| {
                    let (logo, _) =
                        ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
                    icons::logo(ui.painter(), logo);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        let ink = ui.visuals().strong_text_color();
                        wordmark(ui, 32.0, ink);
                        ui.add_space(4.0);
                        ui.label(format!("Version {VERSION}"));
                        ui.label(egui::RichText::new("Parametric precision drawing for any discipline").weak());
                        ui.label(
                            egui::RichText::new(
                                "© 2026 Christopher Lange. Free software under the GPL, version 3 or later.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "This is a beta: save often, and expect rough edges. Your sketch is \
                         also kept between sessions automatically.",
                    )
                    .small()
                    .weak(),
                );
                theme::section(ui, "Details");
                let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
                theme::row(ui, "Memory", |ui| {
                    ui.label(format!("{:.2} GB in use", gb(self.memory.0)))
                        .on_hover_text(format!(
                            "Drift warns at {:.0} GB and closes itself at {:.0} GB, so a fault \
                             can't exhaust the computer; the sketch is restored next time.",
                            gb(drift_platform::memory::WARN_BYTES),
                            gb(drift_platform::memory::limit())
                        ));
                });
                for line in details.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(": ") {
                        theme::row(ui, k, |ui| {
                            ui.label(v);
                        });
                    }
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui
                        .button("Copy details")
                        .on_hover_text("For a bug report")
                        .clicked()
                    {
                        ui.ctx().copy_text(details.clone());
                        copied = true;
                    }
                    if ui
                        .button("Licenses…")
                        .on_hover_text("The fonts and open-source software Drift is built with")
                        .clicked()
                    {
                        self.show_licences = true;
                    }
                    ui.hyperlink_to("Website", crate::links::WEBSITE);
                    ui.hyperlink_to("User guide", crate::links::GUIDE);
                    ui.hyperlink_to("License", crate::links::LICENCE)
                        .on_hover_text("Drift's license: GPL-3.0-or-later, with no warranty");
                    ui.hyperlink_to("Source code", crate::links::SOURCE)
                        .on_hover_text("Drift's source code, which the GPL lets you change and share");
                });
            });
        if close {
            open = false;
        }
        if copied {
            let now = ctx.input(|i| i.time);
            self.set_status("Copied the details".into(), false, now);
        }
        self.show_about = open;
    }

    /// About → Licences: the third-party notices, as shipped in THIRD-PARTY-NOTICES.txt.
    pub(crate) fn licences_window(&mut self, ctx: &egui::Context) {
        if !self.show_licences {
            return;
        }
        let mut open = true;
        let mut close = false;
        theme::dialog(ctx, "Licenses")
            .open(&mut open)
            .resizable(true)
            .default_size([620.0, 480.0])
            .show(ctx, |ui| {
                close = theme::dialog_title(ui, "Licenses", true);
                ui.label(
                    egui::RichText::new(
                        "The licenses and copyright notices of the fonts and crates Drift is \
                         built with.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                // Ten thousand lines: lay out only the ones in view.
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let row_height = ui.fonts_mut(|f| f.row_height(&font));
                let lines: Vec<&str> = NOTICES.lines().collect();
                ui.spacing_mut().item_spacing.y = 0.0;
                theme::scroll_both_rows(
                    ui,
                    egui::ScrollArea::both().auto_shrink(false),
                    row_height,
                    lines.len(),
                    |ui, rows| {
                        for line in &lines[rows] {
                            ui.add(
                                egui::Label::new(egui::RichText::new(*line).monospace()).extend(),
                            );
                        }
                    },
                );
            });
        self.show_licences = open && !close;
    }

    /// Preferences, open at `page`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn show_preferences(&mut self, ctx: &egui::Context, page: PrefsPage) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("preferences_page"), page));
        self.show_settings = true;
    }

    /// Edit → Preferences: how Drift works on this computer (what the canvas shows is in
    /// the View menu, and a drawing's own rules in Drawing settings).
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        let mut close = false;
        // The page shown, kept while the app runs.
        let key = egui::Id::new("preferences_page");
        let mut page = ctx
            .data(|d| d.get_temp::<PrefsPage>(key))
            .unwrap_or_default();
        theme::dialog(ctx, "Preferences")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(560.0);
                close = theme::dialog_title(ui, "Preferences", true);
                let room = (ctx.content_rect().height() - 140.0).clamp(200.0, 520.0);
                ui.horizontal_top(|ui| {
                    // Categories down the left, the page's settings at the right.
                    ui.allocate_ui_with_layout(
                        egui::vec2(140.0, room),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(140.0, room));
                            ui.spacing_mut().item_spacing.y = 2.0;
                            // In groups, a gap between, as Blender's preferences are: how it
                            // looks, how it works, input, and the app itself.
                            for (k, group) in PrefsPage::GROUPS.iter().enumerate() {
                                if k > 0 {
                                    ui.add_space(10.0);
                                }
                                for &p in *group {
                                    if theme::list_row(ui, page == p, p.label()).clicked() {
                                        page = p;
                                    }
                                }
                            }
                        },
                    );
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    // A column of its own: the row's layout would lay the settings out
                    // side by side.
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, room),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            theme::scroll(
                                ui,
                                egui::ScrollArea::vertical()
                                    .id_salt(("preferences", page))
                                    .max_height(room)
                                    .min_scrolled_height(room)
                                    .auto_shrink([false, false]),
                                |ui| {
                                    ui.push_id("preferences", |ui| self.settings(ui, page));
                                },
                            );
                        },
                    );
                });
            });
        ctx.data_mut(|d| d.insert_temp(key, page));
        self.show_settings = open && !close;
    }

    /// File → Drawing settings: what is saved with this drawing (who it is for, its units,
    /// its drafting style, how its areas and fills behave, and the lists its sheets share),
    /// apart from Preferences, which are the app's. Pages down the left, as Preferences has.
    pub(crate) fn drawing_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_drawing_settings {
            return;
        }
        let mut open = true;
        let mut close = false;
        // The page shown, kept while the app runs.
        let key = egui::Id::new(DrawingPage::KEY);
        let mut page = ctx
            .data(|d| d.get_temp::<DrawingPage>(key))
            .unwrap_or_default();
        theme::dialog(ctx, "Drawing settings")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(560.0);
                close = theme::dialog_title(ui, "Drawing settings", true);
                let room = (ctx.content_rect().height() - 140.0).clamp(200.0, 520.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(140.0, room),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(140.0, room));
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for (k, group) in DrawingPage::GROUPS.iter().enumerate() {
                                if k > 0 {
                                    ui.add_space(10.0);
                                }
                                for &p in *group {
                                    if theme::list_row(ui, page == p, p.label()).clicked() {
                                        page = p;
                                    }
                                }
                            }
                            // What these are saved with, at the foot.
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&self.drawing.file.name).small().weak(),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(
                                    "These are saved with the drawing. How Drift works on \
                                     this computer is in Edit → Preferences",
                                );
                            });
                        },
                    );
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, room),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            theme::scroll(
                                ui,
                                egui::ScrollArea::vertical()
                                    .id_salt(("drawing_settings", page))
                                    .max_height(room)
                                    .min_scrolled_height(room)
                                    .auto_shrink([false, false]),
                                |ui| {
                                    ui.push_id("drawing_settings", |ui| {
                                        self.drawing_settings_page(ui, page);
                                    });
                                },
                            );
                        },
                    );
                });
            });
        ctx.data_mut(|d| d.insert_temp(key, page));
        self.show_drawing_settings = open && !close;
    }

    fn drawing_settings_page(&mut self, ui: &mut egui::Ui, page: DrawingPage) {
        match page {
            DrawingPage::Project => self.project_section(ui),
            DrawingPage::Sheets => {
                self.sheet_masters_section(ui);
                self.revisions_list(ui);
                self.keynotes_section(ui);
            }
            DrawingPage::Units => self.units_section(ui),
            DrawingPage::Drafting => self.drafting_section(ui),
            DrawingPage::Areas => self.rules_section(ui),
            DrawingPage::Walls => self.walls_section(ui),
            DrawingPage::Styles => {
                self.named_styles_section(ui);
                self.view_templates_section(ui);
            }
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui, page: PrefsPage) {
        match page {
            PrefsPage::General => {
                self.new_drawing_prefs(ui);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.blender_prefs(ui);
                    self.updates_section(ui);
                }
            }
            PrefsPage::Interface => self.interface_prefs(ui),
            PrefsPage::Editing => self.editing_prefs(ui),
            PrefsPage::Input => {
                self.mouse_prefs(ui);
                self.keyboard_prefs(ui);
            }
            #[cfg(not(target_arch = "wasm32"))]
            PrefsPage::Blocks => self.block_prefs(ui),
            PrefsPage::Experimental => {
                self.model_prefs(ui);
                self.room_views_prefs(ui);
                #[cfg(not(target_arch = "wasm32"))]
                self.link_prefs(ui);
            }
        }
        ui.add_space(4.0);
    }

    /// Preferences → Interface: how Drift looks and moves, and the pointer's crosshair.
    fn interface_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Appearance");
        theme::appearance(ui);
        self.sheet_paper_prefs(ui);
        theme::section(ui, "Motion");
        crate::theme::checkbox(ui, &mut self.animate_solves, "Animate solves").on_hover_text(
            "When a typed value, a new relation, an undo or a redo moves geometry, it eases \
             into place instead of jumping. Only the drawing moves: picking and readouts use \
             where things are at once. Never while dragging. Zooms a click or a command asks \
             for ease too",
        );
        if drift_platform::reduce_motion() {
            ui.label(
                egui::RichText::new(
                    "Your system asks for reduced motion, so nothing animates whatever this says.",
                )
                .small()
                .weak(),
            );
        }
        theme::section(ui, "Crosshair");
        self.crosshair_prefs(ui);
        theme::section(ui, "Blocks panel");
        theme::row(ui, "Thumbnails", |ui| {
            let sizes = crate::app::blocks_ui::BlockTiles::ALL;
            if let Some(size) = theme::segmented(ui, self.block_tiles, &sizes) {
                self.block_tiles = size;
            }
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "What the canvas shows (grid, end points, dimensions, relations, line \
                 weights, status colors) and snapping to the grid are in the View menu.",
            )
            .small()
            .weak(),
        );
    }

    /// Preferences → General → New drawings: what a new drawing starts with (#495).
    fn new_drawing_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "New drawings");
        let options = [
            (NewUnits::Metric, "Metric (mm)"),
            (NewUnits::Imperial, "Imperial (ft-in)"),
        ];
        let mut chosen = None;
        theme::row(ui, "Units", |ui| {
            chosen = theme::segmented(ui, self.new_drawing.units, &options);
        });
        if let Some(units) = chosen {
            self.new_drawing.units = units;
            // A blank drawing nothing has been done to yet starts again in them.
            self.refresh_untouched_drawing();
        }
        ui.label(
            egui::RichText::new(
                "Opening a file keeps its own units. One drawing's units are in File → \
                 Drawing settings.",
            )
            .small()
            .weak(),
        );
        // The title block logo (#429): the last one chosen for a drawing, until cleared here.
        let doc_logo = self.drawing.editor.doc.logo();
        let has = !self.new_drawing.logo.is_empty();
        let same = self.new_drawing.logo == doc_logo;
        let (mut take, mut clear) = (false, false);
        theme::row(ui, "Logo", |ui| {
            ui.label(
                egui::RichText::new(match (has, same) {
                    (false, _) => "None",
                    (true, true) => "This drawing's",
                    (true, false) => "Chosen earlier",
                })
                .weak(),
            );
            take = ui
                .add_enabled(
                    !doc_logo.is_empty() && !same,
                    egui::Button::new("Use this drawing's"),
                )
                .on_hover_text("Start new drawings with this drawing's title block logo")
                .clicked();
            clear = has
                && ui
                    .button("Clear")
                    .on_hover_text(
                        "Start new drawings without a logo (drawings that have one keep it)",
                    )
                    .clicked();
        });
        if take {
            let logo = self.drawing.editor.doc.logo().to_owned();
            self.new_drawing.set_logo(logo);
        } else if clear {
            self.new_drawing.set_logo(String::new());
        }
        if take || clear {
            self.refresh_untouched_drawing();
        }
        ui.label(
            egui::RichText::new(
                "A logo chosen for a sheet's title block is kept for new drawings. Removing \
                 it from a drawing leaves it here.",
            )
            .small()
            .weak(),
        );
        // The title block template new sheets start with (#445): the last one loaded.
        let shown = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheet(id))
            .and_then(|s| s.template.clone().filter(|_| s.template().is_some()));
        let default = self.new_drawing.title_block.clone();
        let same = shown.as_deref() == default.as_deref();
        let (mut take, mut clear) = (false, false);
        theme::row(ui, "Title block", |ui| {
            let name = match default.as_deref() {
                None => "Modern (built in)".to_owned(),
                Some(t) if t.name.trim().is_empty() => "A template".to_owned(),
                Some(t) => t.name.clone(),
            };
            ui.label(egui::RichText::new(name).weak());
            take = ui
                .add_enabled(
                    shown.is_some() && !same,
                    egui::Button::new("Use this sheet's"),
                )
                .on_hover_text("Start new sheets with the title block template of the sheet shown")
                .clicked();
            clear = default.is_some()
                && ui
                    .button("Clear")
                    .on_hover_text(
                        "Start new sheets with the built-in modern title block (sheets that \
                         have a template keep it)",
                    )
                    .clicked();
        });
        if take {
            self.new_drawing.title_block = shown;
        } else if clear {
            self.new_drawing.title_block = None;
        }
        ui.label(
            egui::RichText::new(
                "A title block template loaded onto a sheet is kept for new sheets, in any \
                 drawing. One loaded into a title block master isn't. A new sheet follows the \
                 last sheet's master, if it has one.",
            )
            .small()
            .weak(),
        );
    }

    /// Preferences → Editing → Selection: what picking an object does to the layers
    /// (drift-releases#19).
    fn layer_prefs(&mut self, ui: &mut egui::Ui) {
        use crate::layers_ui::LayerOnPick;
        ui.add_space(4.0);
        ui.label("Layer of a selected object");
        egui::ComboBox::from_id_salt("layer_on_pick")
            .icon(crate::theme::combo_icon)
            .selected_text(self.layer_on_pick.label())
            .width(ui.available_width().min(280.0))
            .show_ui(ui, |ui| {
                for mode in LayerOnPick::ALL {
                    ui.selectable_value(&mut self.layer_on_pick, mode, mode.label());
                }
            });
        ui.label(egui::RichText::new(self.layer_on_pick.hint()).weak());
        ui.label(
            egui::RichText::new(
                "Make its layer current, in the right-click menu and the command palette, \
                 does it for one pick whatever is chosen here.",
            )
            .small()
            .weak(),
        );
    }

    /// Preferences → Editing → Selection: where temporary dimensions of walls and openings
    /// measure from.
    fn temp_dim_prefs(&mut self, ui: &mut egui::Ui) {
        use drift_edit::temp_dims::{OpeningEnds, WallEnds};
        let prefs = &mut self.drawing.editor.prefs.temp_dims;
        ui.add_enabled_ui(self.show_temp_dims, |ui| {
            ui.label("Temporary dimensions measure walls from");
            let walls = [
                (WallEnds::Faces, "Faces"),
                (WallEnds::Centrelines, "Centerlines"),
            ];
            if let Some(to) = theme::segmented(ui, prefs.walls, &walls) {
                prefs.walls = to;
            }
            ui.label("and openings from");
            let openings = [
                (OpeningEnds::Middle, "Their middle"),
                (OpeningEnds::Jambs, "Their jambs"),
            ];
            if let Some(to) = theme::segmented(ui, prefs.openings, &openings) {
                prefs.openings = to;
            }
        });
    }

    /// Preferences → Editing: relations, snapping, moving and selecting.
    fn editing_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Relations");
        crate::theme::checkbox(
            ui,
            &mut self.drawing.editor.prefs.auto_relations,
            "Add relations automatically while drawing",
        )
        .on_hover_text(format!(
            "Horizontal, vertical, coincident, tangent and so on, as you snap{}",
            crate::commands::key_suffix("view.auto_relations")
        ));
        crate::theme::checkbox(
            ui,
            &mut self.drawing.editor.prefs.auto_merge,
            "Join points dropped on points",
        )
        .on_hover_text(
            format!("Auto merge: a dragged point dropped on another, or a line or arc drawn on another shape's point, shares it (on the same layer only). Ctrl flips it for one drop{}", crate::commands::key_suffix("view.auto_merge")),
        );
        theme::section(ui, "Snapping");
        self.smart_guides_settings(ui);
        ui.horizontal(|ui| {
            ui.label("Angle snap");
            let mut options = vec![(None, "Off".to_owned())];
            options.extend(crate::ANGLE_STEPS.map(|s| (Some(s), format!("{s}°"))));
            let options: Vec<(Option<f64>, &str)> =
                options.iter().map(|(v, l)| (*v, l.as_str())).collect();
            if let Some(step) = theme::segmented(ui, self.angle_snap, &options) {
                self.angle_snap = step;
            }
        });
        crate::theme::checkbox(
            ui,
            &mut self.round_scale,
            "Round sizes when scaling with dimensions (Alt)",
        )
        .on_hover_text(
            "A scale handle with Alt steps the picked geometry's width and height through \
             round sizes in the document's units, finer as you zoom in. Off: any size",
        );
        theme::section(ui, "Move");
        self.nudge_prefs(ui);
        crate::theme::checkbox(ui, &mut self.g_base_point, "G picks a base point first")
            .on_hover_text(
                "On: G works like B during a move: click a base point, then the destination \
                 (snaps apply to both). Nothing moves until the base point is picked; Esc \
                 cancels. Off: G grabs from where the pointer is",
            );
        crate::theme::checkbox(
            ui,
            &mut self.show_began,
            "Show where a move, rotate or scale began",
        )
        .on_hover_text(
            "A faint outline of the picked geometry stays where it started until you place it",
        );
        crate::theme::checkbox(
            ui,
            &mut self.simplify_imports,
            "Simplify files as they are imported",
        )
        .on_hover_text(
            "On: what a DXF, DWG, PDF or SVG brings in is cleaned up at once (lines in pieces \
             joined, segments round a circle made an arc, curves drawn twice dropped), as its \
             own undo step, with a panel to change or undo it. A file with nothing wrong \
             shows nothing. Off: files come in as drawn; Simplify is in the command palette",
        );
        theme::section(ui, "Selection");
        ui.label("Click picks");
        let picks = self.drawing.editor.prefs.pick_chains;
        let options = [(false, "Single curve"), (true, "Whole chain")];
        if let Some(chains) = theme::segmented(ui, picks, &options) {
            self.set_pick_chains(chains, ui.input(|i| i.time));
        }
        ui.label(
            egui::RichText::new(
                "Whole chain: a curve and all it is joined to end to end. Tab or a \
                 double-click takes the one curve. Walls pick by segment either way.",
            )
            .small()
            .weak(),
        );
        ui.add_space(6.0);
        crate::theme::checkbox(
            ui,
            &mut self.show_temp_dims,
            "Show temporary dimensions on the picked geometry",
        )
        .on_hover_text(
            "Pick one line, circle, arc, wall or opening to see its size and how far it is \
             from its neighbors. Click a value to type a new one (the picked geometry moves), \
             the lock to keep it as a dimension, and drag the square at its far end onto other \
             geometry to measure to that. At walls and openings, click a square to step it \
             between faces and centerline, or jambs and middle",
        );
        self.temp_dim_prefs(ui);
        crate::theme::checkbox(
            ui,
            &mut self.show_quick_bar,
            "Show the quick-constrain bar for the picked geometry",
        )
        .on_hover_text(
            "With the Select tool, the relations and dimensions that fit what is picked are \
             offered on a bar at the foot of the canvas, as they are in the Inspector",
        );
        self.layer_prefs(ui);
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "How a drawing's areas and fills behave is saved with it, in File → Drawing \
                 settings.",
            )
            .small()
            .weak(),
        );
    }

    /// Preferences → Input → Navigation: how the wheel and trackpad move the view.
    fn mouse_prefs(&mut self, ui: &mut egui::Ui) {
        use crate::app::view::WheelMode;
        theme::section(ui, "Navigation");
        let options = WheelMode::ALL.map(|m| (m, m.label()));
        if let Some(mode) = theme::segmented(ui, self.wheel.mode, &options) {
            self.wheel.mode = mode;
        }
        ui.label(
            egui::RichText::new(match self.wheel.mode {
                WheelMode::Auto => {
                    "A mouse wheel zooms; two fingers on a trackpad pan, and a pinch zooms."
                }
                WheelMode::Zoom => {
                    "Scrolling always zooms (if a trackpad isn't recognized as one, or you \
                     prefer it)."
                }
                WheelMode::Pan => "Scrolling always pans; Ctrl + scroll zooms.",
            })
            .weak(),
        );
        ui.label(
            egui::RichText::new("The middle mouse button drags the view either way.")
                .small()
                .weak(),
        );
        crate::theme::checkbox(
            ui,
            &mut self.shift_click_base,
            "Shift+right-click sets the coordinate base",
        )
        .on_hover_text(
            "With the Select tool, Shift+right-click a straight line, a wall or a block copy and \
             X and Y follow it; on empty canvas it clears the base. Off: it opens the menu, as a \
             right-click does",
        );
    }

    /// Drawing settings → Closed areas and fills: the drawing's rules (saved with it).
    fn rules_section(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Closed areas and fills");
        let mut rules = self.drawing.editor.doc.rules();
        crate::theme::checkbox(
            ui,
            &mut rules.regions_by_layer,
            "Find closed areas on each layer separately",
        )
        .on_hover_text(
            "On: an area is closed only by curves on one layer, so furniture, notes or \
             hatching on other layers don't cut it up or close it. Its outline must then be \
             all on one layer (a door line on another layer leaves a wall open)",
        );
        crate::theme::checkbox(
            ui,
            &mut rules.regions_need_fill,
            "Pick an area only where it is filled or hatched",
        )
        .on_hover_text(
            "On: a click inside a solid fill or hatch picks it, and a click inside an empty \
             outline picks nothing (box selection starts there). Off: it picks the area, to \
             measure it",
        );
        crate::theme::checkbox(
            ui,
            &mut rules.stacked_fills,
            "Fills cover what is beneath them",
        )
        .on_hover_text(
            "On: each solid fill or hatch is drawn over everything below it, with its \
                 outline on top, as a drawing program stacks shapes. Off: every fill is drawn \
                 under every curve",
        );
        ui.add_space(4.0);
        ui.label("When an edit divides a filled area")
            .on_hover_text(DIVIDED_TIP);
        let options = [
            (false, "Keep whole and flag"),
            (true, "Follow where it was first clicked"),
        ];
        if let Some(follow) = theme::segmented(ui, rules.follow_divided_fills, &options) {
            rules.follow_divided_fills = follow;
        }
        self.drawing.editor.change_rules(|r| *r = rules);
        // What counts as closed (Check sketch finds the gaps wider than this).
        ui.add_space(4.0);
        self.gap_tolerance_row(ui);
        ui.add_space(8.0);
        let rules = self.drawing.editor.doc.rules();
        if rules == self.new_rules {
            // (Nothing to press: said, not a greyed button with no reason on it.)
            theme::hint(ui, "New drawings on this computer start with these rules.");
        } else if ui
            .button("Use these rules for new drawings")
            .on_hover_text(
                "Start new drawings (and older files) with these rules and this gap tolerance, \
                 on this computer",
            )
            .clicked()
        {
            self.new_rules = rules;
        }
    }
}

/// What each way of dividing a filled area does: the choice's tooltip.
const DIVIDED_TIP: &str = "Keep whole and flag: the fill or hatch keeps covering the whole area \
     and is marked \"Covers 2 areas\"; pick it to fit it to one area, split it, or keep it \
     whole.\nFollow where it was first clicked: it takes the area its seed is in; the rest is \
     left empty, and a notice says so. A curve drawn across it leaves it whole.";

/// The pages of Drawing settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum DrawingPage {
    /// Who the drawing is for, and what its title blocks say.
    #[default]
    Project,
    /// What its sheets share: title block masters, revisions and keynotes.
    Sheets,
    Units,
    /// How its dimensions and notes are drawn.
    Drafting,
    /// Closed areas and fills.
    Areas,
    /// How high its walls are, and the sizes its openings come in.
    Walls,
    /// Named styles and view templates.
    Styles,
}

impl DrawingPage {
    /// Where the page shown is kept while the app runs.
    pub(crate) const KEY: &'static str = "drawing_settings_page";

    /// The pages in the sidebar, in groups: the project and its sheets, how the drawing is
    /// drawn, and the styles its things follow.
    const GROUPS: &[&[DrawingPage]] = &[
        &[DrawingPage::Project, DrawingPage::Sheets],
        &[
            DrawingPage::Units,
            DrawingPage::Drafting,
            DrawingPage::Areas,
            DrawingPage::Walls,
        ],
        &[DrawingPage::Styles],
    ];

    fn label(self) -> &'static str {
        match self {
            DrawingPage::Project => "Project",
            DrawingPage::Sheets => "Sheets",
            DrawingPage::Units => "Units",
            DrawingPage::Drafting => "Drafting",
            DrawingPage::Areas => "Areas and fills",
            DrawingPage::Walls => "Walls",
            DrawingPage::Styles => "Styles",
        }
    }
}

/// The pages of Preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PrefsPage {
    #[default]
    General,
    Interface,
    Editing,
    Input,
    /// The block library's folders.
    #[cfg(not(target_arch = "wasm32"))]
    Blocks,
    Experimental,
}

impl PrefsPage {
    /// The pages in the sidebar, in groups as Blender's are: the app, how it looks and works,
    /// input, and what is still taking shape.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) const GROUPS: &[&[PrefsPage]] = &[
        &[PrefsPage::General],
        &[PrefsPage::Interface, PrefsPage::Editing, PrefsPage::Blocks],
        &[PrefsPage::Input],
        &[PrefsPage::Experimental],
    ];
    #[cfg(target_arch = "wasm32")]
    const GROUPS: &[&[PrefsPage]] = &[
        &[PrefsPage::General],
        &[PrefsPage::Interface, PrefsPage::Editing],
        &[PrefsPage::Input],
        &[PrefsPage::Experimental],
    ];

    fn label(self) -> &'static str {
        match self {
            PrefsPage::General => "General",
            PrefsPage::Interface => "Interface",
            PrefsPage::Editing => "Editing",
            PrefsPage::Input => "Input",
            #[cfg(not(target_arch = "wasm32"))]
            PrefsPage::Blocks => "Blocks",
            PrefsPage::Experimental => "Experimental",
        }
    }
}

/// How much of the log's end goes in a problem report.
#[cfg(not(target_arch = "wasm32"))]
const REPORT_LOG_BYTES: usize = 6 * 1024;

/// A `mailto:` link for a new email holding `body` (cut short to what mail programs take, at a
/// line), to whoever the tester sends it to.
fn mailto(body: &str) -> String {
    const MAX: usize = 1800;
    let body = if body.len() > MAX {
        let mut end = MAX;
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        let cut = &body[..end];
        &cut[..cut.rfind('\n').unwrap_or(cut.len())]
    } else {
        body
    };
    let encode = |s: &str| -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    format!(
        "mailto:{}?subject={}&body={}",
        crate::links::REPORT_EMAIL,
        encode(&format!("Drift {VERSION}: a problem")),
        encode(body)
    )
}

/// Show Drift's data folder, where `drift.log` and `crash.log` are, in Explorer or the Finder.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn show_logs_folder() {
    let Some(log) = drift_platform::log_file::path() else {
        return;
    };
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if log.exists() {
        crate::app::recovery::reveal(&log);
    } else if let Some(dir) = log.parent() {
        crate::app::recovery::reveal(dir);
    }
}

#[cfg(test)]
mod report_tests {
    use super::*;

    #[test]
    fn the_notices_unpack_to_the_file() {
        let file = include_str!("../../../../THIRD-PARTY-NOTICES.txt");
        assert!(
            *NOTICES == file,
            "{} bytes of {}",
            NOTICES.len(),
            file.len()
        );
    }

    #[test]
    fn the_report_email_is_a_short_encoded_link() {
        let long = format!("line one & two\n{}", "x ".repeat(2000));
        let link = mailto(&long);
        assert!(link.starts_with("mailto:"), "{link}");
        // Cut short at a line: the long one goes.
        assert!(link.ends_with("body=line%20one%20%26%20two"), "{link}");
        assert!(!link.contains(' ') && !link.contains('\n'));
        assert!(link.len() < 6000);
    }
}
