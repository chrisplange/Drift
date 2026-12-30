//! File records for sheets (format 8), views (format 27) and a sheet's own annotations
//! (format 45; linework on the paper from 52, filled areas from 53).

use drift_core::{Anchor, BlockId, FillKind, FillStyle, PaperSymbol};
use drift_core::{
    Bounds, DVec2, DetailShape, Issue, IssueId, PaperSize, Revision, Sheet, SheetColours, SheetId,
    TitleBlock, TitleFields,
};
use drift_core::{
    CloudShow, OpeningsShown, PaperTable, RevisionCloud, Shows, TableColumn, TableSource,
};
use drift_core::{
    Constraint, NoteStyle, PortId, SheetAnnotation, SheetAnnotationId, SheetLeader, StyleOverride,
};
use drift_core::{FieldSet, Project, View, ViewFrame, ViewId, Viewport};
use drift_core::{Guides, QuarterTurn, SheetMaster, SheetMasterId};
use drift_core::{LayerId, LayerLook, NoteFrame, SheetItem, TextAlign};
use drift_core::{LeaderEnd, LineType, LineWeight, PaperPen, PaperShape, Rgb};
use drift_core::{ViewTemplate, ViewTemplateId, ViewThing};
use serde::{Deserialize, Serialize};

use crate::drafting::{LeaderRecord, StyleRecord, ToleranceRecord};
use crate::preds::{is_false, is_true, yes};
use crate::walls::PocheRecord;
use crate::{LoadError, parse_prefixed};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct FieldsRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    number: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    checked: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    company: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    material: String,
    /// What the sheet is issued for (v30).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    status: String,
}

/// The project the sheets share (v30).
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct ProjectRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    number: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    client: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    company: String,
    /// `architectural`; left out for mechanical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<String>,
    /// What sheets' files are called (an addition, #805): `{number} {name}` where left out.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    file_names: String,
}

pub(crate) fn project_record(p: &Project) -> Option<ProjectRecord> {
    // (Its own fields are a table of the file's: a build that doesn't know them could write
    // a project of its own over them here.)
    let shared = Project {
        custom: Vec::new(),
        ..p.clone()
    };
    (shared != Project::default()).then(|| ProjectRecord {
        name: p.name.clone(),
        number: p.number.clone(),
        client: p.client.clone(),
        address: p.address.clone(),
        company: p.company.clone(),
        fields: (p.fields != FieldSet::Mechanical).then(|| p.fields.key().into()),
        file_names: p.file_names.clone(),
    })
}

pub(crate) fn parse_project(r: ProjectRecord) -> Result<Project, LoadError> {
    let fields = match r.fields.as_deref() {
        None => FieldSet::Mechanical,
        Some(k) => FieldSet::parse(k).ok_or_else(|| LoadError::MissingField {
            id: "project".into(),
            field: "fields",
        })?,
    };
    Ok(Project {
        name: r.name,
        number: r.number,
        client: r.client,
        address: r.address,
        company: r.company,
        fields,
        file_names: r.file_names,
        custom: Vec::new(),
    })
}

/// A field of the drawing's own that every sheet has (54.2): its name, and what a sheet with
/// no value of its own reads.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CustomFieldRecord {
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) value: String,
}

/// A sheet's group, and its own values of the drawing's fields (54.2). `sheet` is the number
/// and name the sheet had when this was written: a build that doesn't know this moves sheets
/// between ids when they are reordered and leaves it behind, and by them it is found again.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SetRecord {
    sheet: [String; 2],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    group: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    custom: std::collections::BTreeMap<String, String>,
    /// The title block master the sheet follows (54.13). Here and not beside its title block, so
    /// that it is found again with the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    master: Option<String>,
}

/// Each sheet's group and own values, by its place among `records`: those written with it,
/// unless a build that doesn't know them moved sheets between ids since. Then each goes to its
/// sheet, found by its number and name, else by its name, else by its number; one whose sheet
/// isn't there any more goes nowhere.
pub(crate) fn sets_of(records: &[SheetRecord]) -> Vec<SheetSet> {
    let own = |r: &SheetRecord| [r.fields.number.clone(), r.name.clone()];
    let sheets: Vec<[String; 2]> = records.iter().map(own).collect();
    let sets: Vec<Option<&SetRecord>> = records.iter().map(|r| r.set.as_ref()).collect();
    let mut to: Vec<Option<usize>> = vec![None; records.len()];
    let mut taken = vec![false; records.len()];
    let mut left: Vec<(usize, &SetRecord)> = Vec::new();
    for (k, set) in sets.iter().enumerate() {
        match set {
            Some(set) if set.sheet == sheets[k] => (to[k], taken[k]) = (Some(k), true),
            Some(set) => left.push((k, *set)),
            None => {}
        }
    }
    // Whether the rest are the sheets they were, only elsewhere.
    let only_moved = left.iter().all(|(_, set)| sheets.contains(&set.sheet));
    // The one sheet like the set's by `part`s of its number and name, if no other set is.
    let one = |set: &SetRecord, parts: &[usize], taken: &[bool]| {
        let like = |s: &[String; 2]| parts.iter().all(|p| s[*p] == set.sheet[*p]);
        if parts.iter().all(|p| set.sheet[*p].trim().is_empty()) {
            return None;
        }
        let several = sets.iter().flatten().filter(|s| like(&s.sheet)).count() > 1;
        let mut there = (0..sheets.len()).filter(|j| !taken[*j] && like(&sheets[*j]));
        let found = there.next().filter(|_| !several)?;
        there.next().is_none().then_some(found)
    };
    let shared = |name: &str| sheets.iter().filter(|s| s[1] == name).count() > 1;
    // (Renumbered where it is, among sheets of one name: its old number may be another's now.)
    left.retain(|(k, set)| {
        let stays = !only_moved && sheets[*k][1] == set.sheet[1] && shared(&set.sheet[1]);
        if stays {
            (to[*k], taken[*k]) = (Some(*k), true);
        }
        !stays
    });
    for parts in [&[0, 1][..], &[1], &[0]] {
        left.retain(|(k, set)| {
            let found = one(set, parts, &taken);
            if let Some(j) = found {
                (to[*k], taken[j]) = (Some(j), true);
            }
            found.is_none()
        });
    }
    // One given another number and another name stays where it is, if sheets weren't moved.
    let moved = to
        .iter()
        .enumerate()
        .any(|(k, j)| j.is_some_and(|j| j != k));
    for (k, _) in left {
        if !moved && !taken[k] {
            to[k] = Some(k);
        }
    }
    let mut out: Vec<SheetSet> = records.iter().map(|_| Default::default()).collect();
    for (set, j) in sets.iter().zip(to) {
        if let (Some(set), Some(j)) = (set, j) {
            // (One that is no id is refused with its sheet.)
            let master = set.master.as_deref();
            let master = master.and_then(|m| parse_prefixed(m, 'h').ok());
            out[j] = SheetSet {
                group: set.group.clone(),
                custom: set.custom.clone(),
                master: master.map(SheetMasterId),
            };
        }
    }
    out
}

/// A sheet's group, its own values of the drawing's fields, and the master it follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SheetSet {
    pub(crate) group: String,
    pub(crate) custom: std::collections::BTreeMap<String, String>,
    pub(crate) master: Option<SheetMasterId>,
}

/// A title block master (54.13): its title block as a sheet has one, and its guide lines, mm from
/// the paper's left and bottom edges.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SheetMasterRecord {
    id: String,
    #[serde(default)]
    name: String,
    title_block: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<crate::title_blocks::TemplateRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    guides_x: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    guides_y: Vec<f64>,
}

pub(crate) fn sheet_master_record((id, m): (&SheetMasterId, &SheetMaster)) -> SheetMasterRecord {
    let template = m.template.as_deref();
    SheetMasterRecord {
        id: id.to_string(),
        name: m.name.clone(),
        title_block: m.title_block.key().into(),
        template: template.map(crate::title_blocks::template_record),
        guides_x: m.guides.x.clone(),
        guides_y: m.guides.y.clone(),
    }
}

