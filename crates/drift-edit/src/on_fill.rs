//! Lines and text over a fill they wouldn't show against: on the dark canvas a curve with
//! no colour of its own is drawn light, and vanishes on a cream fill; on the light canvas a
//! black one vanishes on a dark fill. Such a curve, or text, is drawn in the other theme's
//! ink instead, as it prints on that fill.
//!
//! Which they are is found once per revision of the drawing (and kept through a drag, so
//! what is dragged doesn't flicker): the topmost solid fill under each curve's middle
//! decides, and so does a fill for the curves of its own outline.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use drift_core::{DVec2, EntityId, FillKind, Rgb, TextId};

use crate::editor::Editor;

/// The ink for what lies on a fill the theme's own line colour doesn't show against.
pub fn ink(dark: bool) -> [u8; 3] {
    if dark {
        [0x1c, 0x1c, 0x1e]
    } else {
        [0xf2, 0xf2, 0xf0]
    }
}

/// The theme's own line colour, near enough to tell what it shows against.
fn theme_line(dark: bool) -> [u8; 3] {
    if dark {
        [0xe6, 0xe6, 0xe6]
    } else {
        [0x14, 0x14, 0x14]
    }
}

fn luminance(c: [u8; 3]) -> f64 {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// Whether the theme's line colour is hard to see on a fill of `color` at `opacity` over the
/// canvas (a contrast under 2.5 : 1).
pub fn hides_theme_lines(color: Rgb, opacity: f64, dark: bool) -> bool {
    let paper = crate::fills::paper_color(dark).0;
    let a = opacity.clamp(0.0, 1.0);
    let mix =
        |k: usize| (f64::from(color.0[k]) * a + f64::from(paper[k]) * (1.0 - a)).round() as u8;
    let (fill, line) = (
        luminance([mix(0), mix(1), mix(2)]),
        luminance(theme_line(dark)),
    );
    (fill.max(line) + 0.05) / (fill.min(line) + 0.05) < 2.5
}

/// What is drawn in the other theme's ink.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OnFill {
    pub curves: BTreeSet<EntityId>,
    pub texts: BTreeSet<TextId>,
    /// Stands for what is in it: lists made for one set are made again for another.
    pub stamp: u64,
}

pub(crate) struct OnFillCache {
    revision: u64,
    dark: bool,
    found: Rc<OnFill>,
}

impl Editor {
    /// The curves and texts over a fill the theme's line colour doesn't show against, on
    /// the dark canvas or the light one. Found from the fills' shapes as they were last
    /// found ([`Editor::fill_shapes`], which the canvas asks for every frame); kept as it
    /// was while an edit is open.
    pub fn on_fill(&self, dark: bool) -> Rc<OnFill> {
        let revision = self.doc.revision();
        if let Some(c) = self.on_fill.borrow().as_ref()
            && c.dark == dark
            && (c.revision == revision || self.doc.in_transaction())
        {
            return c.found.clone();
        }
        let found = Rc::new(self.find_on_fill(dark));
        // (Kept only when the fills' shapes are this revision's: found from older ones, it
        // is found again once they are.)
        let current = (self.fill_shapes.as_ref()).is_some_and(|c| c.revision() == revision);
        if current || self.doc.in_transaction() {
            *self.on_fill.borrow_mut() = Some(OnFillCache {
                revision,
                dark,
                found: found.clone(),
            });
        }
        found
    }

