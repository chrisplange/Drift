//! Trace on a placed picture (#982): its strokes as curves where the picture is, to look at
//! first and then keep, as a group or as a block. The tracing itself is `drift-trace`'s; this
//! puts what it finds where the picture lies and into the drawing.
//!
//! A trace is a starting point, to be cleaned up with the drawing's own tools once kept
//! (Delete, Join, Simplify, Mirror): it is kept as a group, picked, for that.

use std::collections::HashMap;

use drift_core::{DVec2, EntityId, LineKind, Shape, UnderlayId};

use crate::editor::Editor;

pub use drift_trace::Options as TraceOptions;

/// A picture ready to be traced: its pixels, where it lies and how. Made on the drawing's
/// thread ([`Editor::trace_job`]) and run on any (it holds nothing of the drawing but
/// shared pixels), so that tracing a big picture doesn't hold the app up.
pub struct TraceJob {
    underlay: drift_core::Underlay,
    image: drift_core::UnderlayImage,
    options: TraceOptions,
}

impl TraceJob {
    /// Trace it: the curves of its strokes, in the sketch, where the picture lies (moved,
    /// turned and scaled as it is; what its crop hides left out).
    pub fn run(&self) -> Vec<Shape> {
        let (u, image) = (&self.underlay, &self.image);
        let (w, h) = (f64::from(image.width), f64::from(image.height));
        let (across, down) = (image.across / w, image.down / h);
        let luma = drift_trace::luma_of_rgba(&image.rgba);
        let traced = drift_trace::trace(
            drift_trace::Image {
                width: image.width,
                height: image.height,
                luma: &luma,
            },
            &self.options,
        );
        // The picture's pixels (x right, y up from its lower-left corner) to the sketch.
        let corner = image.at + image.down;
        let up = -down;
        let to = |p: DVec2| u.to_world(corner + across * p.x + up * p.y);
        // (Upright as traced, or flipped: a camera's turn, or a mirrored placement.)
        let flipped = across.perp_dot(up) < 0.0;
        let scale = across.length() * u.scale;
        let turn = |angle: f64| {
            let d = to(DVec2::from_angle(angle)) - to(DVec2::ZERO);
            d.to_angle()
        };
        let window = u.crop.map(|[a, b]| (a.min(b), a.max(b)));
        let shown = |shape: &Shape| {
            window.is_none_or(|(min, max)| {
                shape.flatten(scale.max(1e-9)).iter().all(|p| {
                    let q = u.to_local(*p);
                    q.cmpge(min - DVec2::splat(1e-9)).all()
                        && q.cmple(max + DVec2::splat(1e-9)).all()
                })
            })
        };
        traced
            .into_iter()
            .map(|shape| match shape {
                Shape::Line { a, b } => Shape::Line { a: to(a), b: to(b) },
                Shape::Circle { center, radius } => Shape::Circle {
                    center: to(center),
                    radius: radius * scale,
                },
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => Shape::Arc {
                    center: to(center),
                    radius: radius * scale,
                    // (Flipped, it runs the other way: from what was its end.)
                    start: turn(if flipped { start + sweep } else { start }),
                    sweep,
                },
                Shape::Bezier { p } => Shape::Bezier { p: p.map(to) },
                other => other,
            })
            .filter(shown)
            .collect()
    }
}

impl Editor {
    /// Get a picture ready to trace (its first picture), or say why it can't be.
    pub fn trace_job(&self, id: UnderlayId, options: &TraceOptions) -> Result<TraceJob, String> {
        let u = self.doc.underlay(id).ok_or("That picture is gone")?;
        let image = u.images.first().ok_or("There is no picture to trace")?;
        let (w, h) = (f64::from(image.width), f64::from(image.height));
        // A pixel must be square where it lies: an arc stays an arc then.
        let (across, down) = (image.across / w, image.down / h);
        let square = (across.length() - down.length()).abs() <= 1e-6 * across.length().max(1e-12)
            && across.dot(down).abs() <= 1e-6 * across.length_squared();
        if !square || across.length() < 1e-12 {
            return Err("The picture is stretched or skewed: it can't be traced".into());
        }
        Ok(TraceJob {
            underlay: u.clone(),
            image: image.clone(),
            options: *options,
        })
    }

