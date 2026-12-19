//! Title block templates (#445): a sheet's `template` in a `.drift` file, and the
//! `.drifttb` file a template is saved to and loaded from.
//!
//! A `.drifttb` file is UTF-8 JSON:
//!
//! ```json
//! {
//!   "format": "drift-title-block",
//!   "version": 1,
//!   "name": "Studio",
//!   "border": {"left": 10.0, "margin": 10.0, "pen": 0.25, "color": "#111114"},
//!   "size": [400.0, 24.0],
//!   "stretch": true,
//!   "items": [
//!     {"type": "line", "a": [0.0, 24.0], "b": [400.0, 24.0], "pen": 0.6, "pin": "stretch"},
//!     {"type": "fill", "min": [376.0, 0.0], "max": [400.0, 24.0], "color": "#111114",
//!      "pin": "right"},
//!     {"type": "text", "at": [5.0, 8.6], "height": 5.4, "bold": true, "width": 300.0,
//!      "text": "{title}", "pin": "stretch"},
//!     {"type": "field", "at": [320.0, 3.6], "label": "Drawn", "value": "{author}",
//!      "size": 2.5, "width": 32.0, "pin": "right", "min_width": 260.0},
//!     {"type": "logo", "min": [5.0, 4.0], "max": [49.0, 20.0], "left": true}
//!   ],
//!   "revisions": "hairline",
//!   "logo": "<svg ...>"
//! }
//! ```
//!
//! Places are mm from the block's bottom-left corner. A block without `stretch` keeps its
//! `size` in the border's bottom-right corner; with it, it spans the border and `size.x` is
//! the width it was laid out at, each item keeping to its `pin` (`left`, `right`, `stretch`,
//! `scale`). An item is drawn only where the block is at least `min_width` wide and narrower
//! than `max_width`, and, with `logo`, only when the drawing has a logo (`true`) or hasn't.
//! Colours are `#rrggbb`. `logo` at the top (a `.drifttb` file only) is the logo saved with
//! the template. An item of a `type` this build doesn't know is passed over.

use drift_core::{
    DVec2, Pin, RevisionTable, Rgb, TemplateBorder, TemplateDraw, TemplateItem, TextAlign,
    TextLook, TitleBlockTemplate,
};
use serde::{Deserialize, Serialize};

use crate::LoadError;
use crate::preds::is_false;

/// The `format` of a `.drifttb` file.
const FILE_TAG: &str = "drift-title-block";
/// The `.drifttb` format this build writes; it refuses a newer one.
pub const TITLE_BLOCK_VERSION: u32 = 1;
/// The extension of a title block template file.
pub const TITLE_BLOCK_EXTENSION: &str = "drifttb";
/// How far from the block's corner (mm) a place may be: 10 m, well past any paper.
const FAR: f64 = 10_000.0;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BorderRecord {
    left: f64,
    margin: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    marks: bool,
    /// Left out for 0.7 mm, the built-in borders' pen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pen: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

/// The built-in borders' pen width (mm).
const BORDER_PEN: f64 = 0.7;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct TemplateRecord {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    border: Option<BorderRecord>,
    #[serde(default)]
    size: [f64; 2],
    #[serde(default, skip_serializing_if = "is_false")]
    stretch: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    items: Vec<serde_json::Value>,
    /// `caps` or `hairline`; left out for `boxed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revisions: Option<String>,
}

/// What every item may have besides what it draws.
#[derive(Debug, Default, Serialize, Deserialize)]
struct PlaceRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    min_width: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    max_width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    logo: Option<bool>,
}

