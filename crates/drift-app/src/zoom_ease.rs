//! Zooms that ease into place: the ones a click or a command asks for (Zoom to fit, to the
//! selection, a percentage, + and −), on the model, on sheets and in Export PNG's preview.
//! The wheel, a pinch and a drag move the view as they go, and take over from one under way.
//!
//! A command changes the view at once, having said so first ([`DriftApp::ease_zoom`]); the
//! canvas then shows it going there from where it was ([`DriftApp::step_zoom`]). So what a
//! command works out never depends on how far the one before has got.

use drift_core::DVec2;
use eframe::egui;

use crate::DriftApp;
use crate::motion::ease;

/// How long a zoom takes, in seconds.
pub(crate) const DURATION: f64 = 0.2;

/// Where a view is: the point in its middle, and screen points per unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub center: DVec2,
    pub scale: f64,
}

impl Place {
    /// Part of the way, `t`, to another: its size grows evenly to the eye, and what the two
    /// have at one place on screen stays there throughout (as under a click).
    fn toward(self, to: Self, t: f64) -> Self {
        let scale = self.scale * (to.scale / self.scale).powf(t);
        let all = 1.0 / to.scale - 1.0 / self.scale;
        let across = if (to.scale / self.scale - 1.0).abs() < 1e-6 {
            t
        } else {
            (1.0 / scale - 1.0 / self.scale) / all
        };
        Self {
            center: self.center.lerp(to.center, across),
            scale,
        }
    }

    /// Moved on screen by `d` points (right and down) while the middle moves as far.
    fn shifted(self, d: DVec2) -> Self {
        Self {
            center: self.center + DVec2::new(d.x, -d.y) / self.scale,
            ..self
        }
    }
}

/// A zoom on its way.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ease {
    from: Place,
    to: Place,
    start: f64,
}

impl Ease {
    pub fn new(from: Place, to: Place, start: f64) -> Self {
        Self { from, to, start }
    }

    /// Where it has got to; `None` once it is there.
    pub fn at(&self, now: f64) -> Option<Place> {
        let t = (now - self.start) / DURATION;
        (t < 1.0).then(|| self.from.toward(self.to, ease(t)))
    }
}

/// The canvas's zoom on its way, of the model or (`paper`) of a sheet.
#[derive(Default)]
pub(crate) struct CanvasZoom {
    /// A command is changing the view, which was here.
    asked: Option<(bool, Place)>,
    running: Option<Running>,
}

struct Running {
    paper: bool,
    ease: Ease,
    /// Where it was put last: anywhere else, something else has moved the view.
    shown: Place,
}

impl CanvasZoom {
    /// The canvas's middle moved by `d` points on screen, and what it shows didn't.
    pub fn shift(&mut self, d: DVec2) {
        if let Some((_, from)) = &mut self.asked {
            *from = from.shifted(d);
        }
        if let Some(r) = &mut self.running {
            for place in [&mut r.ease.from, &mut r.ease.to, &mut r.shown] {
                *place = place.shifted(d);
            }
        }
    }
}

impl DriftApp {
    /// Whether what moves by itself eases (Preferences → Interface → Animate solves, and the
    /// system's own wish for less motion).
    pub(crate) fn animates(&self) -> bool {
        self.animate_solves && !drift_platform::reduce_motion()
    }

    /// Where the model's view is, or the sheet's (`None` before it is first fitted).
    fn view_place(&self, paper: bool) -> Option<Place> {
        let view = &self.drawing.view;
        let (center, scale) = if paper {
            (view.preview.center, f64::from(view.preview.zoom))
        } else {
            (view.camera.center, view.camera.scale)
        };
        (scale > 0.0).then_some(Place { center, scale })
    }

    fn put_view(&mut self, paper: bool, place: Place) {
        let view = &mut self.drawing.view;
        if paper {
            view.preview.center = place.center;
            view.preview.zoom = place.scale as f32;
        } else {
            view.camera.center = place.center;
            view.camera.scale = place.scale;
        }
    }