    fn find_on_fill(&self, dark: bool) -> OnFill {
        let doc = &self.doc;
        // (Without the stack every fill is under every curve, and a fill's own look is
        // all there is to go by: the same rule serves.)
        let Some(shapes) = self.fill_shapes.as_ref().map(|c| c.shapes()) else {
            return OnFill::default();
        };
        let mut curves: HashMap<EntityId, bool> = HashMap::new();
        let mut texts: HashMap<TextId, bool> = HashMap::new();
        let mut outlines: BTreeSet<EntityId> = BTreeSet::new();
        // Where each text is: the middle of its letters.
        let text_at: Vec<(TextId, DVec2)> = doc
            .texts()
            .filter_map(|(id, _)| Some((id, self.text_outline(id)?.bounds.center())))
            .collect();
        // Bottom first: the topmost fill under a thing has the last word.
        for id in self.fills_in_order() {
            let (Some(fill), Some(shape)) = (doc.fill(id), shapes.get(&id)) else {
                continue;
            };
            let layer = doc.layer(fill.layer);
            if layer.is_some_and(|l| !l.visible) {
                continue;
            }
            let own = fill.color.or(layer.and_then(|l| l.fill_colour()));
            let hides = match &fill.kind {
                // (The canvas's own colour: the theme's lines show on it.)
                FillKind::Paper => false,
                FillKind::Solid => {
                    // (Barely there: what is under it still decides.)
                    if fill.opacity < 0.25 {
                        continue;
                    }
                    let color = own.unwrap_or(crate::fills::default_fill_color(dark));
                    hides_theme_lines(color, fill.opacity, dark)
                }
                FillKind::Hatch(h) => match h.background {
                    Some(bg) => hides_theme_lines(bg, 1.0, dark),
                    None => continue,
                },
            };
            let region = &shape.region;
            for e in self.index.query(region.bounds) {
                let Some(s) = self.index.shape(e) else {
                    continue;
                };
                if matches!(s, drift_core::Shape::Point(_)) {
                    continue;
                }
                if region.contains(s.point_at(0.5)) {
                    curves.insert(e, hides);
                }
            }
            for (t, at) in &text_at {
                if region.contains(*at) {
                    texts.insert(*t, hides);
                }
            }
            if hides {
                outlines.extend(shape.curves.iter().copied());
            }
        }
        let mut found = OnFill {
            curves: curves
                .into_iter()
                .filter_map(|(e, on)| on.then_some(e))
                .chain(outlines)
                .collect(),
            texts: texts
                .into_iter()
                .filter_map(|(t, on)| on.then_some(t))
                .collect(),
            stamp: 0,
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (dark, &found.curves, &found.texts).hash(&mut h);
        found.stamp = h.finish();
        found
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{DVec2, Rgb, SketchText};

    use super::*;
    use crate::fills::FillStyle;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A 400 × 200 box filled with `color`, a line across its inside, lettering on it, and
    /// a line and lettering beside it on the bare canvas. Returns the editor and the two
    /// lines, the one inside first.
    fn sign(color: Rgb) -> (Editor, [EntityId; 2]) {
        let mut ed = Editor::default();
        ed.doc.begin();
        let corners = [v(0.0, 0.0), v(400.0, 0.0), v(400.0, 200.0), v(0.0, 200.0)];
        let ps = corners.map(|p| ed.doc.add_point(p));
        for k in 0..4 {
            ed.doc.add_line(ps[k], ps[(k + 1) % 4]).unwrap();
        }
        let line = |ed: &mut Editor, a: DVec2, b: DVec2| {
            let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
            ed.doc.add_line(a, b).unwrap()
        };
        // (Short of the sides: it divides nothing.)
        let inside = line(&mut ed, v(50.0, 100.0), v(350.0, 100.0));
        let outside = line(&mut ed, v(600.0, 100.0), v(900.0, 100.0));
        ed.doc
            .add_text(SketchText::new("OPEN", v(150.0, 30.0), 40.0));
        ed.doc
            .add_text(SketchText::new("SHUT", v(650.0, 30.0), 40.0));
        ed.commit("Sign");
        ed.prefs.fill_style = FillStyle {
            kind: drift_core::FillKind::Solid,
            color: Some(color),
            opacity: 1.0,
            weight: None,
        };
        ed.add_fill_at(v(20.0, 20.0)).expect("a fill");
        ed.fill_shapes();
        (ed, [inside, outside])
    }

    const CREAM: Rgb = Rgb([0xf4, 0xef, 0xe4]);
    const CHARCOAL: Rgb = Rgb([0x22, 0x24, 0x28]);

    fn color_of(ed: &Editor, id: EntityId, dark: bool) -> Option<[u8; 3]> {
        let items = ed.items_tagged(false, dark);
        let item = items.iter().find(|t| t.entity == Some(id)).expect("drawn");
        item.item.color
    }

    /// On the dark canvas a line and lettering on a cream fill are drawn in dark ink, the
    /// fill's own outline too; beside it on the bare canvas they keep the theme's colour.
    /// On the light canvas the same drawing needs none of it.
    #[test]
    fn lines_and_lettering_on_a_light_fill_are_dark_on_the_dark_canvas() {
        let (ed, [inside, outside]) = sign(CREAM);
        assert_eq!(color_of(&ed, inside, true), Some(ink(true)));
        assert_eq!(color_of(&ed, outside, true), None);
        let found = ed.on_fill(true);
        assert_eq!(found.texts.len(), 1, "the lettering on the sign alone");
        assert_eq!(
            found.curves.len(),
            5,
            "the line across it, and its four sides"
        );
        let texts = ed.text_items_tagged(false, true);
        let inked = texts.iter().filter(|t| t.item.color == Some(ink(true)));
        assert!(inked.count() > 0 && texts.iter().any(|t| t.item.color.is_none()));
        assert!(ed.on_fill(false).curves.is_empty(), "black shows on cream");
        assert_eq!(color_of(&ed, inside, false), None);
    }

    /// The other way round: on the light canvas a line on a charcoal fill is drawn light.
    #[test]
    fn lines_on_a_dark_fill_are_light_on_the_light_canvas() {
        let (ed, [inside, outside]) = sign(CHARCOAL);
        assert_eq!(color_of(&ed, inside, false), Some(ink(false)));
        assert_eq!(color_of(&ed, outside, false), None);
        assert!(
            ed.on_fill(true).curves.is_empty(),
            "white shows on charcoal"
        );
    }

    /// A fill that is barely there, or one over the light fill that the theme's lines do
    /// show on, leaves them as they are.
    #[test]
    fn the_topmost_fill_under_a_line_decides() {
        let (mut ed, [inside, _]) = sign(CREAM);
        let id = ed.doc.fills().next().map(|(id, _)| id).unwrap();
        let mut fill = ed.doc.fill(id).cloned().unwrap();
        fill.opacity = 0.1;
        ed.update_fill(id, fill.clone());
        ed.fill_shapes();
        assert_eq!(color_of(&ed, inside, true), None, "barely there");
        fill.opacity = 1.0;
        fill.color = Some(CHARCOAL);
        ed.update_fill(id, fill);
        ed.fill_shapes();
        assert_eq!(color_of(&ed, inside, true), None, "a dark fill");
    }

    #[test]
    fn what_hides_the_themes_lines() {
        assert!(hides_theme_lines(CREAM, 1.0, true));
        assert!(!hides_theme_lines(CREAM, 1.0, false));
        assert!(hides_theme_lines(CHARCOAL, 1.0, false));
        assert!(!hides_theme_lines(CHARCOAL, 1.0, true));
        // A light fill that is mostly see-through is the dark canvas still.
        assert!(!hides_theme_lines(CREAM, 0.1, true));
    }
}