/// How a text is set, written beside its other fields.
#[derive(Debug, Default, Serialize, Deserialize)]
struct LookRecord {
    #[serde(default, skip_serializing_if = "is_false")]
    bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    caps: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    tracking: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ItemRecord {
    Line {
        a: [f64; 2],
        b: [f64; 2],
        pen: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    Rect {
        min: [f64; 2],
        max: [f64; 2],
        pen: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    Fill {
        min: [f64; 2],
        max: [f64; 2],
        color: String,
    },
    Text {
        at: [f64; 2],
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(flatten)]
        look: LookRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        text: String,
    },
    Field {
        at: [f64; 2],
        #[serde(default)]
        label: String,
        #[serde(default)]
        value: String,
        size: f64,
        width: f64,
        #[serde(flatten)]
        look: LookRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label_color: Option<String>,
    },
    Cell {
        min: [f64; 2],
        max: [f64; 2],
        #[serde(default)]
        label: String,
        #[serde(default)]
        value: String,
        size: f64,
    },
    Spot {
        field: String,
        min: [f64; 2],
        max: [f64; 2],
        at: [f64; 2],
        height: f64,
    },
    Logo {
        min: [f64; 2],
        max: [f64; 2],
        #[serde(default, skip_serializing_if = "is_false")]
        left: bool,
    },
}

/// The item types this build reads.
const ITEM_TYPES: [&str; 8] = [
    "line", "rect", "fill", "text", "field", "cell", "spot", "logo",
];

fn hex(c: Option<Rgb>) -> Option<String> {
    c.map(Rgb::hex)
}

fn look_record(l: &TextLook) -> LookRecord {
    LookRecord {
        bold: l.bold,
        caps: l.caps,
        tracking: l.tracking,
        color: hex(l.color),
    }
}

fn item_record(item: &TemplateItem) -> Option<serde_json::Value> {
    let p = |v: DVec2| v.to_array();
    let draw = match &item.draw {
        TemplateDraw::Line { a, b, pen, color } => ItemRecord::Line {
            a: p(*a),
            b: p(*b),
            pen: *pen,
            color: hex(*color),
        },
        TemplateDraw::Rect {
            min,
            max,
            pen,
            color,
        } => ItemRecord::Rect {
            min: p(*min),
            max: p(*max),
            pen: *pen,
            color: hex(*color),
        },
        TemplateDraw::Fill { min, max, color } => ItemRecord::Fill {
            min: p(*min),
            max: p(*max),
            color: color.hex(),
        },
        TemplateDraw::Text {
            at,
            height,
            align,
            look,
            width,
            text,
        } => ItemRecord::Text {
            at: p(*at),
            height: *height,
            align: (*align != TextAlign::Left).then(|| align.name().to_owned()),
            look: look_record(look),
            width: *width,
            text: text.clone(),
        },
        TemplateDraw::Field {
            at,
            label,
            value,
            size,
            width,
            look,
            label_color,
        } => ItemRecord::Field {
            at: p(*at),
            label: label.clone(),
            value: value.clone(),
            size: *size,
            width: *width,
            look: look_record(look),
            label_color: hex(*label_color),
        },
        TemplateDraw::Cell {
            min,
            max,
            label,
            value,
            size,
        } => ItemRecord::Cell {
            min: p(*min),
            max: p(*max),
            label: label.clone(),
            value: value.clone(),
            size: *size,
        },
        TemplateDraw::Spot {
            field,
            min,
            max,
            at,
            height,
        } => ItemRecord::Spot {
            field: field.clone(),
            min: p(*min),
            max: p(*max),
            at: p(*at),
            height: *height,
        },
        TemplateDraw::Logo { min, max, left } => ItemRecord::Logo {
            min: p(*min),
            max: p(*max),
            left: *left,
        },
    };
    let mut value = serde_json::to_value(draw).ok()?;
    let place = PlaceRecord {
        pin: (item.pin != Pin::Left).then(|| item.pin.key().to_owned()),
        min_width: item.min_width,
        max_width: item.max_width,
        logo: item.logo,
    };
    if let (Some(obj), Ok(serde_json::Value::Object(extra))) =
        (value.as_object_mut(), serde_json::to_value(place))
    {
        obj.extend(extra);
    }
    Some(value)
}

pub(crate) fn template_record(t: &TitleBlockTemplate) -> TemplateRecord {
    TemplateRecord {
        name: t.name.clone(),
        border: t.border.map(|b| BorderRecord {
            left: b.left,
            margin: b.margin,
            marks: b.marks,
            pen: (b.pen != BORDER_PEN).then_some(b.pen),
            color: hex(b.color),
        }),
        size: t.size.to_array(),
        stretch: t.stretch,
        items: t.items.iter().filter_map(item_record).collect(),
        revisions: (t.revisions != RevisionTable::Boxed).then(|| t.revisions.key().to_owned()),
    }
}

/// The template a record holds. `id` names it in an error (the sheet's id, or the file).
pub(crate) fn parse_template(r: TemplateRecord, id: &str) -> Result<TitleBlockTemplate, LoadError> {
    let invalid = |field| LoadError::InvalidField {
        id: id.to_owned(),
        field,
    };
    let place = |v: [f64; 2], field| {
        let v = DVec2::from(v);
        if v.is_finite() && v.abs().max_element() <= FAR {
            Ok(v)
        } else {
            Err(invalid(field))
        }
    };
    let positive = |v: f64, field| {
        if v.is_finite() && v > 0.0 && v <= FAR {
            Ok(v)
        } else {
            Err(invalid(field))
        }
    };
    let width = |v: f64, field| {
        if v.is_finite() && (0.0..=FAR).contains(&v) {
            Ok(v)
        } else {
            Err(invalid(field))
        }
    };
    let pen = |v: f64| {
        if v.is_finite() && (0.0..=10.0).contains(&v) {
            Ok(v)
        } else {
            Err(invalid("pen"))
        }
    };
    let color = |c: Option<String>| match c {
        None => Ok(None),
        Some(c) => Rgb::parse(&c).map(Some).ok_or_else(|| invalid("color")),
    };
    let look = |l: LookRecord| -> Result<TextLook, LoadError> {
        if !l.tracking.is_finite() || !(-1.0..=2.0).contains(&l.tracking) {
            return Err(invalid("tracking"));
        }
        Ok(TextLook {
            bold: l.bold,
            caps: l.caps,
            tracking: l.tracking,
            color: color(l.color)?,
        })
    };
    let border = match r.border {
        None => None,
        Some(b) => {
            let margin = |v: f64| {
                if v.is_finite() && (0.0..=200.0).contains(&v) {
                    Ok(v)
                } else {
                    Err(invalid("border"))
                }
            };
            Some(TemplateBorder {
                left: margin(b.left)?,
                margin: margin(b.margin)?,
                marks: b.marks,
                pen: pen(b.pen.unwrap_or(BORDER_PEN))?,
                color: color(b.color)?,
            })
        }
    };
    let size = place(r.size, "size")?;
    if size.min_element() < 0.0 {
        return Err(invalid("size"));
    }
    let revisions = match r.revisions.as_deref() {
        None => RevisionTable::Boxed,
        Some(k) => RevisionTable::parse(k).ok_or_else(|| invalid("revisions"))?,
    };
    let mut items = Vec::with_capacity(r.items.len());
    for value in r.items {
        let known = value
            .get("type")
            .and_then(|t| t.as_str())
            .is_some_and(|t| ITEM_TYPES.contains(&t));
        if !known {
            // A newer Drift's: passed over.
            continue;
        }
        let at: PlaceRecord =
            serde_json::from_value(value.clone()).map_err(|_| invalid("items"))?;
        let item: ItemRecord = serde_json::from_value(value).map_err(|_| invalid("items"))?;
        let draw = match item {
            ItemRecord::Line {
                a,
                b,
                pen: w,
                color: c,
            } => TemplateDraw::Line {
                a: place(a, "items")?,
                b: place(b, "items")?,
                pen: pen(w)?,
                color: color(c)?,
            },
            ItemRecord::Rect {
                min,
                max,
                pen: w,
                color: c,
            } => TemplateDraw::Rect {
                min: place(min, "items")?,
                max: place(max, "items")?,
                pen: pen(w)?,
                color: color(c)?,
            },
            ItemRecord::Fill { min, max, color: c } => TemplateDraw::Fill {
                min: place(min, "items")?,
                max: place(max, "items")?,
                color: Rgb::parse(&c).ok_or_else(|| invalid("color"))?,
            },
            ItemRecord::Text {
                at,
                height,
                align,
                look: l,
                width: w,
                text,
            } => TemplateDraw::Text {
                at: place(at, "items")?,
                height: positive(height, "height")?,
                align: match align.as_deref() {
                    None => TextAlign::Left,
                    Some(a) => TextAlign::ALL
                        .into_iter()
                        .find(|t| t.name() == a)
                        .ok_or_else(|| invalid("align"))?,
                },
                look: look(l)?,
                width: w.map(|w| width(w, "width")).transpose()?,
                text,
            },
            ItemRecord::Field {
                at,
                label,
                value,
                size,
                width: w,
                look: l,
                label_color,
            } => TemplateDraw::Field {
                at: place(at, "items")?,
                label,
                value,
                size: positive(size, "size")?,
                width: width(w, "width")?,
                look: look(l)?,
                label_color: color(label_color)?,
            },
            ItemRecord::Cell {
                min,
                max,
                label,
                value,
                size,
            } => TemplateDraw::Cell {
                min: place(min, "items")?,
                max: place(max, "items")?,
                label,
                value,
                size: positive(size, "size")?,
            },
            ItemRecord::Spot {
                field,
                min,
                max,
                at,
                height,
            } => TemplateDraw::Spot {
                field,
                min: place(min, "items")?,
                max: place(max, "items")?,
                at: place(at, "items")?,
                height: positive(height, "height")?,
            },
            ItemRecord::Logo { min, max, left } => TemplateDraw::Logo {
                min: place(min, "items")?,
                max: place(max, "items")?,
                left,
            },
        };
        items.push(TemplateItem {
            draw,
            pin: match at.pin.as_deref() {
                None => Pin::Left,
                Some(p) => Pin::parse(p).ok_or_else(|| invalid("pin"))?,
            },
            min_width: width(at.min_width, "min_width")?,
            max_width: width(at.max_width, "max_width")?,
            logo: at.logo,
        });
    }
    Ok(TitleBlockTemplate {
        name: r.name,
        border,
        size,
        stretch: r.stretch,
        items,
        revisions,
    })
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: &'static str,
    version: u32,
    #[serde(flatten)]
    template: TemplateRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    logo: Option<&'a str>,
}

#[derive(Deserialize)]
struct FileIn {
    format: String,
    version: u32,
    #[serde(flatten)]
    template: TemplateRecord,
    #[serde(default)]
    logo: Option<String>,
}

/// A title block template as a `.drifttb` file, with `logo` (SVG text) if there is one.
pub fn save_title_block(t: &TitleBlockTemplate, logo: Option<&str>) -> String {
    let out = FileOut {
        format: FILE_TAG,
        version: TITLE_BLOCK_VERSION,
        template: template_record(t),
        logo: logo.filter(|l| !l.trim().is_empty()),
    };
    // Nothing in it can fail to serialize (numbers are checked finite where read, and a
    // template made in Drift holds only finite ones).
    serde_json::to_string_pretty(&out).unwrap_or_default() + "\n"
}

/// The template a `.drifttb` file holds, and the logo saved with it (SVG text), if any.
pub fn load_title_block(text: &str) -> Result<(TitleBlockTemplate, Option<String>), LoadError> {
    let file: FileIn = serde_json::from_str(text).map_err(LoadError::Json)?;
    if file.format != FILE_TAG {
        return Err(LoadError::NotADriftFile);
    }
    if file.version > TITLE_BLOCK_VERSION {
        return Err(LoadError::UnsupportedVersion(file.version));
    }
    let t = parse_template(file.template, "title block")?;
    Ok((t, file.logo.filter(|l| !l.trim().is_empty())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio() -> TitleBlockTemplate {
        let ink = Rgb([0x11, 0x11, 0x14]);
        TitleBlockTemplate {
            name: "Studio".into(),
            border: Some(TemplateBorder {
                left: 10.0,
                margin: 10.0,
                marks: false,
                pen: 0.25,
                color: Some(ink),
            }),
            size: DVec2::new(400.0, 24.0),
            stretch: true,
            items: vec![
                TemplateItem::new(TemplateDraw::Line {
                    a: DVec2::new(0.0, 24.0),
                    b: DVec2::new(400.0, 24.0),
                    pen: 0.6,
                    color: Some(ink),
                })
                .pinned(Pin::Stretch),
                TemplateItem::new(TemplateDraw::Rect {
                    min: DVec2::ZERO,
                    max: DVec2::new(30.0, 9.0),
                    pen: 0.18,
                    color: None,
                }),
                TemplateItem::new(TemplateDraw::Fill {
                    min: DVec2::new(376.0, 0.0),
                    max: DVec2::new(400.0, 24.0),
                    color: ink,
                })
                .pinned(Pin::Right),
                TemplateItem::new(TemplateDraw::Text {
                    at: DVec2::new(5.0, 8.6),
                    height: 5.4,
                    align: TextAlign::Left,
                    look: TextLook {
                        bold: true,
                        caps: false,
                        tracking: 0.0,
                        color: Some(ink),
                    },
                    width: Some(300.0),
                    text: "{title}".into(),
                })
                .pinned(Pin::Stretch)
                .with_logo(false)
                .from_width(100.0)
                .until_width(300.0),
                TemplateItem::new(TemplateDraw::Field {
                    at: DVec2::new(320.0, 3.6),
                    label: "Drawn".into(),
                    value: "{author}".into(),
                    size: 2.5,
                    width: 32.0,
                    look: TextLook {
                        bold: false,
                        caps: true,
                        tracking: 0.16,
                        color: None,
                    },
                    label_color: Some(Rgb([0x6e, 0x6e, 0x76])),
                })
                .pinned(Pin::Right)
                .from_width(260.0),
                TemplateItem::new(TemplateDraw::Cell {
                    min: DVec2::new(60.0, 0.0),
                    max: DVec2::new(180.0, 14.0),
                    label: "Drawing number".into(),
                    value: "{number}".into(),
                    size: 3.0,
                })
                .pinned(Pin::Scale),
                TemplateItem::new(TemplateDraw::Spot {
                    field: "date".into(),
                    min: DVec2::ZERO,
                    max: DVec2::new(30.0, 9.0),
                    at: DVec2::new(1.0, 5.0),
                    height: 1.8,
                }),
                TemplateItem::new(TemplateDraw::Logo {
                    min: DVec2::new(5.0, 4.0),
                    max: DVec2::new(49.0, 20.0),
                    left: true,
                })
                .with_logo(true),
            ],
            revisions: RevisionTable::Hairline,
        }
    }

    #[test]
    fn a_title_block_file_round_trips_with_its_logo() {
        let logo = "<svg viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>";
        let text = save_title_block(&studio(), Some(logo));
        assert!(text.contains("\"format\": \"drift-title-block\""), "{text}");
        assert!(text.contains("\"pin\": \"stretch\""), "{text}");
        let (t, l) = load_title_block(&text).unwrap();
        assert_eq!(t, studio());
        assert_eq!(l.as_deref(), Some(logo));
        let (_, none) = load_title_block(&save_title_block(&studio(), None)).unwrap();
        assert_eq!(none, None);
    }

    #[test]
    fn a_title_block_file_from_a_newer_drift_or_out_of_bounds_is_refused() {
        let text = save_title_block(&studio(), None);
        let newer = text.replace("\"version\": 1", "\"version\": 2");
        assert!(matches!(
            load_title_block(&newer),
            Err(LoadError::UnsupportedVersion(2))
        ));
        let not = text.replace("drift-title-block", "drift");
        assert!(matches!(
            load_title_block(&not),
            Err(LoadError::NotADriftFile)
        ));
        for (from, to) in [
            ("\"size\": 3.0", "\"size\": -3.0"),
            ("\"pin\": \"scale\"", "\"pin\": \"float\""),
            ("\"revisions\": \"hairline\"", "\"revisions\": \"dotted\""),
            ("\"tracking\": 0.16", "\"tracking\": 9.0"),
            ("\"color\": \"#111114\"", "\"color\": \"ink\""),
            ("\"min_width\": 260.0", "\"min_width\": -1.0"),
        ] {
            assert!(text.contains(from), "{from} in {text}");
            assert!(
                load_title_block(&text.replacen(from, to, 1)).is_err(),
                "{to}"
            );
        }
        assert!(load_title_block("not json").is_err());
    }

    #[test]
    fn an_item_a_newer_drift_added_is_passed_over() {
        let text = save_title_block(&studio(), None).replace(
            "\"items\": [",
            "\"items\": [\n    {\"type\": \"qr_code\", \"at\": [1.0, 1.0]},",
        );
        let (t, _) = load_title_block(&text).unwrap();
        assert_eq!(t, studio());
    }
}