    /// The view shown is about to be changed by a click or a command: ease it there. (One
    /// still on its way is first put where it was going, for the change to start from.)
    pub(crate) fn ease_zoom(&mut self) {
        let paper = self.paper_shown();
        let zoom = &mut self.drawing.view.zoom;
        if zoom.asked.is_some_and(|(p, _)| p == paper) {
            return;
        }
        let here = self.view_place(paper);
        self.land_zoom();
        self.drawing.view.zoom.asked = here.map(|p| (paper, p));
    }

    /// Put a view still on its way where it is going, now: what shows is about to change to
    /// another, or it is to go on from there.
    pub(crate) fn land_zoom(&mut self) {
        if let Some(r) = self.drawing.view.zoom.running.take()
            && self.view_place(r.paper) == Some(r.shown)
        {
            self.put_view(r.paper, r.ease.to);
        }
    }

    /// The scale of the view shown (the model's, or the paper's), as last seen: not yet the
    /// one a command has just asked for.
    pub(crate) fn shown_scale(&self) -> f64 {
        let paper = self.paper_shown();
        let view = &self.drawing.view;
        match view.zoom.asked {
            Some((of, from)) if of == paper => from.scale,
            _ if paper => f64::from(view.preview.zoom),
            _ => view.camera.scale,
        }
    }

    /// Show the view (of the model, or `paper`) on its way to where it was put. Call it once
    /// a frame, when all that moves it has.
    pub(crate) fn step_zoom(&mut self, ctx: &egui::Context, paper: bool) {
        let asked = self.drawing.view.zoom.asked.take();
        if (self.drawing.view.zoom.running.as_ref()).is_some_and(|r| r.paper != paper) {
            // (The other was left while it was on its way.)
            self.land_zoom();
        }
        let running = self.drawing.view.zoom.running.take();
        let Some(to) = self.view_place(paper) else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let mut going = if let Some((of, from)) = asked {
            if of != paper || from == to || !self.animates() {
                return;
            }
            Running {
                paper,
                ease: Ease::new(from, to, now),
                shown: from,
            }
        } else if let Some(r) = running {
            r
        } else {
            return;
        };
        if to != going.shown {
            // A fit is made again each frame; anything else that moved the view has it now.
            if paper || self.drawing.view.fit_target.is_none() {
                if asked.is_none() {
                    return;
                }
            } else {
                going.ease.to = to;
            }
        }
        let place = going.ease.at(now);
        self.put_view(paper, place.unwrap_or(going.ease.to));
        if place.is_some()
            && let Some(shown) = self.view_place(paper)
        {
            going.shown = shown;
            self.drawing.view.zoom.running = Some(going);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zoom_keeps_what_is_under_the_click_where_it_is() {
        let from = Place {
            center: DVec2::new(10.0, 20.0),
            scale: 2.0,
        };
        // Eight times nearer, about a point 60 right of and 30 above the middle.
        let at = DVec2::new(60.0, 30.0);
        let under = |p: Place| p.center + at / p.scale;
        let scale = 16.0;
        let to = Place {
            center: under(from) - at / scale,
            scale,
        };
        let mut last = from.scale;
        for i in 1..=10 {
            let p = from.toward(to, f64::from(i) / 10.0);
            assert!(under(p).distance(under(from)) < 1e-9, "{p:?}");
            assert!(p.scale > last);
            last = p.scale;
        }
        assert!((last - scale).abs() < 1e-9);
    }

    #[test]
    fn a_move_with_no_zoom_goes_straight() {
        let place = |x| Place {
            center: DVec2::new(x, 0.0),
            scale: 3.0,
        };
        assert_eq!(place(0.0).toward(place(8.0), 0.25), place(2.0));
        let ease = Ease::new(place(0.0), place(8.0), 5.0);
        assert_eq!(ease.at(5.0), Some(place(0.0)));
        assert_eq!(ease.at(5.0 + DURATION), None);
    }
}
