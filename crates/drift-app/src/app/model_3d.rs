//! The model in 3D, beside the sheet its views make: dragged to turn it about, its faces lighting
//! up under the pointer, one clicked becoming the front. When the front changes, however it
//! does, the model swings round to it. A section's cut shows as a pane through it, dragged by the
//! handle at its corner.

use std::collections::BTreeSet;

use drift_core::DVec3;
use drift_io::model::{
    Camera, Caught, Cut, Faces, Lens, Level, Mesh, Pane, Shot, Side, Solid, Target, Turn, Veil,
};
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
/// How near the pointer has to be to a cut's handle to have it, in points.
const HANDLE_REACH: f32 = 16.0;
/// And for a finger.
const HANDLE_REACH_TOUCH: f32 = 26.0;
/// How near the rim of the current cut's pane, where that is clear of the model, the pointer has
/// hold of the cut too.
const RIM_REACH: f32 = 5.0;
const RIM_REACH_TOUCH: f32 = 12.0;
/// A cut whose whole way is under this many points on the screen is seen too flat on to drag.
const LEAST_WAY: f32 = 16.0;
/// How near a dragged cut has to come to a face, corner or centre to be caught by it, in points
/// along its way.
pub(super) const SNAP_REACH: f32 = 4.0;
/// With a cut held, the pointer this far off the handle's own path, in points, is aiming: at a
/// corner or a face it is over.
const AIM_OFF: f32 = 24.0;
/// And this near a corner or a centre is at it.
const AIM_REACH: f32 = 9.0;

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
    /// The sections' panes, and whether each is the current one.
    panes: Vec<(Pane, bool)>,
    /// Where the current one shows.
    veil: Option<Vec<Veil>>,
    shot: Shot,
    lines: Vec<Vec<DVec2>>,
    texture: egui::TextureHandle,
}

/// A section's cut, to show through the model.
#[derive(Clone, Debug)]
pub(super) struct Plane {
    pub cut: Cut,
    /// How far through the model it is, and the pane that is.
    pub through: f64,
    pub pane: Pane,
    /// The corner of the pane its handle is at.
    pub corner: [f64; 2],
    /// The one the dialog is about just now.
    pub current: bool,
    /// What there is along its way to catch it.
    pub levels: std::rc::Rc<Vec<Level>>,
    /// What it is on is to be shown, though the pointer isn't at it: it has the keyboard.
    pub marked: bool,
}

impl Plane {
    /// As it is with the cut somewhere else.
    fn at(&self, through: f64) -> Self {
        let mut plane = self.clone();
        let by = self.cut.offset(through) - self.cut.offset(self.through);
        plane.pane.middle += self.pane.toward * by;
        plane.through = through;
        plane
    }

    /// The level the cut is on, if it is on one.
    pub(super) fn caught(&self) -> Option<&Level> {
        on_level(&self.levels, self.through)
    }
}

/// The level a cut `through` the model is on, if it is on one.
pub(super) fn on_level(levels: &[Level], through: f64) -> Option<&Level> {
    levels.iter().find(|l| l.through == through)
}

/// What is said after a cut's length when it is on something: ", on a face".
pub(super) fn caught_said(kind: Caught) -> &'static str {
    match kind {
        Caught::Face => ", on a face",
        Caught::Center => ", through a center",
        Caught::Corner => ", at a corner",
    }
}

/// Where a cut dragged to `raw` through the model is put: on what is within `reach`
/// millimetres along its way, or else at the nearest `step` of its length. `free` leaves it
/// where it was dragged to.
pub(super) fn settled(
    cut: &Cut,
    raw: f64,
    levels: &[Level],
    (reach, step): (f64, f64),
    free: bool,
) -> f64 {
    if free || raw <= 0.0 || raw >= 1.0 {
        return raw;
    }
    match cut.caught(raw, levels, reach) {
        Some(level) => levels[level].through,
        None if step > 0.0 => cut.through((cut.length(raw) / step).round() * step),
        None => raw,
    }
}

/// A cut's handle as it was drawn: where, and how far a millimetre towards its looker goes on
/// the screen, in points.
#[derive(Clone, Copy)]
struct Handle {
    cut: Cut,
    through: f64,
    at: egui::Pos2,
    toward: egui::Vec2,
    /// It is the current cut's.
    current: bool,
}