pub(crate) fn parse_sheet_master(
    r: SheetMasterRecord,
) -> Result<(SheetMasterId, SheetMaster), LoadError> {
    let id = parse_prefixed(&r.id, 'h')?;
    if id >= u32::MAX / 2 {
        return Err(LoadError::BadId(r.id));
    }
    let title_block = TitleBlock::parse(&r.title_block).ok_or_else(|| LoadError::MissingField {
        id: r.id.clone(),
        field: "title_block",
    })?;
    let template = match r.template {
        Some(t) => Some(crate::title_blocks::parse_template(t, &r.id)?),
        None => None,
    };
    let master = SheetMaster {
        name: r.name,
        title_block,
        template: template
            .filter(|t| t.fallback() == title_block)
            .map(std::sync::Arc::new),
        guides: Guides {
            x: r.guides_x,
            y: r.guides_y,
        },
    };
    Ok((SheetMasterId(id), master))
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct RevisionRecord {
    rev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    by: String,
    /// The entry of the drawing's list it is, whose text this then is (v53).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issue: Option<String>,
}

/// One of the drawing's revisions (v53).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct IssueRecord {
    id: String,
    rev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    to: String,
    #[serde(default, skip_serializing_if = "is_false")]
    issued: bool,
    /// How much of its clouds is drawn; left out while they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clouds: Option<String>,
}

pub(crate) fn issue_record((id, i): &(IssueId, Issue)) -> IssueRecord {
    IssueRecord {
        id: id.to_string(),
        rev: i.rev.clone(),
        date: i.date.clone(),
        description: i.description.clone(),
        by: i.by.clone(),
        to: i.to.clone(),
        issued: i.issued,
        clouds: (i.clouds != CloudShow::All).then(|| i.clouds.key().to_owned()),
    }
}

pub(crate) fn parse_issue(r: IssueRecord) -> Result<(IssueId, Issue), LoadError> {
    let id = parse_prefixed(&r.id, 'j').map(IssueId)?;
    let clouds =
        match &r.clouds {
            None => CloudShow::All,
            // (Drawn whole is written by leaving it out.)
            Some(k) => CloudShow::parse(k).filter(|c| *c != CloudShow::All).ok_or(
                LoadError::InvalidField {
                    id: r.id,
                    field: "clouds",
                },
            )?,
        };
    let issue = Issue {
        rev: r.rev,
        date: r.date,
        description: r.description,
        by: r.by,
        to: r.to,
        issued: r.issued,
        clouds,
    };
    Ok((id, issue))
}

/// A view of the model: a named crop at a scale.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ViewRecord {
    pub(crate) id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    scale: f64,
    center: [f64; 2],
    /// The crop's width and height (world mm).
    size: [f64; 2],
    /// Written only when hidden in the view.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    dimensions: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    notes: bool,
    /// Construction geometry shown in the view; written only when shown (format 32).
    #[serde(default, skip_serializing_if = "is_false")]
    construction: bool,
    /// The crop shown on the canvas; written only when hidden.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    crop: bool,
    /// Layers left out of the view (format 28).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_layers: Vec<String>,
    /// How some layers look in the view (an addition, #805).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layer_looks: Vec<LayerLookRecord>,
    /// Things of the model left out of the view, by their ids, and how single ones look in it
    /// (54.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_things: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    thing_looks: Vec<ThingLookRecord>,
    /// The sweeps among them (54.30), apart: a build that doesn't know a kind of thing lets go
    /// of it when it writes those lists, and keeps a field it doesn't know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden_sweeps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sweep_looks: Vec<ThingLookRecord>,
    /// Fills and hatches, and the model's text, in the view: written only when left out
    /// (additions, #805).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    fills: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    texts: bool,
    /// The marks of doors, windows and openings, in the view: written only when shown (an
    /// addition, #805).
    #[serde(default, skip_serializing_if = "is_false")]
    opening_marks: bool,
    /// Set for a detail view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<DetailRecord>,
    /// The view template it follows (54.3), whose settings it has written out too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<String>,
}

/// A view a sheet's note reads, and the viewport of it; without one, the first.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ViewRefRecord {
    view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<String>,
}

/// Settings of views under a name (54.3). One left out is left to each view: a list that is
/// there and empty is set.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ViewTemplateRecord {
    pub(crate) id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dimensions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    construction: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fills: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    texts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opening_marks: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hidden_layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layer_looks: Option<Vec<LayerLookRecord>>,
}

pub(crate) fn view_template_record(
    (id, t): (&ViewTemplateId, &ViewTemplate),
) -> ViewTemplateRecord {
    let layers =
        |h: &std::collections::BTreeSet<LayerId>| h.iter().map(LayerId::to_string).collect();
    ViewTemplateRecord {
        id: id.to_string(),
        name: t.name.clone(),
        dimensions: t.dimensions,
        notes: t.notes,
        construction: t.construction,
        fills: t.fills,
        texts: t.texts,
        opening_marks: t.opening_marks,
        hidden_layers: t.hidden_layers.as_ref().map(layers),
        layer_looks: t.layer_looks.as_ref().map(look_records),
    }
}

pub(crate) fn parse_view_template(
    r: ViewTemplateRecord,
) -> Result<(ViewTemplateId, ViewTemplate), LoadError> {
    let id = parse_prefixed(&r.id, 'h')?;
    if id >= u32::MAX / 2 {
        return Err(LoadError::BadId(r.id));
    }
    let hidden = r.hidden_layers.as_deref().map(parse_layers).transpose()?;
    let looks = r.layer_looks.as_deref().map(|l| parse_looks(&r.id, l));
    let template = ViewTemplate {
        name: r.name,
        dimensions: r.dimensions,
        notes: r.notes,
        construction: r.construction,
        fills: r.fills,
        opening_marks: r.opening_marks,
        texts: r.texts,
        hidden_layers: hidden,
        layer_looks: looks.transpose()?,
    };
    Ok((ViewTemplateId(id), template))
}

fn look_records(looks: &std::collections::BTreeMap<LayerId, LayerLook>) -> Vec<LayerLookRecord> {
    let looks = looks.iter().filter(|(_, l)| !l.is_empty());
    looks
        .map(|(id, l)| LayerLookRecord {
            layer: id.to_string(),
            look: look_record(l),
        })
        .collect()
}

fn look_record(l: &LayerLook) -> LookRecord {
    LookRecord {
        color: l.color.map(Rgb::hex),
        weight: l.weight.map(LineWeight::mm),
        linetype: l.line_type.map(|t| t.name().to_owned()),
        halftone: l.halftone,
    }
}

/// A look of view or view template `id`.
fn parse_look(id: &str, l: &LookRecord) -> Result<LayerLook, LoadError> {
    let bad = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    Ok(LayerLook {
        color: match &l.color {
            Some(c) => Some(Rgb::parse(c).ok_or_else(|| bad("color"))?),
            None => None,
        },
        weight: match l.weight {
            Some(w) if !(w.is_finite() && w >= 0.0) => return Err(bad("weight")),
            w => w.map(LineWeight::nearest_cad),
        },
        // (One this build doesn't know, or none at all, is the layer's.)
        line_type: l
            .linetype
            .as_deref()
            .and_then(LineType::from_name)
            .filter(|t| t.is_stroked()),
        halftone: l.halftone,
    })
}

/// How many of the things `r` hides, or has look their own way, are of a kind this build lacks.
pub(crate) fn unknown_things(r: &ViewRecord) -> usize {
    let looks = r.thing_looks.iter().map(|l| &l.of);
    let all: std::collections::BTreeSet<_> = r.hidden_things.iter().chain(looks).collect();
    all.iter().filter(|t| ViewThing::parse(t).is_none()).count()
}

fn parse_layers(layers: &[String]) -> Result<std::collections::BTreeSet<LayerId>, LoadError> {
    layers.iter().map(|l| crate::parse_layer_id(l)).collect()
}

/// The looks of layers of the view or the view template `id`.
fn parse_looks(
    id: &str,
    records: &[LayerLookRecord],
) -> Result<std::collections::BTreeMap<LayerId, LayerLook>, LoadError> {
    let mut looks = std::collections::BTreeMap::new();
    for l in records {
        let layer = crate::parse_layer_id(&l.layer)?;
        let look = parse_look(id, &l.look)?;
        if !look.is_empty() {
            looks.insert(layer, look);
        }
    }
    Ok(looks)
}