    /// Trace a picture, here and now (see [`TraceJob::run`]).
    pub fn trace_picture(
        &self,
        id: UnderlayId,
        options: &TraceOptions,
    ) -> Result<Vec<Shape>, String> {
        Ok(self.trace_job(id, options)?.run())
    }

    /// Keep a trace: its curves on the current layer, as a group called `name`, picked (to
    /// clean up: Delete, Join, Simplify, Mirror). Curves that end at the same place share a
    /// point. One undo step. Returns the curves.
    pub fn keep_trace(&mut self, name: &str, shapes: &[Shape]) -> Result<Vec<EntityId>, String> {
        if shapes.is_empty() {
            return Err("The trace found nothing to keep".into());
        }
        self.doc.begin();
        // Ends within a thousandth of a millimetre are one point.
        let mut points: HashMap<(i64, i64), EntityId> = HashMap::new();
        let mut shared = |doc: &mut drift_core::Document, p: DVec2| -> EntityId {
            let key = ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64);
            *points.entry(key).or_insert_with(|| doc.add_point(p))
        };
        let mut curves = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let made = match *shape {
                Shape::Line { a, b } => {
                    let (a, b) = (shared(&mut self.doc, a), shared(&mut self.doc, b));
                    (a != b).then(|| self.doc.add_line(a, b).ok()).flatten()
                }
                Shape::Circle { center, radius } => {
                    let c = self.doc.add_point(center);
                    self.doc.add_circle(c, radius).ok()
                }
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let c = self.doc.add_point(center);
                    let from = shared(&mut self.doc, center + DVec2::from_angle(start) * radius);
                    let to = shared(
                        &mut self.doc,
                        center + DVec2::from_angle(start + sweep) * radius,
                    );
                    self.doc.add_arc(c, from, to).ok()
                }
                Shape::Bezier { p } => {
                    let (a, b) = (shared(&mut self.doc, p[0]), shared(&mut self.doc, p[3]));
                    let (c1, c2) = (self.doc.add_point(p[1]), self.doc.add_point(p[2]));
                    self.doc.add_bezier(a, c1, c2, b).ok()
                }
                _ => None,
            };
            if let Some(id) = made {
                self.doc.set_style(id, LineKind::Solid);
                curves.push(id);
            }
        }
        if curves.is_empty() {
            self.doc.rollback();
            return Err("The trace found nothing to keep".into());
        }
        let group = drift_core::Group {
            name: name.to_owned(),
            members: curves.iter().copied().collect(),
        };
        let _ = self.doc.add_group(group);
        if !self.commit_import("Trace picture") {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| "The trace couldn't be kept".into()));
        }
        self.selected_underlay = None;
        self.selection = curves.iter().copied().collect();
        Ok(curves)
    }

    /// Keep a trace as a block called `name`, one copy of it where the picture is, picked.
    /// One undo step.
    pub fn keep_trace_as_block(
        &mut self,
        name: &str,
        shapes: &[Shape],
    ) -> Result<drift_core::InstanceId, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the block a name".into());
        }
        if self.doc.blocks().any(|(_, b)| b.name == name) {
            return Err(format!("There is already a block called {name}"));
        }
        self.keep_trace(name, shapes)?;
        match self.make_block_at(name, None) {
            Ok(copy) => {
                self.history.squash_last(2, "Trace picture as a block");
                Ok(copy)
            }
            Err(e) => {
                // (The curves alone are not what was asked for: none of it stays.)
                self.undo();
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Document, EntityKind};

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A white picture `w` × `h` with a black rectangle's outline (3 pixels wide) from
    /// (`x0`, `y0`) to (`x1`, `y1`), counted from the top-left as pixels are.
    fn boxed(w: u32, h: u32, [x0, y0, x1, y1]: [u32; 4]) -> Vec<u8> {
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let on_x = x + 1 >= x0 && x <= x1 + 1;
                let on_y = y + 1 >= y0 && y <= y1 + 1;
                let edge = (on_x && (y.abs_diff(y0) <= 1 || y.abs_diff(y1) <= 1))
                    || (on_y && (x.abs_diff(x0) <= 1 || x.abs_diff(x1) <= 1));
                if edge {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        rgba
    }

    fn placed(ed: &mut Editor, at: DVec2, width: f64) -> UnderlayId {
        // 200 × 100 pixels; the box from (40, 20) to (160, 80).
        let file = drift_io::picture::png_file(200, 100, &boxed(200, 100, [40, 20, 160, 80]), None);
        let picture = drift_io::picture::read_picture(&file).unwrap();
        ed.place_picture("box.png", picture, at, width).unwrap()
    }

    fn lines(shapes: &[Shape]) -> Vec<[DVec2; 2]> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, b } => Some([*a, *b]),
                _ => None,
            })
            .collect()
    }

    /// #982: a picture's trace lies where the picture is, at its size and turn.
    #[test]
    fn a_trace_lies_where_the_picture_is() {
        let mut ed = Editor::new(Document::new());
        // 400 wide, so 2 a pixel, its lower-left corner at (1000, 500).
        let id = placed(&mut ed, v(1000.0, 500.0), 400.0);
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let sides = lines(&shapes);
        assert_eq!((sides.len(), shapes.len()), (4, 4), "{shapes:?}");
        // The box's corners: pixels (40, 20) and (160, 80) from the top-left.
        for corner in [
            v(1080.0, 660.0),
            v(1320.0, 660.0),
            v(1320.0, 540.0),
            v(1080.0, 540.0),
        ] {
            let at = sides
                .iter()
                .flatten()
                .filter(|p| p.distance(corner) < 3.0)
                .count();
            assert_eq!(at, 2, "{corner}: {sides:?}");
        }
        // Turned a quarter about its corner and twice the size, the trace follows.
        ed.update_underlay(id, "test", |u| {
            u.angle = 90.0;
            u.scale = 2.0;
        });
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let sides = lines(&shapes);
        assert_eq!(sides.len(), 4, "{shapes:?}");
        // (A point (x, y) from the corner goes to (-2y, 2x).)
        for corner in [
            v(680.0, 660.0),
            v(680.0, 1140.0),
            v(920.0, 1140.0),
            v(920.0, 660.0),
        ] {
            let at = sides
                .iter()
                .flatten()
                .filter(|p| p.distance(corner) < 6.0)
                .count();
            assert_eq!(at, 2, "{corner}: {sides:?}");
        }
        // Cropped to its left half, the box's sides that reach into the hidden half are
        // left out.
        ed.update_underlay(id, "test", |u| {
            u.angle = 0.0;
            u.scale = 1.0;
        });
        ed.crop_underlay(id, Some((v(1000.0, 500.0), v(1200.0, 700.0))))
            .unwrap();
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        assert_eq!(lines(&shapes).len(), 1, "{shapes:?}");
    }

    /// #982: Keep adds the curves as a group, picked, in one undo step; kept as a block it
    /// is one copy of a block, in one undo step too.
    #[test]
    fn a_trace_is_kept_as_a_group_or_a_block_in_one_step() {
        let mut ed = Editor::new(Document::new());
        let id = placed(&mut ed, v(0.0, 0.0), 200.0);
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let before = ed.doc.iter().count();
        let curves = ed.keep_trace("box", &shapes).unwrap();
        assert_eq!(curves.len(), 4);
        // Four lines on four shared corners.
        let points = ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
        let lines = (ed.doc.iter())
            .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .count();
        assert_eq!((points, lines), (4, 4));
        assert_eq!(ed.selection.len(), 4);
        assert!(
            curves.iter().all(|c| ed.doc.group_of(*c).is_some()),
            "grouped"
        );
        assert!(ed.doc.underlay(id).is_some(), "the picture stays");
        assert!(ed.undo());
        assert_eq!(ed.doc.iter().count(), before);

        let copy = ed.keep_trace_as_block("Box", &shapes).unwrap();
        assert!(ed.doc.instance(copy).is_some());
        assert_eq!(ed.doc.blocks().count(), 1);
        assert!(ed.undo());
        assert_eq!(ed.doc.iter().count(), before);
        assert_eq!(ed.doc.blocks().count(), 0);
        // Nothing traced, nothing kept, and nothing changes.
        assert!(ed.keep_trace("none", &[]).is_err());
        assert_eq!(ed.doc.iter().count(), before);
    }
}