impl Handle {
    /// Whether it is seen too flat on to be dragged.
    fn stuck(&self) -> bool {
        self.toward.length() * (self.cut.depth as f32) < LEAST_WAY
    }
}

/// A handle being dragged: where its cut was as that began, and where the pointer was.
#[derive(Clone, Copy)]
struct Grab {
    handle: Handle,
    origin: egui::Pos2,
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
    /// The cuts' handles as last drawn, and the one being dragged.
    handles: Vec<Handle>,
    grab: Option<Grab>,
    /// Where the picture's corner was on the screen.
    rect_min: egui::Pos2,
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
            handles: Vec::new(),
            grab: None,
            rect_min: egui::Pos2::ZERO,
            drawn: None,
            #[cfg(test)]
            rect: egui::Rect::NOTHING,
        }
    }
}

impl Model3d {
    /// Show other parts of the same model, from where it is looked at now.
    pub(super) fn show_parts(&mut self, solid: Solid) {
        self.solid = solid.within(&self.solid);
        self.lit.clear();
        self.drawn = None;
    }
}

/// What the pointer is doing to the model.
#[derive(Default)]
pub(super) struct Pointed {
    pub over: Option<Target>,
    pub clicked: bool,
    /// The section whose handle the pointer is over, or has hold of.
    pub cut_over: Option<Side>,
    /// That one is seen too flat on to drag.
    pub cut_stuck: bool,
    /// Where the cut being dragged is now, through the model.
    pub cut_moved: Option<(Side, f64)>,
    /// It was let go of.
    pub cut_dropped: bool,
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
    /// The sections' cuts.
    pub cuts: &'a [Plane],
    /// What lengths are said in.
    pub units: drift_core::Units,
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
        self.rect_min = rect.min;
        if self.turn != Some(of.turn) {
            if self.turn.is_some() {
                self.go_home(now, of.animate);
                self.fresh = true;
            }
            self.turn = Some(of.turn);
        }
        // A drag that begins on a cut's handle moves the cut; any other turns the model.
        if response.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.grab = origin.and_then(|origin| {
                let touch = ui.input(|i| i.has_touch_screen());
                let ppp = ui.ctx().pixels_per_point();
                let handle = self.handle_at(origin, touch, ppp);
                let handle = handle.filter(|h| !h.stuck())?;
                Some(Grab { handle, origin })
            });
        }
        let mut cut_moved = None;
        let mut cut_dropped = false;
        if let Some(grab) = self.grab {
            let plane = of.cuts.iter().find(|c| c.cut.side == grab.handle.cut.side);
            match (plane, response.interact_pointer_pos()) {
                (Some(plane), Some(p)) if response.dragged() => {
                    // (Alt places it freely, as on the canvas.)
                    let free = ui.input(|i| i.modifiers.alt);
                    let ppp = ui.ctx().pixels_per_point();
                    let through = self.dragged_to(&grab, p, plane, of.units, free, ppp);
                    cut_moved = through.map(|through| (plane.cut.side, through));
                }
                (Some(_), _) if response.dragged() => {}
                _ => {
                    self.grab = None;
                    cut_dropped = true;
                }
            }
        }
        // (Shown where it has got to in this same frame.)
        let cuts: Vec<Plane> = of
            .cuts
            .iter()
            .map(|c| match cut_moved {
                Some((side, through)) if side == c.cut.side => c.at(through),
                _ => c.clone(),
            })
            .collect();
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
        // A cut's handle is over whatever face is under it.
        let hot = match self.grab {
            Some(grab) => Some(grab.handle),
            None => pointed_at(&response).filter(|_| still).and_then(|p| {
                let touch = ui.input(|i| i.has_touch_screen());
                self.handle_at(p, touch, ppp as f32)
            }),
        };
        let over = over
            .filter(|_| hot.is_none())
            .map(|face| of.faces.target(face, &of.turn, toward));
        // What was clicked stays lit as it comes round, and fades as it gets there.
        let mut glow = 1.0;
        if swinging {
            glow = 1.0 - swung as f32;
        } else {
            let lit = over
                .or(of.lit)
                .filter(|t| t.side != Some(drift_io::model::Side::Front));
            self.lit = lit.map_or_else(BTreeSet::new, |t| of.faces.lit(&t, &of.turn));
            // And the faces a cut that is held, or has the keyboard, lies in.
            for plane in &cuts {
                let shown = plane.marked || hot.is_some_and(|h| h.cut.side == plane.cut.side);
                if let Some(level) = plane.caught().filter(|_| shown) {
                    self.lit.extend(&level.faces);
                }
            }
        }

        let dark = ui.visuals().dark_mode;
        let panes = cuts.iter().map(|c| (c.pane, c.current)).collect();
        self.drawn = self.redrawn(ui, of, lens, shot, (glow, dark), panes);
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
        self.handles.clear();
        for plane in &cuts {
            let from_middle = plane.pane.corner(plane.corner);
            let toward = lens.camera.flat(plane.pane.toward) * lens.px / ppp;
            let handle = Handle {
                cut: plane.cut,
                through: plane.through,
                at: on_screen(self.solid.placed(&lens, from_middle)),
                toward: egui::vec2(toward.x as f32, -toward.y as f32),
                current: plane.current,
            };
            let held = hot.is_some_and(|h| h.cut.side == plane.cut.side);
            paint_handle(&painter, &handle, plane.current, held, dark, back);
            // What it is on: the corners or centres marked as a snap is on the canvas.
            let caught = plane.caught().filter(|_| held || plane.marked);
            if let Some(level) = caught {
                let color = crate::overlay::OverlayColors::new(dark).snap;
                for p in &level.points {
                    let at = on_screen(self.solid.place(&lens, *p).truncate());
                    caught_mark(&painter, at, level.kind, color);
                }
            }
            if held && !handle.stuck() {
                let mut said = cut_said(&plane.cut, plane.through, of.units);
                let short = cut_length(&said, plane.cut.side).to_owned();
                said.push_str(caught.map_or("", |level| caught_said(level.kind)));
                tag(&painter, rect, handle.at, (&said, &short), ui.visuals());
            }
            self.handles.push(handle);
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
        if let Some(handle) = hot {
            let cursor = if handle.stuck() {
                egui::CursorIcon::NotAllowed
            } else {
                resize_cursor(handle.toward)
            };
            ui.ctx().set_cursor_icon(cursor);
        } else if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if over.is_some_and(|t| t.side != Some(drift_io::model::Side::Front)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        Pointed {
            over,
            clicked: response.clicked() && over.is_some(),
            cut_over: hot.map(|h| h.cut.side),
            cut_stuck: hot.is_some_and(|h| h.stuck()),
            cut_moved,
            cut_dropped,
        }
    }

    /// Where the cut whose handle is held is, with the pointer at `p`: as far along its way as
    /// the pointer has gone, caught by what is near there. Or, with the pointer well off that
    /// way and right at a corner, a centre, or a flat face the cut can lie in, at that.
    fn dragged_to(
        &self,
        grab: &Grab,
        p: egui::Pos2,
        plane: &Plane,
        units: drift_core::Units,
        free: bool,
        ppp: f32,
    ) -> Option<f64> {
        let handle = &grab.handle;
        let way = |v: egui::Vec2| DVec2::new(f64::from(v.x), f64::from(v.y));
        let by = p - grab.origin;
        let raw = handle
            .cut
            .moved(handle.through, way(handle.toward), way(by))?;
        let along = handle.toward.normalized();
        let off = (by - along * by.dot(along)).length();
        if !free
            && off > AIM_OFF
            && let Some(level) = self.aimed_at(p, plane, ppp)
        {
            return Some(plane.levels[level].through);
        }
        let per_point = 1.0 / f64::from(handle.toward.length());
        let reach = f64::from(SNAP_REACH) * per_point;
        let step = cut_step(per_point, units);
        Some(settled(
            &handle.cut,
            raw,
            &plane.levels,
            (reach, step),
            free,
        ))
    }

    /// The level of what the pointer is right at in the picture: a corner that shows or a
    /// centre, or else a flat face the cut can lie in.
    fn aimed_at(&self, p: egui::Pos2, plane: &Plane, ppp: f32) -> Option<usize> {
        let drawn = self.drawn.as_ref()?;
        let corner = (self.rect_min.to_vec2() * ppp).round() / ppp;
        let p = (p - corner.to_pos2()) * ppp;
        let p = DVec2::new(f64::from(p.x), f64::from(p.y));
        let reach = f64::from(AIM_REACH * ppp);
        let mut nearest: Option<(f64, usize)> = None;
        for (level, i) in plane.levels.iter().zip(0..) {
            for point in &level.points {
                let at = self.solid.place(&drawn.lens, *point);
                let away = at.truncate().distance(p);
                // (A centre is in the air: nothing of the model is there to show.)
                let shows = level.kind == Caught::Center || drawn.shot.shows(at);
                if away <= reach && shows && nearest.is_none_or(|(least, _)| away < least) {
                    nearest = Some((away, i));
                }
            }
        }
        if let Some((_, level)) = nearest {
            return Some(level);
        }
        let face = drawn.shot.at(p)?;
        plane.levels.iter().position(|l| l.faces.contains(&face))
    }

    /// The cut the pointer has at a place on the screen: the one whose handle is nearest in
    /// reach, or the current one by the rim of its pane. A finger reaches further.
    fn handle_at(&self, p: egui::Pos2, touch: bool, ppp: f32) -> Option<Handle> {
        let reach = if touch {
            HANDLE_REACH_TOUCH
        } else {
            HANDLE_REACH
        };
        let nearest = self
            .handles
            .iter()
            .filter(|h| h.at.distance(p) <= reach)
            .min_by(|a, b| a.at.distance(p).total_cmp(&b.at.distance(p)));
        let rim = || {
            let reach = if touch { RIM_REACH_TOUCH } else { RIM_REACH };
            let current = self.handles.iter().find(|h| h.current)?;
            self.on_rim(p, reach, ppp).then_some(current)
        };
        nearest.or_else(rim).copied()
    }

    /// Whether a place on the screen is by the rim of the current cut's pane, where that shows
    /// clear of the model. Over the model itself a press is for its faces, and to turn it.
    fn on_rim(&self, p: egui::Pos2, reach: f32, ppp: f32) -> bool {
        let Some((drawn, veil)) = self
            .drawn
            .as_ref()
            .and_then(|d| Some((d, d.veil.as_ref()?)))
        else {
            return false;
        };
        let corner = (self.rect_min.to_vec2() * ppp).round() / ppp;
        let p = (p - corner.to_pos2()) * ppp;
        let [w, h] = drawn.shot.size;
        if p.x < 0.0 || p.y < 0.0 || p.x >= w as f32 || p.y >= h as f32 {
            return false;
        }
        let (x, y) = (p.x as usize, p.y as usize);
        if drawn.shot.faces[y * w + x] != 0 {
            return false;
        }
        let reach = (reach * ppp).ceil() as usize;
        let near = |k: usize, most: usize| k.saturating_sub(reach)..(k + reach + 1).min(most);
        near(y, h).any(|j| {
            near(x, w).any(|i| {
                let k = j * w + i;
                let within = (i.abs_diff(x).pow(2) + j.abs_diff(y).pow(2)) <= reach * reach;
                within && veil[k] == Veil::Rim && drawn.shot.faces[k] == 0
            })
        })
    }

    /// Places on the screen along the rim of the current cut's pane where it shows clear of
    /// the model, a few of them.
    #[cfg(test)]
    pub(super) fn rim_shown(&self, ppp: f32) -> Vec<egui::Pos2> {
        let Some((drawn, veil)) = self
            .drawn
            .as_ref()
            .and_then(|d| Some((d, d.veil.as_ref()?)))
        else {
            return Vec::new();
        };
        let corner = (self.rect_min.to_vec2() * ppp).round() / ppp;
        let w = drawn.shot.size[0];
        let clear = |k: &usize| veil[*k] == Veil::Rim && drawn.shot.faces[*k] == 0;
        let all: Vec<usize> = (0..veil.len()).filter(clear).collect();
        let some = all.iter().step_by((all.len() / 40).max(1));
        some.map(|k| {
            corner.to_pos2() + egui::vec2((k % w) as f32 + 0.5, (k / w) as f32 + 0.5) / ppp
        })
        .collect()
    }

    /// Where a point of the model, as its file has it, is on the screen.
    #[cfg(test)]
    pub(super) fn pictured(&self, p: DVec3, ppp: f32) -> Option<egui::Pos2> {
        let drawn = self.drawn.as_ref()?;
        let at = self.solid.place(&drawn.lens, p).truncate();
        let corner = (self.rect_min.to_vec2() * ppp).round() / ppp;
        Some(corner.to_pos2() + egui::vec2(at.x as f32, at.y as f32) / ppp)
    }

    /// Where a section's handle is on the screen, and how far a millimetre towards its looker
    /// goes there.
    #[cfg(test)]
    pub(super) fn handle_shown(&self, side: Side) -> Option<(egui::Pos2, egui::Vec2)> {
        let handle = self.handles.iter().find(|h| h.cut.side == side)?;
        Some((handle.at, handle.toward))
    }

    /// Turn it with a drag or the arrow keys, and go nearer with a pinch or Ctrl and the wheel.
    fn moved(&mut self, ui: &egui::Ui, rect: egui::Rect, response: &egui::Response) {
        let mut by = egui::Vec2::ZERO;
        if response.dragged() && self.grab.is_none() {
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
        (glow, dark): (f32, bool),
        panes: Vec<(Pane, bool)>,
    ) -> Option<Drawn> {
        let before = self.drawn.take();
        let same = |d: &Drawn| {
            d.lit == self.lit
                && (d.glow == glow || d.lit.is_empty())
                && d.dark == dark
                && d.panes == panes
        };
        let (shot, lines, texture) = match (shot, before) {
            (None, Some(d)) if same(&d) => return Some(d),
            (None, Some(d)) => (d.shot, d.lines, Some(d.texture)),
            (Some(shot), before) => {
                let lines = shot.lines(of.mesh, &self.solid, &lens);
                (shot, lines, before.map(|d| d.texture))
            }
            (None, None) => return None,
        };
        let veils: Vec<(Vec<Veil>, bool)> = panes
            .iter()
            .map(|(pane, current)| (shot.veiled(&self.solid, &lens, pane), *current))
            .collect();
        let image = colored(&shot, &self.lit, glow, dark, &veils);
        let veil = veils.into_iter().find(|(_, current)| *current);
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
            panes,
            veil: veil.map(|(veil, _)| veil),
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
/// accent, and the sections' panes through it: the current one a tint with a rim, the others the
/// line they cut and a faint rim.
fn colored(
    shot: &Shot,
    lit: &BTreeSet<u32>,
    glow: f32,
    dark: bool,
    veils: &[(Vec<Veil>, bool)],
) -> egui::ColorImage {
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
        .enumerate()
        .map(|(k, (face, l))| {
            // How much of the panes' color is over this pixel.
            let mut veiled = 0.0f32;
            for (veil, current) in veils {
                // (Of the ones that aren't current, only a faint line where they cut.)
                let much = match (veil[k], *current) {
                    (Veil::Cut, true) => 0.95,
                    (Veil::Cut, false) => 0.3,
                    (Veil::Rim, true) => 0.8,
                    (Veil::Clear, true) => 0.22,
                    _ => 0.0,
                };
                veiled = veiled.max(much);
            }
            let Some(face) = face.checked_sub(1) else {
                let [r, g, b] = accent.map(|c| c as u8);
                return Color32::from_rgba_unmultiplied(r, g, b, (veiled * 255.0) as u8);
            };
            let glow = if is_lit.get(face as usize) == Some(&true) {
                glow * 0.62
            } else {
                0.0
            };
            let c = [0, 1, 2].map(|i| {
                let plain = shade[i] + (light[i] - shade[i]) * l;
                let lit = accent[i] * (0.55 + 0.55 * l);
                let plain = plain + (lit - plain) * glow;
                (plain + (accent[i] - plain) * veiled).clamp(0.0, 255.0) as u8
            });
            Color32::from_rgb(c[0], c[1], c[2])
        })
        .collect();
    egui::ColorImage::new(shot.size, pixels)
}

/// A cut's handle: a knob with an arrowhead each way it goes, for the current cut or the one
/// the pointer is at. The others' are a small ring, there to be pointed at. Hollow, and without
/// arrowheads, where it is seen too flat on to drag.
fn paint_handle(
    painter: &egui::Painter,
    handle: &Handle,
    current: bool,
    held: bool,
    dark: bool,
    back: Color32,
) {
    let accent = theme::accent(dark);
    let at = handle.at;
    if !(current || held) {
        let quiet = egui::Stroke::new(1.5, accent.gamma_multiply(0.6));
        painter.circle(at, 3.5, back.gamma_multiply(0.6), quiet);
        return;
    }
    if handle.stuck() {
        painter.circle(at, 5.5, back, egui::Stroke::new(2.0, accent));
        return;
    }
    let way = handle.toward.normalized();
    let across = way.rot90();
    if held {
        painter.circle_filled(at, 15.0, accent.gamma_multiply(0.22));
    }
    for side in [-1.0, 1.0] {
        let tip = at + way * side * 17.0;
        let foot = at + way * side * 10.5;
        let head = vec![tip, foot + across * 4.5, foot - across * 4.5];
        // (Edged in the pane's color, to show over the model and the pane alike.)
        let edge = egui::Stroke::new(1.0, back);
        painter.add(egui::Shape::convex_polygon(head, accent, edge));
    }
    painter.circle(at, 7.0, accent, egui::Stroke::new(2.0, back));
}

/// The mark on what a cut is caught by, as a snap's is on the canvas: a square on a corner, a
/// crossed ring on a centre.
pub(super) fn caught_mark(painter: &egui::Painter, at: egui::Pos2, kind: Caught, color: Color32) {
    let kind = match kind {
        Caught::Center => drift_geom::SnapKind::Center,
        _ => drift_geom::SnapKind::Endpoint,
    };
    crate::overlay::snap_glyph(painter, at, kind, color);
}

/// The cursor for something that moves along `way` on the screen, both ways.
pub(super) fn resize_cursor(way: egui::Vec2) -> egui::CursorIcon {
    use std::f32::consts::PI;
    // (An eighth of a turn each, from level.)
    let eighth = (way.y.atan2(way.x).rem_euclid(PI) / (PI / 4.0)).round() as i32 % 4;
    match eighth {
        0 => egui::CursorIcon::ResizeHorizontal,
        // (The screen's y goes down.)
        1 => egui::CursorIcon::ResizeNwSe,
        2 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

/// A few words by something in a preview, on a chip of their own so they read over whatever is
/// there: above and to the right of `at`, kept within `within`. Where that hasn't the width for
/// them, `short` instead.
pub(super) fn tag(
    painter: &egui::Painter,
    within: egui::Rect,
    at: egui::Pos2,
    (text, short): (&str, &str),
    visuals: &egui::Visuals,
) {
    let font = egui::FontId::proportional(theme::size::LABEL);
    let room = within.shrink(4.0);
    let set = |text: &str| {
        painter.layout_no_wrap(text.to_owned(), font.clone(), visuals.strong_text_color())
    };
    let mut galley = set(text);
    if galley.size().x + 12.0 > room.width() {
        galley = set(short);
    }
    let size = galley.size() + egui::vec2(12.0, 6.0);
    let mut min = at + egui::vec2(14.0, -14.0 - size.y);
    min.x = min.x.min(room.right() - size.x).max(room.left());
    min.y = min.y.max(room.top()).min(room.bottom() - size.y);
    let chip = egui::Rect::from_min_size(min, size);
    let edge = visuals.widgets.noninteractive.bg_stroke;
    painter.rect(
        chip,
        4.0,
        visuals.panel_fill,
        edge,
        egui::StrokeKind::Outside,
    );
    let text_at = chip.min + egui::vec2(6.0, 3.0);
    painter.galley(text_at, galley, visuals.strong_text_color());
}

/// What a section is called in a sentence.
pub(super) fn section_name(side: Side) -> &'static str {
    match side {
        Side::SectionPlan => "the section from above",
        Side::SectionSide => "the section from the right",
        _ => "the section from the front",
    }
}

/// What a cut's length is counted from.
pub(super) fn cut_from(side: Side) -> &'static str {
    match side {
        Side::SectionPlan => "above the bottom",
        Side::SectionSide => "from the right side",
        _ => "from the front side",
    }
}

/// Where a cut is, as it is said by it: "25 mm above the bottom".
pub(super) fn cut_said(cut: &Cut, through: f64, units: drift_core::Units) -> String {
    let length = units.format_length(cut.length(through));
    let unit = if units.length.is_metric() {
        format!(" {}", units.length.symbol())
    } else {
        String::new()
    };
    format!("{length}{unit} {}", cut_from(cut.side))
}

/// The length alone of what [`cut_said`] says: for where there isn't the room for all of it (what
/// it is from is said under the pictures too).
pub(super) fn cut_length(said: &str, side: Side) -> &str {
    said.strip_suffix(cut_from(side)).unwrap_or(said).trim_end()
}

/// A round step for a cut's length, no less than `least` millimetres: 1, 2 or 5 of some power
/// of ten of the drawing's unit, or (in feet and inches, and fractions of them) an inch halved
/// or doubled. In feet and inches those over an inch go into feet, so whole ones are reached.
pub(super) fn cut_step(least: f64, units: drift_core::Units) -> f64 {
    use drift_core::LengthFormat;
    if !(least > 0.0 && least.is_finite()) {
        return 0.0;
    }
    let unit = units.length.mm_per_unit();
    let least = least / unit;
    let step = match units.length {
        LengthFormat::Architectural if least > 12.0 => 12.0 * (least / 12.0).log2().ceil().exp2(),
        LengthFormat::Architectural if least > 1.0 => {
            let into_feet = [2.0, 3.0, 6.0, 12.0].into_iter().find(|k| *k >= least);
            into_feet.unwrap_or(12.0)
        }
        LengthFormat::Architectural | LengthFormat::FractionalInch => {
            2f64.powf(least.log2().ceil()).max(1.0 / 16.0)
        }
        _ => {
            let ten = 10f64.powf(least.log10().floor());
            let over = [1.0, 2.0, 5.0, 10.0].into_iter().find(|k| k * ten >= least);
            over.unwrap_or(10.0) * ten
        }
    };
    step * unit
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{LengthFormat, Units};

    #[test]
    fn a_cut_is_dragged_by_round_steps_of_the_drawings_unit() {
        let step = |length: LengthFormat, least: f64| {
            let units = Units {
                length,
                ..Units::metric()
            };
            let step = cut_step(least * length.mm_per_unit(), units) / length.mm_per_unit();
            (step * 1e9).round() / 1e9
        };
        for (least, round) in [
            (0.03, 0.05),
            (0.4, 0.5),
            (1.0, 1.0),
            (30.0, 50.0),
            (60.0, 100.0),
        ] {
            assert_eq!(step(LengthFormat::Millimetre, least), round, "{least} mm");
            assert_eq!(step(LengthFormat::Foot, least), round, "{least} ft");
        }
        // In inches.
        for (least, round) in [
            (0.001, 0.0625),
            (0.3, 0.5),
            (1.5, 2.0),
            (2.6, 3.0),
            (5.6, 6.0),
        ] {
            assert_eq!(
                step(LengthFormat::Architectural, least),
                round,
                "{least} in"
            );
        }
        for (least, round) in [(7.0, 12.0), (13.0, 24.0), (30.0, 48.0)] {
            assert_eq!(
                step(LengthFormat::Architectural, least),
                round,
                "{least} in"
            );
        }
        assert_eq!(step(LengthFormat::FractionalInch, 5.6), 8.0);
        assert_eq!(cut_step(f64::INFINITY, Units::metric()), 0.0);
    }

    #[test]
    fn a_cut_is_said_in_feet_and_inches() {
        let units = Units {
            length: LengthFormat::Architectural,
            ..Units::metric()
        };
        let cut = Cut::new(Side::SectionPlan, DVec3::splat(120.0 * 25.4)).unwrap();
        let said = cut_said(&cut, cut.through(42.0 * 25.4), units);
        assert_eq!(said, "3'-6\" above the bottom");
        assert_eq!(cut_length(&said, Side::SectionPlan), "3'-6\"");
    }
}
