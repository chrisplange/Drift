//! The model in 3D, beside the sheet its views make: dragged to turn it about, its faces lighting
//! up under the pointer, one clicked becoming the front. When the front changes, however it
//! does, the model swings round to it.

use std::collections::BTreeSet;

use drift_core::DVec3;
use drift_io::model::{Camera, Faces, Lens, Mesh, Shot, Solid, Target, Turn};
use eframe::egui::Color32;
use glam::{DMat3, DQuat};

use crate::*;

/// How long it takes to swing round, in seconds: longer than a solve's, for it is further.
const SWING: f64 = 0.4;
/// Where it is looked at from: this far round to the right of the front, and above it. (Less
/// than an isometric view's, so the front looks like the front.)
const HOME: (f64, f64) = (0.55, 0.42);
/// The nearest it can be looked at.
const CLOSEST: f64 = 12.0;

/// How the model is looked at, over how it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    /// Round it to the right, and above it, in radians.
    round: f64,
    above: f64,
    /// Times its size when it just fits, and where its middle is from the pane's, in points.
    zoom: f64,
    off: egui::Vec2,
}

impl Look {
    const HOME: Look = Look {
        round: HOME.0,
        above: HOME.1,
        zoom: 1.0,
        off: egui::Vec2::ZERO,
    };

    /// The way it is seen, from the file's axes.
    fn seen(&self, turn: &Turn) -> DQuat {
        let (sin, cos) = self.round.sin_cos();
        let right = DVec3::new(cos, sin, 0.0);
        let level = DVec3::new(sin, -cos, 0.0);
        let (sin, cos) = self.above.sin_cos();
        let toward = level * cos + DVec3::Z * sin;
        let camera = turn.camera(Camera {
            right,
            up: toward.cross(right),
            toward,
        });
        DQuat::from_mat3(&DMat3::from_cols(camera.right, camera.up, camera.toward)).normalize()
    }
}

/// What it was drawn with last, and what came of that.
struct Drawn {
    lens: Lens,
    lit: BTreeSet<u32>,
    /// How much those are lit, and on what theme.
    glow: f32,
    dark: bool,
    shot: Shot,
    lines: Vec<Vec<DVec2>>,
    texture: egui::TextureHandle,
}

pub(super) struct Model3d {
    solid: Solid,
    look: Look,
    /// How the model was turned at the last frame, and how it was seen.
    turn: Option<Turn>,
    seen: DQuat,
    zoomed: (f64, egui::Vec2),
    /// The swing under way: how it was seen as that began, and when.
    from: Option<(DQuat, (f64, egui::Vec2), f64)>,
    /// It swings to a new front, not only back to how it is looked at from at first.
    fresh: bool,
    lit: BTreeSet<u32>,
    dragged: bool,
    drawn: Option<Drawn>,
    #[cfg(test)]
    pub(super) rect: egui::Rect,
}

impl Model3d {
    pub(super) fn new(solid: Solid) -> Self {
        Self {
            solid,
            look: Look::HOME,
            turn: None,
            seen: DQuat::IDENTITY,
            zoomed: (1.0, egui::Vec2::ZERO),
            from: None,
            fresh: false,
            lit: BTreeSet::new(),
            dragged: false,
            drawn: None,
            #[cfg(test)]
            rect: egui::Rect::NOTHING,
        }
    }
}

/// What the pointer is doing to the model.
#[derive(Default)]
pub(super) struct Pointed {
    pub over: Option<Target>,
    pub clicked: bool,
}

/// The model, and what is asked of it for this frame.
pub(super) struct Subject<'a> {
    pub mesh: &'a Mesh,
    pub faces: &'a Faces,
    pub turn: Turn,
    /// Half its size as it is turned, in the file's units.
    pub half: DVec3,
    /// What the pointer is over in the sheet beside it.
    pub lit: Option<Target>,
    pub animate: bool,
}

