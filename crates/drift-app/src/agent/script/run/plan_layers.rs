//! `layers plan`: the layers of a floor plan, and which of them each thing goes on.

use drift_core::{LayerId, WallId};
use drift_edit::library::{Category, Entry};

use super::super::parse::{OpeningKind, What};
use super::*;
use crate::agent::library;

/// What is on a layer of its own in a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Wall,
    Door,
    Window,
    Plumbing,
    Casework,
    Appliance,
    Furniture,
    Lighting,
    RoomName,
    Text,
    Grid,
}

/// Each kind, its layer's plain name and its name after the AIA's CAD Layer Guidelines (as
/// the US National CAD Standard has them), and its line weight (mm): what is cut heavy, what
/// is seen light. In the order they are drawn, the first beneath (a sink is on its cabinet).
const LAYERS: [(Kind, &str, &str, f64); 10] = [
    (Kind::Wall, "Walls", "A-WALL", 0.5),
    (Kind::Door, "Doors", "A-DOOR", 0.25),
    (Kind::Window, "Windows", "A-GLAZ", 0.25),
    (Kind::Casework, "Fixtures", "A-FLOR-CASE", 0.18),
    (Kind::Appliance, "Fixtures", "A-FLOR-APPL", 0.18),
    (Kind::Plumbing, "Fixtures", "P-FIXT", 0.18),
    (Kind::Furniture, "Furniture", "A-FURN", 0.18),
    (Kind::Lighting, "Lighting", "E-LITE", 0.18),
    (Kind::RoomName, "Text", "A-FLOR-IDEN", 0.25),
    (Kind::Text, "Text", "A-ANNO-NOTE", 0.25),
];

/// The layer of grid lines and their labels, made only for a plan that has some.
const GRID: (Kind, &str, &str, f64) = (Kind::Grid, "Grid", "S-GRID", 0.18);

/// What a piece of the library is in a plan.
fn kind_of(e: &Entry) -> Kind {
    match (e.category, e.family) {
        (Category::Furniture, _) => Kind::Furniture,
        (Category::Lighting, _) => Kind::Lighting,
        (Category::Doors, _) => Kind::Door,
        (Category::Windows, _) => Kind::Window,
        (Category::Bath, _) | (_, "Utility Sink") => Kind::Plumbing,
        (Category::Kitchen, "Dishwasher" | "Range" | "Refrigerator") => Kind::Appliance,
        (Category::Kitchen, _) => Kind::Casework,
        (Category::Utility, _) => Kind::Appliance,
    }
}

/// A plan's layers, once `layers plan` has been said.
pub(super) struct PlanLayers {
    layers: Vec<(Kind, LayerId)>,
    /// Walls there on other layers, and those that went on one of those with them.
    others: Vec<WallId>,
    /// The layer that was current when it was first said, for what isn't sorted.
    base: LayerId,
    /// Named as the AIA's guidelines have them.
    aia: bool,
}