/// How a layer looks in a view: what it sets, spelled as the layer's own is.
#[derive(Debug, Serialize, Deserialize)]
struct LayerLookRecord {
    layer: String,
    #[serde(flatten)]
    look: LookRecord,
}

/// How a single thing looks in a view (54.6).
#[derive(Debug, Serialize, Deserialize)]
struct ThingLookRecord {
    of: String,
    #[serde(flatten)]
    look: LookRecord,
}

#[derive(Debug, Serialize, Deserialize)]
struct LookRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linetype: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    halftone: bool,
}

/// What makes a view a detail of another.
#[derive(Debug, Serialize, Deserialize)]
struct DetailRecord {
    /// The view it was called out from; left out once that is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    label: String,
    /// `rectangle`; left out for a circle (the one in the view's crop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<String>,
    /// Where the letter sits round the outline (radians).
    angle: f64,
    /// Set for a callout that is a bubble: how long its leader is (paper mm; 54.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bubble: Option<f64>,
    #[serde(flatten)]
    set: crate::drafting::MarkSetRecord,
}

pub(crate) fn view_record(id: ViewId, v: &View) -> ViewRecord {
    let is_sweep = |t: &ViewThing| matches!(t, ViewThing::Sweep(_));
    let hidden = |sweeps: bool| -> Vec<String> {
        let of = v.hidden_things.iter().filter(|t| is_sweep(t) == sweeps);
        of.map(ViewThing::to_string).collect()
    };
    let looks = |sweeps: bool| -> Vec<ThingLookRecord> {
        let of = v.thing_looks.iter().filter(|(t, _)| is_sweep(t) == sweeps);
        of.filter(|(_, l)| !l.is_empty())
            .map(|(t, l)| ThingLookRecord {
                of: t.to_string(),
                look: look_record(l),
            })
            .collect()
    };
    ViewRecord {
        id: id.to_string(),
        name: v.name.clone(),
        scale: v.scale,
        center: v.center.to_array(),
        size: v.size.to_array(),
        dimensions: v.dimensions,
        notes: v.notes,
        construction: v.construction,
        crop: v.crop_visible,
        hidden_layers: v.hidden_layers.iter().map(LayerId::to_string).collect(),
        layer_looks: look_records(&v.layer_looks),
        hidden_things: hidden(false),
        thing_looks: looks(false),
        hidden_sweeps: hidden(true),
        sweep_looks: looks(true),
        fills: v.fills,
        texts: v.texts,
        opening_marks: v.opening_marks,
        detail: v.detail.as_ref().map(|d| DetailRecord {
            parent: d.parent.map(|p| p.to_string()),
            label: d.label.clone(),
            shape: (d.shape != DetailShape::Circle).then(|| d.shape.key().into()),
            angle: d.angle,
            bubble: d.bubble,
            set: crate::drafting::mark_set_record(&d.set),
        }),
        template: v.template.map(|t| t.to_string()),
    }
}

pub(crate) fn parse_view(r: ViewRecord) -> Result<(ViewId, View), LoadError> {
    let bad = |field| LoadError::MissingField {
        id: r.id.clone(),
        field,
    };
    if !(r.scale.is_finite() && r.scale > 0.0) {
        return Err(bad("scale"));
    }
    let (center, size) = (DVec2::from_array(r.center), DVec2::from_array(r.size));
    if !center.is_finite() || !size.is_finite() {
        return Err(LoadError::NonFinite(r.id.clone()));
    }
    if size.min_element() <= 0.0 {
        return Err(bad("size"));
    }
    let id = ViewId(parse_prefixed(&r.id, 'w')?);
    let hidden_layers = parse_layers(&r.hidden_layers)?;
    let layer_looks = parse_looks(&r.id, &r.layer_looks)?;
    // (A kind of thing this build lacks is passed over, and said: `unknown_things`.)
    let hidden_things = r.hidden_things.iter().chain(&r.hidden_sweeps);
    let hidden_things = hidden_things.filter_map(|t| ViewThing::parse(t)).collect();
    let mut thing_looks = std::collections::BTreeMap::new();
    for l in r.thing_looks.iter().chain(&r.sweep_looks) {
        let look = parse_look(&r.id, &l.look)?;
        let of = ViewThing::parse(&l.of).filter(|t| t.takes_look() && !look.is_empty());
        thing_looks.extend(of.map(|t| (t, look)));
    }
    let template = r.template.as_deref().map(|t| parse_prefixed(t, 'h'));
    let template = template.transpose()?.map(ViewTemplateId);
    let detail = r
        .detail
        .map(|d| {
            if !d.angle.is_finite() {
                return Err(LoadError::NonFinite(r.id.clone()));
            }
            let shape = match d.shape.as_deref() {
                None => DetailShape::Circle,
                Some(k) => DetailShape::parse(k).ok_or_else(|| bad("shape"))?,
            };
            let parent = d
                .parent
                .map(|p| parse_prefixed(&p, 'w').map(ViewId))
                .transpose()?;
            let leader = 0.0..=drift_core::sheets::BUBBLE_LEADER_MAX;
            if d.bubble.is_some_and(|b| !leader.contains(&b)) {
                return Err(LoadError::InvalidField {
                    id: r.id.clone(),
                    field: "bubble",
                });
            }
            Ok(drift_core::Detail {
                parent: parent.filter(|p| *p != id),
                label: d.label,
                shape,
                angle: d.angle,
                bubble: d.bubble,
                set: crate::drafting::parse_mark_set(&r.id, d.set)?,
            })
        })
        .transpose()?;
    let view = View {
        name: r.name,
        scale: r.scale,
        center,
        size,
        dimensions: r.dimensions,
        notes: r.notes,
        construction: r.construction,
        crop_visible: r.crop,
        hidden_layers,
        layer_looks,
        hidden_things,
        thing_looks,
        fills: r.fills,
        texts: r.texts,
        opening_marks: r.opening_marks,
        detail,
        template,
    };
    Ok((id, view))
}

/// A placement's own crop and scale. It names the view it was made for: a build that passes it
/// over may since have put another in that place, which it isn't for.
#[derive(Debug, Serialize, Deserialize)]
struct FramingRecord {
    view: String,
    scale: f64,
    center: [f64; 2],
    size: [f64; 2],
    dimensions: bool,
    notes: bool,
}

/// A view placed on a sheet.
#[derive(Debug, Serialize, Deserialize)]
struct ViewportRecord {
    view: String,
    /// Its middle on the paper (mm).
    at: [f64; 2],
    #[serde(default, skip_serializing_if = "is_false")]
    title: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    border: bool,
    /// What the sheet's annotations name it by (`r5`), once one is tied to it (v45); every
    /// viewport placed since 51.2 has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    /// Its number on the sheet, kept (51.2). Absent: by its place among the sheet's views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    number: Option<String>,
    /// Its own crop and scale (an addition, #805). Absent: the view's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    framing: Option<FramingRecord>,
    /// How it prints, where that isn't as the sheet (additions, #805): the colours it is in (a
    /// sheet's own keys), at half strength, and without paper of its own to cover what is
    /// under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colours: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    halftone: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    clear: bool,
    /// How far it is turned on the paper: 90, 180 or 270 degrees counter-clockwise (54.12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<f64>,
    /// How far its title is from its usual spot (paper mm). This and the four after it are an
    /// addition (#805): absent, the title is as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title_offset: Option<[f64; 2]>,
    /// The title's own text, in place of the view's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title_text: String,
    /// The length of its rule (paper mm); absent fits the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title_rule: Option<f64>,
    /// With a scale bar.
    #[serde(default, skip_serializing_if = "is_false")]
    title_bar: bool,
    /// Naming the sheets that refer to the view.
    #[serde(default, skip_serializing_if = "is_false")]
    title_references: bool,
}

/// How a viewport's title is set up. An offset or a length no title can have is refused.
fn parse_caption(sheet: &str, p: &ViewportRecord) -> Result<drift_core::Caption, LoadError> {
    let invalid = |field| LoadError::InvalidField {
        id: sheet.to_owned(),
        field,
    };
    let offset = DVec2::from_array(p.title_offset.unwrap_or_default());
    if !(offset.is_finite() && offset.abs().max_element() <= drift_core::PAPER_REACH) {
        return Err(invalid("title_offset"));
    }
    let fits = |r: &f64| *r > 0.0 && *r <= drift_core::sheets::MOST_RULE;
    if !p.title_rule.iter().all(fits) {
        return Err(invalid("title_rule"));
    }
    Ok(drift_core::Caption {
        offset,
        text: p.title_text.clone(),
        rule: p.title_rule,
        bar: p.title_bar,
        references: p.title_references,
    })
}

