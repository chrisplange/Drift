//! `label`: the name of a room, put where nothing is once all else is drawn.

use super::*;
use crate::agent::clear_spot;

/// A room's label, waiting for the rest of the script.
pub(super) struct Waiting {
    step: usize,
    line: usize,
    of: Path,
    text: String,
    height: f64,
    /// The layer new things went on at its line.
    layer: String,
    /// The room as it was at its line, for one that is gone by the end (made a block of).
    outline: Vec<DVec2>,
}

impl Runner<'_> {
    pub(super) fn label(
        &mut self,
        line: usize,
        of: &Path,
        text: &str,
        height: Option<&Expr>,
        centred: bool,
    ) -> R<()> {
        let height = match height {
            Some(h) => Some(self.len(h)?).filter(|h| drift_core::SketchText::valid_height(*h)),
            None => None,
        }
        .unwrap_or(self.doc().draft_style().text_world_height());
        if !centred
            && self.rooms.contains(&of.root)
            && let Target::Area(outline) = self.resolve(of)?
        {
            let layer = self.layer_arg(self.doc().current_layer());
            self.labels.push(Waiting {
                step: self.step,
                line,
                of: of.clone(),
                text: text.to_owned(),
                height,
                layer,
                outline,
            });
            return Ok(());
        }
        let mut at = self.centre_of(of)?;
        at.y -= height / 2.0;
        self.exec(
            "add_text",
            json!({ "text": text, "at": xy(at), "height": height, "align": "center" }),
        )?;
        Ok(())
    }

    /// Put the rooms' labels in, now all they should keep clear of is there. (While one is,
    /// [`step`](Self::step) is its statement.)
    pub fn place_labels(&mut self) -> R<()> {
        for w in std::mem::take(&mut self.labels) {
            self.step = w.step;
            self.place_label(w)?;
        }
        Ok(())
    }

    /// A room as it is now: its outline, or what trims have left of the one it had.
    pub(super) fn room_now(&self, of: &Path, was: Vec<DVec2>) -> clear_spot::Room {
        let trims: Vec<_> = (self.trims.iter())
            .filter(|t| t.what == of.root)
            .map(|t| (t.inside, t.by.clone()))
            .collect();
        let had = self.trim_areas.get(&of.root).map(outline_of);
        let outline = match (had, self.resolve(of)) {
            (Some(had), _) if !trims.is_empty() && had.len() > 2 => had,
            (_, Ok(Target::Area(now))) => now,
            _ => was,
        };
        clear_spot::Room { outline, trims }
    }

    fn place_label(&mut self, w: Waiting) -> R<()> {
        let room = self.room_now(&w.of, w.outline.clone());
        let style = drift_core::SketchText::new("", DVec2::ZERO, w.height);
        // On one line where that is clear, else on two, or a word to a line.
        let mut best: Option<(clear_spot::Spot, String, clear_spot::TextBox)> = None;
        for text in settings(&w.text, &style) {
            let size = clear_spot::text_box(&drift_core::SketchText {
                text: text.clone(),
                ..style.clone()
            });
            let spot =
                clear_spot::clear_spot(&self.s.editor, &room, &self.dim_bands, size.size, w.height);
            let done = spot.covers <= 0.0;
            if best.as_ref().is_none_or(|(b, ..)| spot.covers < b.covers) {
                best = Some((spot, text, size));
            }
            if done {
                break;
            }
        }
        let (spot, text, size) = best.ok_or("a label needs a text")?;
        let at = spot.at - DVec2::new(0.0, size.size.y / 2.0 - size.base);
        self.exec(
            "add_text",
            json!({ "text": text, "at": xy(at), "height": w.height, "align": "center", "layer": w.layer }),
        )?;
        if spot.covers > 0.0 {
            self.warnings.push(json!({
                "line": w.line,
                "warning": format!(
                    "there is no clear spot in {} for its label \"{}\": it is where it covers least \
                     (move a piece, or give it a shorter name or a smaller `height`)",
                    w.of, w.text
                ),
            }));
        }
        Ok(())
    }
}

/// The ways to set a name, the best first: on one line, on two as even as they go, and a word
/// to a line.
fn settings(text: &str, style: &drift_core::SketchText) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = vec![text.to_owned()];
    let width = |text: &str| {
        let text = drift_core::SketchText {
            text: text.to_owned(),
            ..style.clone()
        };
        clear_spot::text_box(&text).size.x
    };
    let two = (1..words.len())
        .map(|k| format!("{}\n{}", words[..k].join(" "), words[k..].join(" ")))
        .min_by(|a, b| width(a).total_cmp(&width(b)));
    out.extend(two);
    if words.len() > 2 {
        out.push(words.join("\n"));
    }
    out
}

/// The outline of an area as the trim tool takes it (its largest loop).
fn outline_of(area: &Value) -> Vec<DVec2> {
    let point = |p: &Value| Some(DVec2::new(p[0].as_f64()?, p[1].as_f64()?));
    area.as_array()
        .into_iter()
        .flatten()
        .filter_map(|lp| Some(lp.as_array()?.iter().filter_map(point).collect()))
        .max_by(|a: &Vec<DVec2>, b| clear_spot::area(a).total_cmp(&clear_spot::area(b)))
        .unwrap_or_default()
}

/// A trim of a whole shape: what lies inside `by` went, or what lies outside it.
pub(super) struct Trimmed {
    what: String,
    inside: bool,
    by: Vec<DVec2>,
}

impl Trimmed {
    pub fn new(what: &str, inside: bool, area: &Value) -> Self {
        Self {
            what: what.to_owned(),
            inside,
            by: outline_of(area),
        }
    }
}