impl Runner<'_> {
    /// Make the plan's layers that aren't there, and sort what comes onto them.
    pub(super) fn plan_layers(&mut self, line: usize, aia: bool) -> R<()> {
        let mut layers = Vec::new();
        for row in LAYERS {
            self.plan_layer_made(line, aia, row, &mut layers)?;
        }
        let walls = layers.iter().find(|(k, _)| *k == Kind::Wall).map(|l| l.1);
        let others = self
            .doc()
            .walls()
            .filter(|(_, w)| Some(w.layer) != walls)
            .map(|(id, _)| id)
            .collect();
        let now = self.doc().current_layer();
        let base = self.plan.as_ref().map_or(now, |p| p.base);
        if base != now {
            self.exec("layers", json!({ "current": self.layer_arg(base) }))?;
        }
        self.plan = Some(PlanLayers {
            layers,
            others,
            base,
            aia,
        });
        self.layer_said = false;
        Ok(())
    }

    /// The plan's grid layer, for its first grid.
    pub(super) fn plan_grid(&mut self, line: usize) -> R<()> {
        let Some(plan) = &self.plan else {
            return Ok(());
        };
        if plan.layers.iter().any(|(k, _)| *k == Kind::Grid) {
            return Ok(());
        }
        let (aia, mut layers) = (plan.aia, plan.layers.clone());
        self.plan_layer_made(line, aia, GRID, &mut layers)?;
        if let Some(plan) = &mut self.plan {
            plan.layers = layers;
        }
        Ok(())
    }

    /// Find one of the plan's layers, or make it.
    fn plan_layer_made(
        &mut self,
        line: usize,
        aia: bool,
        (kind, plain, coded, weight): (Kind, &str, &str, f64),
        layers: &mut Vec<(Kind, LayerId)>,
    ) -> R<()> {
        let name = if aia { coded } else { plain };
        let there = |doc: &Document| {
            doc.layers()
                .find(|(_, l)| l.name.eq_ignore_ascii_case(name))
                .map(|(id, l)| (id, !l.visible, l.locked))
        };
        if let Some((id, hidden, locked)) = there(self.doc()) {
            // (One the drawing has is as the user has it.)
            let known = layers.iter().any(|(_, l)| *l == id);
            if !known && (hidden || locked) {
                let is = if hidden { "hidden" } else { "locked" };
                self.note(line, format!("the layer {name} is {is}, and stays so"));
            }
            layers.push((kind, id));
            return Ok(());
        }
        self.exec(
            "layers",
            json!({ "create": [{ "name": name, "weight_mm": weight }] }),
        )?;
        let (id, ..) = there(self.doc()).ok_or("the layer could not be made")?;
        layers.push((kind, id));
        Ok(())
    }

    /// The plan's layer a statement's things go on, where it has one for them.
    pub(super) fn plan_layer(&self, st: &Stmt) -> Option<LayerId> {
        let plan = self.plan.as_ref()?;
        let kind = match st {
            Stmt::Wall { .. } | Stmt::Room { walls: Some(_), .. } => Kind::Wall,
            Stmt::Opening { kind, .. } => match kind {
                OpeningKind::Door => Kind::Door,
                OpeningKind::Window => Kind::Window,
                // (A plain opening has nothing drawn in it.)
                OpeningKind::Opening => return None,
            },
            Stmt::Label { .. } => Kind::RoomName,
            Stmt::Grid { .. } => Kind::Grid,
            Stmt::Text { .. } => Kind::Text,
            Stmt::Place {
                what: What::Library(name),
                ..
            } => kind_of(library::find(name, self.doc().units().length.is_metric()).ok()?),
            _ => return None,
        };
        plan.layers.iter().find(|(k, _)| *k == kind).map(|l| l.1)
    }

    /// Why a statement's walls can't go on the plan's layer for them.
    pub(super) fn plan_refuses(&self, st: &Stmt, on: LayerId) -> R<()> {
        let layer = self.doc().layer(on).filter(|l| l.locked);
        match (st, layer) {
            (Stmt::Wall { .. } | Stmt::Room { .. }, Some(l)) => Err(format!(
                "the layer {0} is locked, so no wall can be made on it: unlock it (`layer {0}`), \
                 or say `on` another",
                l.name
            )),
            _ => Ok(()),
        }
    }

    /// A layer as a tool takes it: its id, unless another is called that.
    pub(super) fn layer_arg(&self, id: LayerId) -> String {
        let text = id.to_string();
        let doc = self.doc();
        let taken = |(other, l): (LayerId, &drift_core::Layer)| {
            other != id && l.name.eq_ignore_ascii_case(&text)
        };
        match doc.layer(id) {
            Some(l) if doc.layers().any(taken) => l.name.clone(),
            _ => text,
        }
    }

    /// The walls a plan's new wall goes on the layer of, if it joins one: walls on two layers
    /// have a line between them. One that carries on `from` goes with that.
    pub(super) fn walls_to_match(&self, from: Option<WallId>) -> Option<Vec<String>> {
        let plan = self.plan.as_ref().filter(|_| self.sorting)?;
        let with: Vec<String> = match from {
            Some(w) => vec![w.to_string()],
            None => plan.others.iter().map(WallId::to_string).collect(),
        };
        (!with.is_empty()).then_some(with)
    }

    /// Note which walls a new one is one with, and which a line parts it from.
    pub(super) fn matched(&mut self, wall: &Value) {
        let id = |v: &Value| v.as_str()?.strip_prefix('w')?.parse().ok().map(WallId);
        let Some(new) = id(&wall["id"]) else {
            return;
        };
        let on = |w: WallId| -> String {
            let layer = (self.doc().wall(w)).and_then(|w| self.doc().layer(w.layer));
            layer.map_or(String::new(), |l| {
                let is = match (l.visible, l.locked) {
                    (_, true) => " (locked)",
                    (false, _) => " (hidden)",
                    _ => "",
                };
                format!("the layer {}{is}", l.name)
            })
        };
        let mut said = Vec::new();
        let with = id(&wall["on_layer_of"]);
        if let Some(with) = with {
            said.push(format!(
                "goes on {}, as {with} is that it joins, so that no line parts the two",
                on(with)
            ));
        }
        for apart in wall["parted_from"].as_array().into_iter().flatten() {
            if let Some(apart) = id(apart) {
                said.push(format!("a line parts it from {apart}, on {}", on(apart)));
            }
        }
        if !said.is_empty() {
            self.note(
                self.line,
                format!("the new wall {new}: {}", said.join("; ")),
            );
        }
        if with.is_some()
            && let Some(plan) = &mut self.plan
        {
            plan.others.push(new);
        }
    }
}