/// A leader of a sheet note (v45): the leader as a model note's is written, and the
/// viewport its tip is seen through. Without `port`, its `to` is a paper point (`at`).
#[derive(Debug, Serialize, Deserialize)]
struct SheetLeaderRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<String>,
    leader: LeaderRecord,
    /// What it points at, as a thing (54.1): an opening, a wall, a block's copy or a fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host: Option<String>,
    /// Beside `host` when the leader points at a spot: that spot again. A build that doesn't
    /// know `host` carries both along when it points the leader elsewhere, and then they
    /// don't agree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_at: Option<[f64; 2]>,
    /// What that spot goes by: on a block's copy, the spot in the block's own coordinates;
    /// on a fill, the fill's seed when the leader was last put right. Where the copy or the
    /// fill has gone since, the leader follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_spot: Option<[f64; 2]>,
}

/// The leaders of a sheet's notes (by the note's id and their place) whose `host` isn't what
/// they point at any more: a build that doesn't know it pointed them at another spot.
pub(crate) fn moved_leaders(r: &SheetRecord) -> Vec<(SheetAnnotationId, usize)> {
    let mut out = Vec::new();
    for a in &r.annotations {
        let SheetAnnotationRecord::Note { id, leaders, .. } = a else {
            continue;
        };
        let Ok(note) = parse_prefixed(id, 'a').map(SheetAnnotationId) else {
            continue;
        };
        for (k, l) in leaders.iter().enumerate().filter(|(_, l)| l.host.is_some()) {
            let spot = match crate::drafting::parse_leader(id, &l.leader) {
                Ok(leader) => match leader.to {
                    Anchor::Free(p) => Some(p.to_array()),
                    _ => continue,
                },
                Err(_) => None,
            };
            if l.port.is_none() || spot != l.host_at {
                out.push((note, k));
            }
        }
    }
    out
}

/// What a sheet dimension measures (v45): a dimension's `type` and the entities it is on,
/// as a constraint names them, without a value.
#[derive(Debug, Serialize, Deserialize)]
struct MeasureRecord {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    a: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    b: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<String>,
    /// As a dimension of the model's has it (54.17).
    #[serde(default, skip_serializing_if = "is_false")]
    by_points: bool,
}

/// The kinds of dimension a sheet dimension can be.
const MEASURES: [&str; 9] = [
    "distance",
    "horizontal_distance",
    "vertical_distance",
    "point_line_distance",
    "radius",
    "diameter",
    "radial_gap",
    "angle",
    crate::point_angles::KIND,
];

/// An annotation placed on a sheet (v45): a note (text at a paper point, with leaders), a
/// dimension of model geometry through one of the sheet's viewports, (v52) linework drawn on
/// the paper, or (v53) a filled area of it, a symbol or a table on it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SheetAnnotationRecord {
    Note {
        id: String,
        text: String,
        /// The text's middle on the paper (mm).
        at: [f64; 2],
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        leaders: Vec<SheetLeaderRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wrap: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        mask: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        bold: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        italic: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        #[serde(flatten)]
        more: crate::drafting::NoteMore,
        /// Its own settings over the drafting style.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<StyleRecord>,
        /// The view its `{view}` fields read (54.4); absent is the one its leader points into.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reads: Option<ViewRefRecord>,
        /// The drawing's keynote it writes (54.10).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keynote: Option<String>,
    },
    Dimension {
        id: String,
        /// The viewport it measures through.
        port: String,
        measure: MeasureRecord,
        /// The label's offset from the dimension's anchor (paper mm); absent while it sits
        /// where a new dimension's does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<[f64; 2]>,
        /// A linear one's label dragged off its line (#780): paper mm from the middle of
        /// its dimension line, along it and across it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label_at: Option<[f64; 2]>,
        /// `false` when a label off its line has no leader back to it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label_leader: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suffix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tol: Option<ToleranceRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        below: Option<String>,
        /// Over the dimension line (54.8).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        above: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<StyleRecord>,
    },
    /// Linework on the paper (v52), all in paper mm: a polyline (`points`, and `closed`), a
    /// circle (`center` and `radius`) or an arc (those, and `from` and `to`: its angles in
    /// radians, anticlockwise).
    Line {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center: Option<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<f64>,
        /// Its weight on paper (mm), as a layer's is written.
        weight: f64,
        /// Left out while continuous.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
        /// Left out while it is the ink's own colour.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// The heads at its first and last end, as a leader's `end`; left out for none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<String>,
    },
    /// A filled area of the paper (v53), in paper mm: a closed polyline (`points`) or a
    /// circle (`center` and `radius`), its `fill`, and the pen of its edge if it is drawn.
    Region {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center: Option<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
        /// `solid`, `paper` (hiding what is under it) or `hatch`, as a wall's poché is
        /// written.
        fill: PocheRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outline: Option<PenRecord>,
    },
    /// A symbol on the paper (v53). `kind` says which, and which of the others it has:
    /// `north_arrow` its `size`, `scale_bar` the `port` whose scale it reads and its
    /// `length`, `break_line` its `length`, `block` the `block` drawn and its `scale` (paper
    /// mm to a mm of the block).
    Symbol {
        id: String,
        kind: String,
        at: [f64; 2],
        /// Degrees anticlockwise.
        #[serde(default, skip_serializing_if = "is_zero")]
        angle: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<f64>,
    },
    /// A table on the paper (v53), its top left at `at`. `source` says what fills it (rows
    /// the drawing gives aren't written); `rows` are the typed ones.
    Table {
        id: String,
        at: [f64; 2],
        source: String,
        columns: Vec<ColumnRecord>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<Vec<String>>,
        /// Whether the headings are drawn; written only when not.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        header: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
        /// Its text's height (paper mm); left out while it is the drafting style's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        /// An opening schedule's (additions, #805): which it lists (`doors`, `windows`; left
        /// out for all, and one this build doesn't know lists all), and whether each has a
        /// row of its own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        each: bool,
        /// Which keynotes a list of them has (54.10): those `sheets` use, or `all`; left out for
        /// those its own sheet does, as is one this build doesn't know.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shows: Option<String>,
        /// A legend's own order, and the rows it leaves out (54.11).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        legend: Option<crate::legends::LegendSetRecord>,
    },
    /// A revision cloud (v53): its corners (model mm seen through viewport `port`, or paper mm
    /// without one), the drawing's revision it is for, the middle of its tag (paper mm from
    /// its first corner as that lies on the paper), and how long its scallops are (paper mm).
    Cloud {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<String>,
        points: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issue: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<[f64; 2]>,
        arc: f64,
    },
}

