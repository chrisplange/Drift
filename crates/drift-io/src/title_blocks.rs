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
//!   "border": {"left": 20.0, "margin": 10.0, "marks": true},
//!   "size": [180.0, 36.0],
//!   "items": [
//!     {"type": "rect", "min": [0.0, 0.0], "max": [180.0, 36.0], "pen": 0.35},
//!     {"type": "cell", "min": [60.0, 0.0], "max": [180.0, 14.0],
//!      "label": "Drawing number", "value": "{number}", "size": 3.0},
//!     {"type": "text", "at": [4.0, 28.0], "height": 5.0, "bold": true, "text": "{title}"},
//!     {"type": "logo", "min": [4.0, 4.0], "max": [50.0, 20.0]}
//!   ],
//!   "logo": "<svg ...>"
//! }
//! ```
//!
//! Places are mm from the block's bottom-left corner; the block sits in the border's
//! bottom-right corner. `logo` (a `.drifttb` file only) is the logo saved with the template.
//! An item of a `type` this build doesn't know is passed over.

use drift_core::{DVec2, TemplateBorder, TemplateItem, TextAlign, TitleBlockTemplate};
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

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BorderRecord {
    left: f64,
    margin: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    marks: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct TemplateRecord {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    border: Option<BorderRecord>,
    #[serde(default)]
    size: [f64; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    items: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "is_false")]
    revision_caps: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ItemRecord {
    Line {
        a: [f64; 2],
        b: [f64; 2],
        pen: f64,
    },
    Rect {
        min: [f64; 2],
        max: [f64; 2],
        pen: f64,
    },
    Text {
        at: [f64; 2],
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        bold: bool,
        text: String,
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
    },
}

/// The item types this build reads.
const ITEM_TYPES: [&str; 6] = ["line", "rect", "text", "cell", "spot", "logo"];

pub(crate) fn template_record(t: &TitleBlockTemplate) -> TemplateRecord {
    let p = |v: DVec2| v.to_array();
    let items = t
        .items
        .iter()
        .map(|item| match item {
            TemplateItem::Line { a, b, pen } => ItemRecord::Line {
                a: p(*a),
                b: p(*b),
                pen: *pen,
            },
            TemplateItem::Rect { min, max, pen } => ItemRecord::Rect {
                min: p(*min),
                max: p(*max),
                pen: *pen,
            },
            TemplateItem::Text {
                at,
                height,
                align,
                bold,
                text,
            } => ItemRecord::Text {
                at: p(*at),
                height: *height,
                align: (*align != TextAlign::Left).then(|| align.name().to_owned()),
                bold: *bold,
                text: text.clone(),
            },
            TemplateItem::Cell {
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
            TemplateItem::Spot {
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
            TemplateItem::Logo { min, max } => ItemRecord::Logo {
                min: p(*min),
                max: p(*max),
            },
        })
        .filter_map(|r| serde_json::to_value(r).ok())
        .collect();
    TemplateRecord {
        name: t.name.clone(),
        border: t.border.map(|b| BorderRecord {
            left: b.left,
            margin: b.margin,
            marks: b.marks,
        }),
        size: p(t.size),
        items,
        revision_caps: t.revision_caps,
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
    let pen = |v: f64| {
        if v.is_finite() && (0.0..=10.0).contains(&v) {
            Ok(v)
        } else {
            Err(invalid("pen"))
        }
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
            })
        }
    };
    let size = place(r.size, "size")?;
    if size.min_element() < 0.0 {
        return Err(invalid("size"));
    }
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
        let item: ItemRecord = serde_json::from_value(value).map_err(|_| invalid("items"))?;
        items.push(match item {
            ItemRecord::Line { a, b, pen: w } => TemplateItem::Line {
                a: place(a, "items")?,
                b: place(b, "items")?,
                pen: pen(w)?,
            },
            ItemRecord::Rect { min, max, pen: w } => TemplateItem::Rect {
                min: place(min, "items")?,
                max: place(max, "items")?,
                pen: pen(w)?,
            },
            ItemRecord::Text {
                at,
                height,
                align,
                bold,
                text,
            } => TemplateItem::Text {
                at: place(at, "items")?,
                height: positive(height, "height")?,
                align: match align.as_deref() {
                    None => TextAlign::Left,
                    Some(a) => TextAlign::ALL
                        .into_iter()
                        .find(|t| t.name() == a)
                        .ok_or_else(|| invalid("align"))?,
                },
                bold,
                text,
            },
            ItemRecord::Cell {
                min,
                max,
                label,
                value,
                size,
            } => TemplateItem::Cell {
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
            } => TemplateItem::Spot {
                field,
                min: place(min, "items")?,
                max: place(max, "items")?,
                at: place(at, "items")?,
                height: positive(height, "height")?,
            },
            ItemRecord::Logo { min, max } => TemplateItem::Logo {
                min: place(min, "items")?,
                max: place(max, "items")?,
            },
        });
    }
    Ok(TitleBlockTemplate {
        name: r.name,
        border,
        size,
        items,
        revision_caps: r.revision_caps,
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
        TitleBlockTemplate {
            name: "Studio".into(),
            border: Some(TemplateBorder {
                left: 20.0,
                margin: 10.0,
                marks: true,
            }),
            size: DVec2::new(180.0, 36.0),
            items: vec![
                TemplateItem::Rect {
                    min: DVec2::ZERO,
                    max: DVec2::new(180.0, 36.0),
                    pen: 0.35,
                },
                TemplateItem::Line {
                    a: DVec2::new(60.0, 0.0),
                    b: DVec2::new(60.0, 36.0),
                    pen: 0.18,
                },
                TemplateItem::Text {
                    at: DVec2::new(170.0, 28.0),
                    height: 5.0,
                    align: TextAlign::Right,
                    bold: true,
                    text: "{title}".into(),
                },
                TemplateItem::Cell {
                    min: DVec2::new(60.0, 0.0),
                    max: DVec2::new(180.0, 14.0),
                    label: "Drawing number".into(),
                    value: "{number}".into(),
                    size: 3.0,
                },
                TemplateItem::Spot {
                    field: "date".into(),
                    min: DVec2::ZERO,
                    max: DVec2::new(30.0, 9.0),
                    at: DVec2::new(1.0, 5.0),
                    height: 1.8,
                },
                TemplateItem::Logo {
                    min: DVec2::new(4.0, 20.0),
                    max: DVec2::new(56.0, 34.0),
                },
            ],
            revision_caps: true,
        }
    }

    #[test]
    fn a_title_block_file_round_trips_with_its_logo() {
        let logo = "<svg viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>";
        let text = save_title_block(&studio(), Some(logo));
        assert!(text.contains("\"format\": \"drift-title-block\""), "{text}");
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
        let far = text.replace("\"size\": 3.0", "\"size\": -3.0");
        assert!(load_title_block(&far).is_err());
        let align = text.replace("\"right\"", "\"sideways\"");
        assert!(load_title_block(&align).is_err());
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
