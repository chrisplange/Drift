//! File records for sketch text (format 15).

use drift_core::{DVec2, LayerId, Rgb, SketchText, TextAlign, TextFont, TextId};
use serde::{Deserialize, Serialize};

use crate::{LoadError, parse_layer_id, parse_prefixed};

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_sans(f: &String) -> bool {
    *f == TextFont::Sans.name()
}

fn sans() -> String {
    TextFont::Sans.name()
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct TextRecord {
    pub(crate) id: String,
    text: String,
    at: [f64; 2],
    height: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    angle: f64,
    #[serde(default = "sans", skip_serializing_if = "is_sans")]
    font: String,
    /// The whole text in bold (#502).
    #[serde(default, skip_serializing_if = "is_false")]
    bold: bool,
    /// The whole text slanted (#502).
    #[serde(default, skip_serializing_if = "is_false")]
    italic: bool,
    /// `center` or `right`; left when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    align: Option<String>,
    /// Line spacing in cap heights, when not the usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spacing: Option<f64>,
    /// The width lines are wrapped to (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wrap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[cfg(not(feature = "demo"))]
pub(crate) fn text_record(id: TextId, t: &SketchText) -> TextRecord {
    TextRecord {
        id: id.to_string(),
        text: t.text.clone(),
        at: t.at.to_array(),
        height: t.height,
        angle: t.angle,
        font: t.font.name(),
        bold: t.bold,
        italic: t.italic,
        align: (t.align != TextAlign::Left).then(|| t.align.name().to_owned()),
        spacing: (t.spacing != SketchText::SPACING).then_some(t.spacing),
        wrap: t.wrap,
        layer: (t.layer != LayerId::DEFAULT).then(|| t.layer.to_string()),
        color: t.appearance.color.map(Rgb::hex),
    }
}

pub(crate) fn parse_text(r: TextRecord) -> Result<(TextId, SketchText), LoadError> {
    let id = TextId(parse_prefixed(&r.id, 't')?);
    let bad = |field: &'static str| LoadError::MissingField {
        id: r.id.clone(),
        field,
    };
    let invalid = |field: &'static str| LoadError::InvalidField {
        id: r.id.clone(),
        field,
    };
    if !(r.height > 0.0 && r.height.is_finite()) {
        return Err(invalid("height"));
    }
    let at = DVec2::from_array(r.at);
    if !at.is_finite() || !r.angle.is_finite() {
        return Err(LoadError::NonFinite(r.id.clone()));
    }
    let font = TextFont::from_name(&r.font).ok_or_else(|| bad("font"))?;
    let layer = match &r.layer {
        Some(l) => parse_layer_id(l)?,
        None => LayerId::DEFAULT,
    };
    let mut text = SketchText::new(r.text.clone(), at, r.height);
    text.angle = r.angle;
    text.font = font;
    text.bold = r.bold;
    text.italic = r.italic;
    text.align = match &r.align {
        Some(a) => TextAlign::from_name(a).ok_or_else(|| bad("align"))?,
        None => TextAlign::Left,
    };
    if let Some(spacing) = r.spacing {
        if !(spacing.is_finite() && spacing > 0.0) {
            return Err(invalid("spacing"));
        }
        text.spacing = spacing;
    }
    if let Some(wrap) = r.wrap {
        if !(wrap.is_finite() && wrap > 0.0) {
            return Err(invalid("wrap"));
        }
        text.wrap = Some(wrap);
    }
    text.layer = layer;
    text.appearance.color = match &r.color {
        Some(c) => Some(Rgb::parse(c).ok_or_else(|| bad("color"))?),
        None => None,
    };
    Ok((id, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "demo"))]
    #[test]
    fn bold_and_italic_are_kept_and_left_out_when_off() {
        let mut t = SketchText::new("A", DVec2::ZERO, 3.0);
        let plain = serde_json::to_string(&text_record(TextId(1), &t)).unwrap();
        assert!(
            !plain.contains("bold") && !plain.contains("italic"),
            "{plain}"
        );
        t.bold = true;
        t.italic = true;
        let styled = serde_json::to_string(&text_record(TextId(1), &t)).unwrap();
        assert!(styled.contains(r#""bold":true"#) && styled.contains(r#""italic":true"#));
        let back = parse_text(serde_json::from_str(&styled).unwrap())
            .unwrap()
            .1;
        assert_eq!(back, t);
        let only_italic = parse_text(
            serde_json::from_str(r#"{"id":"t2","text":"B","at":[0,0],"height":2,"italic":true}"#)
                .unwrap(),
        )
        .unwrap()
        .1;
        assert!(only_italic.italic && !only_italic.bold);
    }

    fn record(height: f64) -> TextRecord {
        TextRecord {
            id: "t1".into(),
            text: "A".into(),
            at: [0.0, 0.0],
            height,
            angle: 0.0,
            font: TextFont::Sans.name(),
            align: None,
            spacing: None,
            wrap: None,
            layer: None,
            color: None,
            bold: false,
            italic: false,
        }
    }

    /// A height that is there but unusable is called invalid, not missing (#568).
    #[test]
    fn a_bad_height_is_invalid_not_missing() {
        for h in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let err = parse_text(record(h)).unwrap_err();
            assert_eq!(err.to_string(), "t1 has an invalid \"height\"", "{h}");
        }
        assert!(parse_text(record(2.5)).is_ok());
    }
}