impl Model3d {
    /// Whether it has been turned about or gone nearer to.
    pub(super) fn is_moved(&self) -> bool {
        self.look != Look::HOME
    }

    /// How far a swing has got, 0 to 1 (1 with none under way).
    pub(super) fn swung(&self, now: f64) -> f64 {
        let t = self.from.map_or(1.0, |(.., at)| (now - at) / SWING);
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How far a swing to a new front has got, 0 to 1: how much of the new sheet shows.
    pub(super) fn unveiled(&self, now: f64) -> f64 {
        if self.fresh { self.swung(now) } else { 1.0 }
    }

    /// Back to where it is looked at from at first.
    pub(super) fn go_home(&mut self, now: f64, animate: bool) {
        self.look = Look::HOME;
        self.fresh = false;
        self.from = animate.then_some((self.seen, self.zoomed, now));
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, size: egui::Vec2, of: &Subject) -> Pointed {
        let now = ui.input(|i| i.time);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        response.widget_info(|| {
            let name = "The model in 3D: arrow keys turn it";
            egui::WidgetInfo::labeled(egui::WidgetType::Other, true, name)
        });
        #[cfg(test)]
        {
            self.rect = rect;
        }
        if self.turn != Some(of.turn) {
            if self.turn.is_some() {
                self.go_home(now, of.animate);
                self.fresh = true;
            }
            self.turn = Some(of.turn);
        }
        self.moved(ui, rect, &response);

        // Where it is seen from now.
        let to = self.look.seen(&of.turn);
        let swung = self.swung(now);
        if swung >= 1.0 {
            self.from = None;
        }
        (self.seen, self.zoomed) = match self.from {
            Some((seen, (zoom, off), _)) => {
                ui.ctx().request_repaint();
                (
                    seen.slerp(to, swung),
                    (
                        zoom + (self.look.zoom - zoom) * swung,
                        off + (self.look.off - off) * swung as f32,
                    ),
                )
            }
            None => (to, (self.look.zoom, self.look.off)),
        };
        let swinging = self.from.is_some();

        let solid = &self.solid;
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let axes = DMat3::from_quat(self.seen);
        let room = f64::from(rect.width().min(rect.height())) * ppp;
        let middle = rect.size() * 0.5 + self.zoomed.1;
        let lens = Lens {
            camera: Camera {
                right: axes.x_axis,
                up: axes.y_axis,
                toward: axes.z_axis,
            },
            px: room * 0.5 * 0.98 * self.zoomed.0 / solid.radius().max(f64::MIN_POSITIVE),
            middle: DVec2::new(f64::from(middle.x), f64::from(middle.y)) * ppp,
            size: [
                (f64::from(rect.width()) * ppp) as usize,
                (f64::from(rect.height()) * ppp) as usize,
            ],
        };
        // The picture's pixels on the screen's.
        let corner = (rect.min.to_vec2() * ppp as f32).round() / ppp as f32;
        let on_screen =
            |p: DVec2| corner.to_pos2() + egui::vec2((p.x / ppp) as f32, (p.y / ppp) as f32);

        // (Not as it swings: what is under the pointer then is only passing.)
        let still = !swinging && !response.dragged();
        let shot = match &self.drawn {
            Some(d) if d.lens == lens => None,
            _ => Some(Shot::new(of.mesh, of.faces, solid, &lens)),
        };
        let seen = shot.as_ref().or(self.drawn.as_ref().map(|d| &d.shot));
        let over = pointed_at(&response).filter(|_| still).and_then(|p| {
            let p = (p - corner.to_pos2()) * ppp as f32;
            seen?.at(DVec2::new(f64::from(p.x), f64::from(p.y)))
        });
        let toward = lens.camera.toward;
        let over = over.map(|face| of.faces.target(face, &of.turn, toward));
        // What was clicked stays lit as it comes round, and fades as it gets there.
        let mut glow = 1.0;
        if swinging {
            glow = 1.0 - swung as f32;
        } else {
            let lit = over
                .or(of.lit)
                .filter(|t| t.side != Some(drift_io::model::Side::Front));
            self.lit = lit.map_or_else(BTreeSet::new, |t| of.faces.lit(&t, &of.turn));
        }

        let dark = ui.visuals().dark_mode;
        self.drawn = self.redrawn(ui, of, lens, shot, glow, dark);
        let painter = ui.painter_at(rect);
        let back = if dark {
            ui.visuals().extreme_bg_color
        } else {
            ui.visuals().faint_bg_color
        };
        painter.rect_filled(rect, 4.0, back);
        self.name_front(ui, &painter, of, &on_screen);
        if let Some(d) = &self.drawn {
            let [w, h] = d.shot.size.map(|n| n as f64);
            let place =
                egui::Rect::from_min_max(on_screen(DVec2::ZERO), on_screen(DVec2::new(w, h)));
            let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(d.texture.id(), place, whole, Color32::WHITE);
            let ink = if dark {
                Color32::from_gray(18)
            } else {
                Color32::from_gray(45)
            };
            let stroke = egui::Stroke::new(1.1, ink);
            painter.extend(
                d.lines
                    .iter()
                    .map(|l| egui::Shape::line(l.iter().map(|p| on_screen(*p)).collect(), stroke)),
            );
        }
        if response.has_focus() {
            let stroke = ui.visuals().selection.stroke;
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
        }
        // Said until it has been done.
        if !self.dragged {
            painter.text(
                rect.center_top() + egui::vec2(0.0, 8.0),
                egui::Align2::CENTER_TOP,
                "Drag to turn it",
                egui::FontId::proportional(11.0),
                ui.visuals().weak_text_color(),
            );
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if over.is_some_and(|t| t.side != Some(drift_io::model::Side::Front)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        Pointed {
            over,
            clicked: response.clicked() && over.is_some(),
        }
    }

    /// Turn it with a drag or the arrow keys, and go nearer with a pinch or Ctrl and the wheel.
    fn moved(&mut self, ui: &egui::Ui, rect: egui::Rect, response: &egui::Response) {
        let mut by = egui::Vec2::ZERO;
        if response.dragged() {
            // Its near side goes with the pointer: across the pane is half way round.
            by = response.drag_delta() * std::f32::consts::PI / rect.width().max(1.0);
        }
        if response.has_focus() {
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            ui.input(|i| {
                let step = std::f32::consts::PI / 12.0;
                let times = |key| i.num_presses(key) as f32 * step;
                by.x += times(egui::Key::ArrowRight) - times(egui::Key::ArrowLeft);
                by.y += times(egui::Key::ArrowDown) - times(egui::Key::ArrowUp);
            });
        }
        if by != egui::Vec2::ZERO {
            self.dragged = true;
            self.look.round = (self.look.round - f64::from(by.x)).rem_euclid(std::f64::consts::TAU);
            let most = std::f64::consts::FRAC_PI_2;
            self.look.above = (self.look.above + f64::from(by.y)).clamp(-most, most);
        }
        if let Some(p) = response.hover_pos() {
            let zoom =
                (self.look.zoom * f64::from(ui.input(|i| i.zoom_delta()))).clamp(1.0, CLOSEST);
            if zoom != self.look.zoom {
                // What is under the pointer stays there.
                let p = p - rect.center();
                self.look.off = p - (p - self.look.off) * (zoom / self.look.zoom) as f32;
                self.look.zoom = zoom;
                if zoom == 1.0 {
                    self.look.off = egui::Vec2::ZERO;
                }
            }
        }
    }

    /// The picture as it is to be now, made again only where something about it has changed.
    fn redrawn(
        &mut self,
        ui: &egui::Ui,
        of: &Subject,
        lens: Lens,
        shot: Option<Shot>,
        glow: f32,
        dark: bool,
    ) -> Option<Drawn> {
        let before = self.drawn.take();
        let same =
            |d: &Drawn| d.lit == self.lit && (d.glow == glow || d.lit.is_empty()) && d.dark == dark;
        let (shot, lines, texture) = match (shot, before) {
            (None, Some(d)) if same(&d) => return Some(d),
            (None, Some(d)) => (d.shot, d.lines, Some(d.texture)),
            (Some(shot), before) => {
                let lines = shot.lines(of.mesh, &self.solid, &lens);
                (shot, lines, before.map(|d| d.texture))
            }
            (None, None) => return None,
        };
        let image = colored(&shot, &self.lit, glow, dark);
        let options = egui::TextureOptions::NEAREST;
        let texture = match texture {
            Some(mut texture) => {
                texture.set(image, options);
                texture
            }
            None => ui.ctx().load_texture("model_3d", image, options),
        };
        Some(Drawn {
            lens,
            lit: self.lit.clone(),
            glow,
            dark,
            shot,
            lines,
            texture,
        })
    }

    /// The word on the ground before the front, so which side that is can be seen from anywhere
    /// it can be.
    fn name_front(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        of: &Subject,
        on_screen: &dyn Fn(DVec2) -> egui::Pos2,
    ) {
        let Some(d) = &self.drawn else {
            return;
        };
        let solid = &self.solid;
        let away = of.turn.undone(DVec3::NEG_Y).dot(d.lens.camera.toward);
        let foot = DVec3::new(0.0, -of.half.y - solid.radius() * 0.2, -of.half.z);
        let at = solid.placed(&d.lens, of.turn.undone(foot));
        // (It goes as the front turns away.)
        let show = ((away - 0.2) / 0.25).clamp(0.0, 1.0) as f32;
        let color = ui.visuals().text_color().gamma_multiply(show * 0.8);
        let font = egui::FontId::proportional(12.0);
        painter.text(
            on_screen(at),
            egui::Align2::CENTER_CENTER,
            "Front",
            font,
            color,
        );
    }
}

/// Where the pointer is over a pane, or was as it clicked there: a finger is gone by then.
pub(super) fn pointed_at(response: &egui::Response) -> Option<egui::Pos2> {
    let clicked = response.clicked().then(|| response.interact_pointer_pos());
    clicked.flatten().or(response.hover_pos())
}

/// A picture's colors: a light gray thing, on either theme, with the faces that are `lit` in the
/// accent.
fn colored(shot: &Shot, lit: &BTreeSet<u32>, glow: f32, dark: bool) -> egui::ColorImage {
    let rgb = |c: Color32| [c.r(), c.g(), c.b()].map(f32::from);
    let (shade, light) = if dark {
        ([52.0, 55.0, 62.0], [214.0, 217.0, 224.0])
    } else {
        ([112.0, 117.0, 128.0], [252.0, 253.0, 255.0])
    };
    let accent = rgb(theme::accent(dark));
    let most = lit.last().map_or(0, |f| *f as usize + 1);
    let mut is_lit = vec![false; most];
    for f in lit {
        is_lit[*f as usize] = true;
    }
    let pixels = shot
        .faces
        .iter()
        .zip(&shot.light)
        .map(|(face, l)| {
            let Some(face) = face.checked_sub(1) else {
                return Color32::TRANSPARENT;
            };
            let glow = if is_lit.get(face as usize) == Some(&true) {
                glow * 0.62
            } else {
                0.0
            };
            let c = [0, 1, 2].map(|i| {
                let plain = shade[i] + (light[i] - shade[i]) * l;
                let lit = accent[i] * (0.55 + 0.55 * l);
                (plain + (lit - plain) * glow).clamp(0.0, 255.0) as u8
            });
            Color32::from_rgb(c[0], c[1], c[2])
        })
        .collect();
    egui::ColorImage::new(shot.size, pixels)
}
