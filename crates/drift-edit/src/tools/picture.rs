//! Place a picture (#755): click where a corner goes, then the opposite corner (the picture
//! keeps its shape), or type its width. Enter after the first click places it at the size
//! its file says, where it says one.

use super::*;

/// The Place picture tool, holding the picture it places (once: the select tool follows).
#[derive(Default)]
pub struct PictureTool {
    /// The file's name and what was read from it. `None`: nothing to place (the tool as
    /// made by its kind alone; the app hands it a picture).
    picture: Option<(String, drift_io::picture::Picture)>,
    first: Option<DVec2>,
    typed: Option<f64>,
}

impl PictureTool {
    pub fn new(name: impl Into<String>, picture: drift_io::picture::Picture) -> Self {
        Self {
            picture: Some((name.into(), picture)),
            ..Default::default()
        }
    }

    fn aspect(&self) -> f64 {
        self.picture.as_ref().map_or(1.0, |(_, p)| p.aspect())
    }

    fn true_width(&self) -> Option<f64> {
        self.picture.as_ref().and_then(|(_, p)| p.true_width())
    }

    /// The box from the first corner towards `to`, as wide as the pointer is far across or
    /// as its height asks, whichever is more: its lower-left corner and width.
    fn boxed(&self, first: DVec2, to: DVec2) -> (DVec2, f64) {
        let d = to - first;
        let aspect = self.aspect();
        let width = self
            .typed
            .filter(|w| *w > 0.0)
            .unwrap_or_else(|| d.x.abs().max(d.y.abs() * aspect));
        let height = width / aspect;
        let at = DVec2::new(
            if d.x < 0.0 { first.x - width } else { first.x },
            if d.y < 0.0 { first.y - height } else { first.y },
        );
        (at, width)
    }

    fn place(&mut self, at: DVec2, width: f64, ed: &mut Editor) {
        let Some((name, picture)) = self.picture.take() else {
            return;
        };
        match ed.place_picture(&name, picture.clone(), at, width) {
            Ok(_) => {
                let height = width / picture.aspect();
                let units = ed.doc.units();
                ed.out.inform(format!(
                    "Placed {name}, {} × {}",
                    units.format_readout(width),
                    units.format_readout(height)
                ));
                ed.out.tool_done = true;
                self.first = None;
            }
            Err(e) => {
                ed.out.notice = Some(e);
                self.picture = Some((name, picture));
            }
        }
    }
}

impl Tool for PictureTool {
    fn kind(&self) -> ToolKind {
        ToolKind::PlacePicture
    }

    fn hint(&self) -> String {
        match (&self.picture, self.first) {
            (None, _) => "Insert picture… (File menu) chooses a picture to place".into(),
            (Some((name, _)), None) => format!("Place {name}: click where a corner of it goes"),
            (Some(_), Some(_)) => match self.true_width() {
                Some(_) => "Click the opposite corner, type its width, or press Enter for \
                            the size the file says"
                    .into(),
                None => "Click the opposite corner, or type its width and press Enter".into(),
            },
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Click(p, _) | Input::DragEnd(p, _) => {
                if self.picture.is_none() {
                    return;
                }
                let at = p.pos();
                match self.first {
                    None => self.first = Some(at),
                    Some(first) => {
                        let (corner, width) = self.boxed(first, at);
                        if width > 1e-9 {
                            self.place(corner, width, ed);
                        }
                    }
                }
            }
            // Enter (or a right click) after the first corner: the size the file says,
            // up and to the right of it.
            Input::Finish => {
                if let (Some(first), Some(width)) = (self.first, self.true_width()) {
                    self.place(first, width, ed);
                }
            }
            _ => {}
        }
    }

    fn cancel(&mut self, _ed: &mut Editor) -> bool {
        let busy = self.first.take().is_some();
        self.typed = None;
        busy
    }

    fn is_busy(&self) -> bool {
        self.first.is_some()
    }

    fn preview(&self, pointer: Option<&Pointer>) -> Vec<SketchItem> {
        let (Some(first), Some(p)) = (self.first, pointer) else {
            return Vec::new();
        };
        let (at, width) = self.boxed(first, p.pos());
        if width <= 1e-9 {
            return vec![preview_vertex(first)];
        }
        let size = DVec2::new(width, width / self.aspect());
        let c = [
            at,
            at + DVec2::new(size.x, 0.0),
            at + size,
            at + DVec2::new(0.0, size.y),
        ];
        let mut out: Vec<SketchItem> = (0..4)
            .map(|k| {
                preview(Shape::Line {
                    a: c[k],
                    b: c[(k + 1) % 4],
                })
            })
            .collect();
        // (Its diagonals, as a placeholder for a picture is drawn.)
        out.push(preview(Shape::Line { a: c[0], b: c[2] }));
        out.push(preview(Shape::Line { a: c[1], b: c[3] }));
        out.push(preview_vertex(first));
        out
    }

    fn measurement(&self, p: &Pointer) -> Option<String> {
        let first = self.first?;
        let (_, width) = self.boxed(first, p.pos());
        Some(format!(
            "{} × {}",
            p.units.format_readout(width),
            p.units.format_readout(width / self.aspect())
        ))
    }

    fn fields(&self) -> &'static [&'static str] {
        if self.first.is_some() {
            &["Width"]
        } else {
            &[]
        }
    }

    fn set_typed(&mut self, values: [Option<f64>; 2]) {
        self.typed = values[0];
    }

    fn commit_typed(&mut self, p: &Pointer, ed: &mut Editor) {
        let (Some(first), Some(_)) = (self.first, self.typed.filter(|w| *w > 0.0)) else {
            return;
        };
        let (at, width) = self.boxed(first, p.pos());
        self.place(at, width, ed);
    }
}