/// A table's column (v53): its source's name for it (none in a typed table), its own heading,
/// and its width (paper mm).
#[derive(Debug, Serialize, Deserialize)]
struct ColumnRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    width: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The pen a region's edge is drawn in, as a line's is written.
#[derive(Debug, Serialize, Deserialize)]
struct PenRecord {
    weight: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

fn pen_record(pen: &PaperPen) -> PenRecord {
    PenRecord {
        weight: pen.weight.mm(),
        linetype: (pen.line_type != LineType::Continuous).then(|| pen.line_type.name().to_owned()),
        color: pen.color.map(Rgb::hex),
    }
}

/// The pen of `id`'s line or edge.
fn parse_pen(id: &str, r: PenRecord) -> Result<PaperPen, LoadError> {
    let bad = |field| LoadError::InvalidField {
        id: id.to_owned(),
        field,
    };
    if !(r.weight.is_finite() && r.weight >= 0.0) {
        return Err(bad("weight"));
    }
    Ok(PaperPen {
        weight: LineWeight::nearest_cad(r.weight),
        line_type: match r.linetype.as_deref() {
            None => LineType::Continuous,
            Some(t) => LineType::from_name(t)
                .filter(|t| *t != LineType::None)
                .ok_or_else(|| bad("linetype"))?,
        },
        color: r
            .color
            .map(|c| Rgb::parse(&c).ok_or_else(|| bad("color")))
            .transpose()?,
    })
}

/// The fill of region `id`. A poché can't be paper, takes any weight and names itself in its
/// errors; a hatch on paper has one size, so any `model` is passed over.
fn parse_region_fill(id: &str, mut r: PocheRecord) -> Result<FillStyle, LoadError> {
    let bad = |field| LoadError::InvalidField {
        id: id.to_owned(),
        field,
    };
    if r.weight.is_some_and(|w| !(w.is_finite() && w >= 0.0)) {
        return Err(bad("weight"));
    }
    let paper = match r.kind.as_str() {
        "paper" => true,
        "solid" | "hatch" => false,
        _ => return Err(bad("fill")),
    };
    if paper {
        "solid".clone_into(&mut r.kind);
    }
    let mut fill = crate::walls::parse_poche(id, r)?;
    if paper {
        fill.kind = FillKind::Paper;
    }
    if let FillKind::Hatch(h) = &mut fill.kind {
        if !(h.scale.is_finite() && h.scale > 0.0) {
            return Err(bad("scale"));
        }
        h.model = false;
    }
    Ok(fill)
}

fn sheet_annotation_record(
    doc: Option<&drift_core::Document>,
    id: SheetAnnotationId,
    a: &SheetAnnotation,
) -> SheetAnnotationRecord {
    let look = |look: &StyleOverride| {
        (!look.is_empty()).then(|| crate::drafting::look_record(String::new(), look))
    };
    match a {
        SheetAnnotation::Note {
            text,
            at,
            leaders,
            style,
            look: own,
            reads,
            keynote,
        } => SheetAnnotationRecord::Note {
            id: id.to_string(),
            text: text.clone(),
            at: at.to_array(),
            leaders: leaders
                .iter()
                .map(|l| SheetLeaderRecord {
                    port: l.port.map(|p| p.to_string()),
                    leader: crate::drafting::leader_record(&l.leader),
                    host: l.host.map(|h| h.to_string()),
                    host_at: match l.leader.to {
                        Anchor::Free(p) if l.host.is_some() => Some(p.to_array()),
                        _ => None,
                    },
                    host_spot: l.spot.filter(|_| l.host.is_some()).map(|p| p.to_array()),
                })
                .collect(),
            align: (style.align != TextAlign::Left).then(|| style.align.name().to_owned()),
            wrap: style.wrap,
            frame: (style.frame != NoteFrame::None).then(|| style.frame.key().to_owned()),
            mask: style.mask,
            bold: style.bold,
            italic: style.italic,
            height: style.height,
            more: crate::drafting::note_more(style, text),
            style: look(own),
            reads: reads.map(|r| ViewRefRecord {
                view: r.view.to_string(),
                port: r.port.map(|p| p.to_string()),
            }),
            keynote: keynote.map(|k| k.to_string()),
        },
        SheetAnnotation::Dimension {
            port,
            measure,
            label,
            spot,
            note,
            look: own,
        } => {
            let r = crate::constraint_record(drift_core::ConstraintId(1), measure, None, false);
            let some = |s: &String| (!s.is_empty()).then(|| s.clone());
            SheetAnnotationRecord::Dimension {
                id: id.to_string(),
                port: port.to_string(),
                measure: MeasureRecord {
                    kind: r.kind,
                    a: r.a,
                    b: r.b,
                    line: r.line,
                    point: r.point,
                    curve: r.curve,
                    by_points: false,
                },
                label: label.map(|l| l.to_array()),
                label_at: spot.map(|s| s.at.to_array()),
                label_leader: spot.and_then(|s| (!s.leader).then_some(false)),
                prefix: some(&note.prefix),
                suffix: some(&note.suffix),
                tol: crate::drafting::tolerance_record(&note.tolerance),
                below: some(&note.below),
                above: some(&note.above),
                text: some(&note.text),
                style: look(own),
            }
        }
        SheetAnnotation::Line { shape, pen, ends } => {
            let (points, closed, center, radius, from, to) = match shape {
                PaperShape::Polyline { points, closed } => (
                    points.iter().map(|p| p.to_array()).collect(),
                    *closed,
                    None,
                    None,
                    None,
                    None,
                ),
                PaperShape::Circle { center, radius } => (
                    Vec::new(),
                    false,
                    Some(center.to_array()),
                    Some(*radius),
                    None,
                    None,
                ),
                PaperShape::Arc {
                    center,
                    radius,
                    from,
                    to,
                } => (
                    Vec::new(),
                    false,
                    Some(center.to_array()),
                    Some(*radius),
                    Some(*from),
                    Some(*to),
                ),
            };
            let head = |e: LeaderEnd| (e != LeaderEnd::None).then(|| e.key().to_owned());
            let pen = pen_record(pen);
            SheetAnnotationRecord::Line {
                id: id.to_string(),
                points,
                closed,
                center,
                radius,
                from,
                to,
                weight: pen.weight,
                linetype: pen.linetype,
                color: pen.color,
                start: head(ends[0]),
                end: head(ends[1]),
            }
        }
        SheetAnnotation::Region {
            shape,
            fill,
            outline,
        } => {
            let (points, center, radius) = match shape {
                PaperShape::Polyline { points, .. } => {
                    (points.iter().map(|p| p.to_array()).collect(), None, None)
                }
                // (An arc shuts nothing in, so a region is never one.)
                PaperShape::Circle { center, radius } | PaperShape::Arc { center, radius, .. } => {
                    (Vec::new(), Some(center.to_array()), Some(*radius))
                }
            };
            let mut record = crate::walls::poche_record(fill);
            if fill.kind == FillKind::Paper {
                "paper".clone_into(&mut record.kind);
            }
            SheetAnnotationRecord::Region {
                id: id.to_string(),
                points,
                center,
                radius,
                fill: record,
                outline: outline.as_ref().map(pen_record),
            }
        }
        SheetAnnotation::Symbol { what, at, angle } => {
            let (mut size, mut port, mut length, mut block, mut scale) =
                (None, None, None, None, None);
            let kind = match *what {
                PaperSymbol::NorthArrow { size: s } => {
                    size = Some(s);
                    "north_arrow"
                }
                PaperSymbol::ScaleBar { port: p, length: l } => {
                    port = Some(p.to_string());
                    length = Some(l);
                    "scale_bar"
                }
                PaperSymbol::BreakLine { length: l } => {
                    length = Some(l);
                    "break_line"
                }
                PaperSymbol::Block { block: b, scale: s } => {
                    block = Some(b.to_string());
                    scale = Some(s);
                    "block"
                }
            };
            SheetAnnotationRecord::Symbol {
                id: id.to_string(),
                kind: kind.into(),
                at: at.to_array(),
                angle: *angle,
                size,
                port,
                length,
                block,
                scale,
            }
        }
        SheetAnnotation::Table(t) => SheetAnnotationRecord::Table {
            id: id.to_string(),
            at: t.at.to_array(),
            source: t.source.key().into(),
            columns: t
                .columns
                .iter()
                .map(|c| ColumnRecord {
                    key: c.key.clone(),
                    title: c.title.clone(),
                    width: c.width,
                })
                .collect(),
            rows: t.rows.clone(),
            header: t.header,
            title: t.title.clone(),
            height: t.text_height,
            only: (t.openings != OpeningsShown::All).then(|| t.openings.key().into()),
            each: t.each,
            shows: (t.shows != Shows::Sheet).then(|| t.shows.key().into()),
            legend: crate::legends::set_record(doc, &t.legend),
        },
        SheetAnnotation::Cloud(c) => SheetAnnotationRecord::Cloud {
            id: id.to_string(),
            port: c.port.map(|p| p.to_string()),
            points: c.ring.iter().map(|p| p.to_array()).collect(),
            issue: c.issue.map(|i| i.to_string()),
            tag: c.tag.map(|t| t.to_array()),
            arc: c.arc,
        },
    }
}

fn parse_sheet_annotation(
    r: SheetAnnotationRecord,
) -> Result<(SheetAnnotationId, SheetAnnotation), LoadError> {
    let missing = |id: &str, field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let finite = |id: &str, v: [f64; 2]| {
        let p = DVec2::from_array(v);
        p.is_finite()
            .then_some(p)
            .ok_or_else(|| LoadError::NonFinite(id.to_owned()))
    };
    let port = |p: &str| parse_prefixed(p, 'r').map(PortId);
    let look = |id: &str, style: Option<StyleRecord>| match style {
        Some(s) => crate::drafting::parse_look(id, s),
        None => Ok(StyleOverride::default()),
    };
    let (id_text, a) = match r {
        SheetAnnotationRecord::Note {
            id,
            text,
            at,
            leaders,
            align,
            wrap,
            frame,
            mask,
            bold,
            italic,
            height,
            more,
            style,
            reads,
            keynote,
        } => {
            let reads = match reads {
                Some(r) => Some(drift_core::ViewRef {
                    view: ViewId(parse_prefixed(&r.view, 'w')?),
                    port: crate::drafting::parse_port(r.port.as_deref())?,
                }),
                None => None,
            };
            let leaders = leaders
                .iter()
                .map(|l| {
                    Ok(SheetLeader {
                        leader: crate::drafting::parse_leader(&id, &l.leader)?,
                        port: l.port.as_deref().map(port).transpose()?,
                        // (One of a kind this build lacks is kept in the file as it is.)
                        host: l.host.as_deref().and_then(drift_core::TagHost::parse),
                        spot: l.host_spot.map(|p| finite(&id, p)).transpose()?,
                    })
                })
                .collect::<Result<Vec<_>, LoadError>>()?;
            let note_style = NoteStyle {
                mask,
                bold,
                italic,
                ..crate::drafting::parse_note_style(
                    &id,
                    align.as_deref(),
                    wrap,
                    frame.as_deref(),
                    height,
                )?
            };
            let note_style = crate::drafting::with_more(&id, note_style, more, &text)?;
            let a = SheetAnnotation::Note {
                text,
                at: finite(&id, at)?,
                leaders,
                style: note_style,
                look: look(&id, style)?,
                reads,
                keynote: keynote
                    .map(|k| parse_prefixed(&k, 'h').map(drift_core::KeynoteId))
                    .transpose()?,
            };
            (id, a)
        }
        SheetAnnotationRecord::Dimension {
            id,
            port: p,
            measure,
            label,
            label_at,
            label_leader,
            prefix,
            suffix,
            tol,
            below,
            above,
            text,
            style,
        } => {
            if !MEASURES.contains(&measure.kind.as_str()) {
                return Err(missing(&id, "measure"));
            }
            // Parsed as a dimension with a placeholder value (it has none of its own).
            let angle = ["angle", crate::point_angles::KIND].contains(&measure.kind.as_str());
            let rec = crate::ConstraintRecord {
                kind: measure.kind,
                id: "c1".to_owned(),
                a: measure.a,
                b: measure.b,
                line: measure.line,
                point: measure.point,
                curve: measure.curve,
                value: (!angle).then_some(1.0),
                degrees: angle.then_some(1.0),
                ..Default::default()
            };
            let (_, c, ..): (_, Constraint, _, _) =
                crate::parse_constraint(rec).map_err(|e| match e {
                    // (Named by the annotation, not the placeholder.)
                    LoadError::MissingField { field, .. } => missing(&id, field),
                    e => e,
                })?;
            let a = SheetAnnotation::Dimension {
                port: port(&p)?,
                measure: c,
                label: label.map(|l| finite(&id, l)).transpose()?,
                // A spot that isn't a number is read as none: the label goes on its line.
                spot: label_at
                    .map(DVec2::from)
                    .filter(|a| a.is_finite())
                    .map(|at| drift_core::LabelSpot {
                        at,
                        leader: label_leader.unwrap_or(true),
                    }),
                note: crate::drafting::dim_note(prefix, suffix, tol, above, below, text)
                    .unwrap_or_default(),
                look: look(&id, style)?,
            };
            (id, a)
        }
        SheetAnnotationRecord::Line {
            id,
            points,
            closed,
            center,
            radius,
            from,
            to,
            weight,
            linetype,
            color,
            start,
            end,
        } => {
            let bad = |field| LoadError::InvalidField {
                id: id.clone(),
                field,
            };
            // One shape, said one way: a file that mixes them is refused, not guessed at.
            let shape = match (points.is_empty(), center, radius, from, to) {
                (false, None, None, None, None) => PaperShape::Polyline {
                    points: points
                        .into_iter()
                        .map(|p| finite(&id, p))
                        .collect::<Result<_, _>>()?,
                    closed,
                },
                (true, Some(c), Some(radius), None, None) if !closed => PaperShape::Circle {
                    center: finite(&id, c)?,
                    radius,
                },
                (true, Some(c), Some(radius), Some(from), Some(to)) if !closed => PaperShape::Arc {
                    center: finite(&id, c)?,
                    radius,
                    from,
                    to,
                },
                (true, None, None, None, None) => return Err(missing(&id, "points")),
                (true, None, ..) => return Err(missing(&id, "center")),
                (true, _, None, ..) => return Err(missing(&id, "radius")),
                (true, _, _, None, Some(_)) => return Err(missing(&id, "from")),
                (true, _, _, Some(_), None) => return Err(missing(&id, "to")),
                (true, ..) => return Err(bad("closed")),
                (false, ..) => return Err(bad("points")),
            };
            let pen = PenRecord {
                weight,
                linetype,
                color,
            };
            let head = |e: Option<String>, field| match e {
                None => Ok(LeaderEnd::None),
                Some(e) => LeaderEnd::parse(&e).ok_or_else(|| bad(field)),
            };
            let a = SheetAnnotation::Line {
                pen: parse_pen(&id, pen)?,
                // (Heads are read whatever the shape, so a bad one is refused; a shape
                // with no ends keeps none.)
                ends: {
                    let ends = [head(start, "start")?, head(end, "end")?];
                    if shape.is_open() {
                        ends
                    } else {
                        [LeaderEnd::None; 2]
                    }
                },
                shape,
            };
            (id, a)
        }
        SheetAnnotationRecord::Region {
            id,
            points,
            center,
            radius,
            fill,
            outline,
        } => {
            let bad = |field| LoadError::InvalidField {
                id: id.clone(),
                field,
            };
            let shape = match (points.is_empty(), center, radius) {
                (false, None, None) => PaperShape::Polyline {
                    points: points
                        .into_iter()
                        .map(|p| finite(&id, p))
                        .collect::<Result<_, _>>()?,
                    closed: true,
                },
                (true, Some(c), Some(radius)) => PaperShape::Circle {
                    center: finite(&id, c)?,
                    radius,
                },
                (false, ..) => return Err(bad("points")),
                (true, None, None) => return Err(missing(&id, "points")),
                (true, None, _) => return Err(missing(&id, "center")),
                (true, _, None) => return Err(missing(&id, "radius")),
            };
            if !shape.has_area() {
                return Err(bad("points"));
            }
            let a = SheetAnnotation::Region {
                shape,
                fill: parse_region_fill(&id, fill)?,
                outline: outline.map(|pen| parse_pen(&id, pen)).transpose()?,
            };
            (id, a)
        }
        SheetAnnotationRecord::Symbol {
            id,
            kind,
            at,
            angle,
            size,
            port: p,
            length,
            block,
            scale,
        } => {
            let bad = |field| LoadError::InvalidField {
                id: id.clone(),
                field,
            };
            // What each kind has, all of it and nothing of another's.
            let has: &[&str] = match kind.as_str() {
                "north_arrow" => &["size"],
                "scale_bar" => &["port", "length"],
                "break_line" => &["length"],
                "block" => &["block", "scale"],
                _ => return Err(bad("kind")),
            };
            for (field, there) in [
                ("size", size.is_some()),
                ("port", p.is_some()),
                ("length", length.is_some()),
                ("block", block.is_some()),
                ("scale", scale.is_some()),
            ] {
                match (has.contains(&field), there) {
                    (true, false) => return Err(missing(&id, field)),
                    (false, true) => return Err(bad(field)),
                    _ => {}
                }
            }
            let what = match (size, &p, length, &block, scale) {
                (Some(size), ..) => PaperSymbol::NorthArrow { size },
                (_, Some(p), Some(length), ..) => PaperSymbol::ScaleBar {
                    port: port(p)?,
                    length,
                },
                (_, _, Some(length), ..) => PaperSymbol::BreakLine { length },
                (_, _, _, Some(b), Some(scale)) => PaperSymbol::Block {
                    block: BlockId(parse_prefixed(b, 'b')?),
                    scale,
                },
                _ => return Err(bad("kind")),
            };
            let a = SheetAnnotation::Symbol {
                what,
                at: finite(&id, at)?,
                angle,
            };
            (id, a)
        }
        SheetAnnotationRecord::Table {
            id,
            at,
            source,
            columns,
            rows,
            header,
            title,
            height,
            only,
            each,
            shows,
            legend,
        } => {
            let bad = |field| LoadError::InvalidField {
                id: id.clone(),
                field,
            };
            let t = PaperTable {
                at: finite(&id, at)?,
                source: TableSource::parse(&source).ok_or_else(|| bad("source"))?,
                columns: columns
                    .into_iter()
                    .map(|c| TableColumn {
                        key: c.key,
                        title: c.title,
                        width: c.width,
                    })
                    .collect(),
                rows,
                header,
                title,
                text_height: height,
                openings: only
                    .as_deref()
                    .and_then(OpeningsShown::parse)
                    .unwrap_or_default(),
                each,
                shows: shows.as_deref().and_then(Shows::parse).unwrap_or_default(),
                legend: legend
                    .map(|l| crate::legends::parse_set(&l))
                    .unwrap_or_default(),
            };
            if let Some(field) = t.fault() {
                return Err(bad(field));
            }
            (id, SheetAnnotation::Table(t))
        }
        SheetAnnotationRecord::Cloud {
            id,
            port,
            points,
            issue,
            tag,
            arc,
        } => {
            let port = port.map(|p| parse_prefixed(&p, 'r').map(PortId));
            let issue = issue.map(|i| parse_prefixed(&i, 'j').map(IssueId));
            let c = RevisionCloud {
                ring: points.into_iter().map(DVec2::from_array).collect(),
                port: port.transpose()?,
                issue: issue.transpose()?,
                tag: tag.map(DVec2::from_array),
                arc,
            };
            if let Some(field) = c.fault() {
                return Err(LoadError::InvalidField { id, field });
            }
            (id, SheetAnnotation::Cloud(c))
        }
    };
    if !a.is_valid() {
        return Err(LoadError::NonFinite(id_text));
    }
    Ok((SheetAnnotationId(parse_prefixed(&id_text, 'a')?), a))
}

/// A view of the sketch on a sheet, as written from v18 to v25 (read only: each becomes a
/// model view and a viewport).
#[derive(Debug, Serialize, Deserialize)]
struct OldViewRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    scale: f64,
    center: [f64; 2],
    /// Its middle and size on the paper (mm); left out while it fills the drawing area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<[f64; 2]>,
    /// Written only when hidden in the view.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    dimensions: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    notes: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    title: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    border: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SheetRecord {
    pub(crate) id: String,
    name: String,
    /// A standard size (`A3`, `ANSI-B`…), or `custom` with `size`.
    paper: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    portrait: bool,
    /// Whether tables list it (v53); written only when they don't.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    listed: bool,
    /// Whether it is exported with the set (an addition, #805); written only when it isn't.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    exported: bool,
    /// Before v18 a sheet had one view, written as these four fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    center: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dimensions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<bool>,
    /// From v18 to v25, the sheet's own views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    views: Option<Vec<OldViewRecord>>,
    /// The views placed on it (v27).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    viewports: Vec<ViewportRecord>,
    title_block: String,
    /// A title block template drawn instead of `title_block` (#445), while `title_block` is
    /// its fallback (`none` with a border, `blank` without).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<crate::title_blocks::TemplateRecord>,
    #[serde(default)]
    fields: FieldsRecord,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    revisions: Vec<RevisionRecord>,
    /// `greyscale` or `mono` (black & white); left out for colour (and before v25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colours: Option<String>,
    /// The notes, leaders and dimensions placed on the sheet (v45).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<SheetAnnotationRecord>,
    /// The order they are drawn in, the undermost first, once one has been arranged (v53).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<String>,
    /// What is locked on the sheet, and what is grouped there: its viewports (`r5`) and
    /// annotations (`a7`) by id (additions, #805).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    locked: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Vec<String>>,
    /// Its group among the sheets and its own values of the drawing's fields (54.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<SetRecord>,
}

impl SheetRecord {
    /// What its dimensions measure of angles about a point, as `arms` names it. One that can't be
    /// named is left out.
    pub(crate) fn name_angles(&mut self, arms: &mut crate::point_angles::Arms) {
        self.annotations.retain_mut(|a| match a {
            SheetAnnotationRecord::Dimension { measure: m, .. } => {
                arms.name(crate::point_angles::Names {
                    kind: &mut m.kind,
                    point: &mut m.point,
                    a: &mut m.a,
                    b: &mut m.b,
                    by_points: &mut m.by_points,
                })
            }
            _ => true,
        });
    }
}

fn item_key(item: &SheetItem) -> String {
    match item {
        SheetItem::View(p) => p.to_string(),
        SheetItem::Annotation(a) => a.to_string(),
    }
}

/// The things `keys` name. (One that names nothing a sheet has is passed over: it is only how
/// they are picked, and never a reason to refuse a drawing.)
fn parse_items(keys: &[String]) -> std::collections::BTreeSet<SheetItem> {
    let item = |k: &String| {
        let view = parse_prefixed(k, 'r').map(|p| SheetItem::View(PortId(p)));
        view.or_else(|_| {
            parse_prefixed(k, 'a').map(|a| SheetItem::Annotation(SheetAnnotationId(a)))
        })
        .ok()
    };
    keys.iter().filter_map(item).collect()
}

/// `doc`: the drawing it is written of; none for a sheet as it was read.
pub(crate) fn sheet_record(
    doc: Option<&drift_core::Document>,
    id: SheetId,
    s: &Sheet,
) -> SheetRecord {
    let f = &s.fields;
    SheetRecord {
        id: id.to_string(),
        name: s.name.clone(),
        paper: s.paper.key(),
        size: match s.paper {
            PaperSize::Custom(w, h) => Some([w, h]),
            _ => None,
        },
        portrait: s.portrait,
        listed: s.listed,
        exported: s.exported,
        scale: None,
        center: None,
        dimensions: None,
        notes: None,
        views: None,
        viewports: s
            .viewports
            .iter()
            .map(|p| ViewportRecord {
                view: p.view.to_string(),
                at: p.at.to_array(),
                title: p.title,
                border: p.border,
                id: p.id.map(|id| id.to_string()),
                number: p.number.clone(),
                framing: p.framing.map(|f| FramingRecord {
                    view: p.view.to_string(),
                    scale: f.scale,
                    center: f.center.to_array(),
                    size: f.size.to_array(),
                    dimensions: f.dimensions,
                    notes: f.notes,
                }),
                colours: p.colours.map(|c| c.key().into()),
                halftone: p.halftone,
                clear: p.clear,
                turn: (p.turn != QuarterTurn::None).then(|| p.turn.degrees()),
                title_offset: (p.caption.offset != DVec2::ZERO)
                    .then(|| p.caption.offset.to_array()),
                title_text: p.caption.text.clone(),
                title_rule: p.caption.rule,
                title_bar: p.caption.bar,
                title_references: p.caption.references,
            })
            .collect(),
        title_block: s.title_block.key().into(),
        template: s.template().map(crate::title_blocks::template_record),
        fields: FieldsRecord {
            title: f.title.clone(),
            number: f.number.clone(),
            author: f.author.clone(),
            checked: f.checked.clone(),
            date: f.date.clone(),
            company: f.company.clone(),
            material: f.material.clone(),
            status: f.status.clone(),
        },
        revisions: s
            .revisions
            .iter()
            .map(|r| RevisionRecord {
                rev: r.rev.clone(),
                date: r.date.clone(),
                description: r.description.clone(),
                by: r.by.clone(),
                issue: r.issue.map(|i| i.to_string()),
            })
            .collect(),
        colours: (s.colours != SheetColours::Colour).then(|| s.colours.key().into()),
        annotations: s
            .annotations
            .iter()
            .map(|(id, a)| sheet_annotation_record(doc, *id, a))
            .collect(),
        order: s.order.iter().map(ToString::to_string).collect(),
        locked: s.locked.iter().map(item_key).collect(),
        groups: s
            .groups
            .iter()
            .map(|g| g.iter().map(item_key).collect())
            .collect(),
        set: (!s.set_group.is_empty() || !s.custom.is_empty() || s.master.is_some()).then(|| {
            SetRecord {
                sheet: [f.number.clone(), s.name.clone()],
                group: s.set_group.clone(),
                custom: s.custom.clone(),
                master: s.master.map(|m| m.to_string()),
            }
        }),
    }
}

/// A view a sheet held itself before v27, to be made a model view when the file is read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OldView {
    pub name: String,
    pub scale: f64,
    pub center: DVec2,
    /// `None` filled the sheet's drawing area.
    pub frame: Option<ViewFrame>,
    pub dimensions: bool,
    pub notes: bool,
    pub title: bool,
    pub border: bool,
}

impl OldView {
    /// The model view and the viewport it becomes on `sheet`: the same crop of the model at
    /// the same place on the paper, so the sheet prints as it did. A view that filled the
    /// drawing area is cropped to it.
    pub(crate) fn upgrade(&self, sheet: &Sheet, name: String) -> (View, Viewport) {
        let frame = self.frame.unwrap_or_else(|| {
            let area = drift_draft::sheet::drawing_area(sheet);
            ViewFrame {
                at: area.center(),
                size: area.size(),
            }
        });
        let half = frame.size * self.scale * 0.5;
        let mut view = View::new(
            name,
            Bounds {
                min: self.center - half,
                max: self.center + half,
            },
            self.scale,
        );
        view.dimensions = self.dimensions;
        view.notes = self.notes;
        let port = Viewport {
            // Set when the view is added to the document.
            view: ViewId(0),
            at: frame.at,
            title: self.title,
            border: self.border,
            id: None,
            number: None,
            caption: Default::default(),
            framing: None,
            colours: None,
            halftone: false,
            clear: false,
            turn: QuarterTurn::None,
        };
        (view, port)
    }
}

/// A sheet, and (from a file before v27) the views it held itself, to be made model views.
pub(crate) fn parse_sheet(r: SheetRecord) -> Result<(SheetId, Sheet, Vec<OldView>), LoadError> {
    let bad = |field| LoadError::MissingField {
        id: r.id.clone(),
        field,
    };
    let paper = match (r.paper.as_str(), r.size) {
        ("custom", Some([w, h])) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
            PaperSize::Custom(w, h)
        }
        (key, _) => PaperSize::parse(key).ok_or_else(|| bad("paper"))?,
    };
    let view = |scale: f64, center: [f64; 2]| -> Result<OldView, LoadError> {
        if !(scale.is_finite() && scale > 0.0) {
            return Err(bad("scale"));
        }
        let center = DVec2::from_array(center);
        if !center.is_finite() {
            return Err(LoadError::NonFinite(r.id.clone()));
        }
        Ok(OldView {
            name: String::new(),
            scale,
            center,
            frame: None,
            dimensions: true,
            notes: true,
            title: false,
            border: false,
        })
    };
    let viewports = r
        .viewports
        .iter()
        .map(|p| {
            let at = DVec2::from_array(p.at);
            if !at.is_finite() {
                return Err(LoadError::NonFinite(r.id.clone()));
            }
            let framing = match &p.framing {
                Some(f) => {
                    let framing = drift_core::Framing {
                        scale: f.scale,
                        center: DVec2::from_array(f.center),
                        size: DVec2::from_array(f.size),
                        dimensions: f.dimensions,
                        notes: f.notes,
                    };
                    if !framing.holds() {
                        return Err(bad("framing"));
                    }
                    (f.view == p.view).then_some(framing)
                }
                None => None,
            };
            Ok(Viewport {
                view: ViewId(parse_prefixed(&p.view, 'w')?),
                at,
                title: p.title,
                border: p.border,
                id: match &p.id {
                    Some(id) => Some(PortId(parse_prefixed(id, 'r')?)),
                    None => None,
                },
                // (One that is blank, or that an older Drift left on two views, is let go
                // when the sheet is settled: that view is numbered by its place again.)
                number: p.number.clone(),
                caption: parse_caption(&r.id, p)?,
                framing,
                colours: match &p.colours {
                    Some(key) => Some(SheetColours::parse(key).ok_or_else(|| bad("colours"))?),
                    None => None,
                },
                halftone: p.halftone,
                clear: p.clear,
                turn: match p.turn {
                    Some(t) => QuarterTurn::from_degrees(t).ok_or_else(|| bad("turn"))?,
                    None => QuarterTurn::None,
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut annotations = std::collections::BTreeMap::new();
    for a in r.annotations {
        let (id, a) = parse_sheet_annotation(a)?;
        if annotations.insert(id, a).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
    }
    let old_views = match &r.views {
        Some(records) => records
            .iter()
            .map(|v| {
                let mut out = view(v.scale, v.center)?;
                out.name = v.name.clone();
                out.frame = match (v.at, v.size) {
                    (Some(at), Some(size)) => {
                        let (at, size) = (DVec2::from_array(at), DVec2::from_array(size));
                        if !at.is_finite() || !size.is_finite() || size.min_element() <= 0.0 {
                            return Err(bad("view frame"));
                        }
                        Some(ViewFrame { at, size })
                    }
                    _ => None,
                };
                out.dimensions = v.dimensions;
                out.notes = v.notes;
                out.title = v.title;
                out.border = v.border;
                Ok(out)
            })
            .collect::<Result<Vec<_>, _>>()?,
        // v27 on: its views are the model's.
        None if r.scale.is_none() && r.center.is_none() => Vec::new(),
        // Before v18: the sheet's one view, filling it.
        None => {
            let mut out = view(
                r.scale.ok_or_else(|| bad("scale"))?,
                r.center.ok_or_else(|| bad("center"))?,
            )?;
            out.dimensions = r.dimensions.unwrap_or(true);
            out.notes = r.notes.unwrap_or(true);
            vec![out]
        }
    };
    let title_block = TitleBlock::parse(&r.title_block).ok_or_else(|| bad("title_block"))?;
    // A template whose fallback an older Drift changed is let go: that Drift chose another
    // title block.
    let template = match r.template {
        Some(t) => Some(crate::title_blocks::parse_template(t, &r.id)?)
            .filter(|t| t.fallback() == title_block)
            .map(std::sync::Arc::new),
        None => None,
    };
    let colours = match &r.colours {
        Some(key) => SheetColours::parse(key).ok_or_else(|| bad("colours"))?,
        None => SheetColours::Colour,
    };
    let f = r.fields;
    let master = r.set.as_ref().and_then(|s| s.master.as_deref());
    let master = master.map(|m| parse_prefixed(m, 'h')).transpose()?;
    let sheet = Sheet {
        master: master.map(SheetMasterId),
        name: r.name,
        paper,
        portrait: r.portrait,
        listed: r.listed,
        exported: r.exported,
        viewports,
        title_block,
        template,
        fields: TitleFields {
            title: f.title,
            number: f.number,
            author: f.author,
            checked: f.checked,
            date: f.date,
            company: f.company,
            material: f.material,
            status: f.status,
        },
        revisions: r
            .revisions
            .into_iter()
            .map(|r| {
                let issue = r.issue.map(|i| parse_prefixed(&i, 'j').map(IssueId));
                Ok(Revision {
                    rev: r.rev,
                    date: r.date,
                    description: r.description,
                    by: r.by,
                    issue: issue.transpose()?,
                })
            })
            .collect::<Result<_, LoadError>>()?,
        colours,
        annotations,
        // (One that isn't on the sheet, or is there twice, is let go when it is settled.)
        order: r
            .order
            .iter()
            .map(|id| Ok(SheetAnnotationId(parse_prefixed(id, 'a')?)))
            .collect::<Result<_, LoadError>>()?,
        locked: parse_items(&r.locked),
        groups: r.groups.iter().map(|g| parse_items(g)).collect(),
        set_group: r.set.as_ref().map(|s| s.group.clone()).unwrap_or_default(),
        custom: r.set.map(|s| s.custom).unwrap_or_default(),
    };
    Ok((SheetId(parse_prefixed(&r.id, 's')?), sheet, old_views))
}
