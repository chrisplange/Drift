//! Align (Shift+A, docs/quick-align-design.md §2): click the edge that stays, then click each
//! edge to put flush with it, or parallel. What moves lands exactly, as one undo step, and
//! nothing is left relating the two.

use super::*;
use crate::align::{Aligned, Ask, Edge, Plan, Refusal, Source};

/// What hovering an edge would do.
struct Hover {
    edge: Edge,
    /// For what it was worked out: the reference, the choices and the drawing's revision.
    asked: (Option<Edge>, Ask, u64),
    /// Lining it up with the reference (none while the reference is being picked).
    plan: Option<Result<Plan, Refusal>>,
    /// All of the thing it is part of: what would move, or stay.
    whole: Vec<Shape>,
}

#[derive(Default)]
pub struct AlignTool {
    started: bool,
    reference: Option<Edge>,
    /// The whole of what the reference is part of, at the drawing's revision.
    stays: (u64, Vec<Shape>),
    /// What was picked when the tool began, still lit: it is what one means to move.
    picked: Vec<EntityId>,
    picked_copies: Vec<drift_core::InstanceId>,
    ask: Ask,
    /// The edges under the pointer, and which of them Tab has stepped to.
    under: Vec<Edge>,
    nth: usize,
    hover: Option<Hover>,
    /// What holds a target that was just refused, lit until the pointer moves on.
    held: Vec<EntityId>,
}

impl AlignTool {
    /// Work out what is under the pointer, and what a click there would do.
    fn look(&mut self, p: &Pointer, ed: &mut Editor) {
        // (An edge picked as the reference goes with an undo, or an edit, of what it is on.)
        self.reference = self.reference.and_then(|r| ed.edge_now(&r));
        if let Some(r) = &self.reference
            && self.stays.0 != ed.doc.revision()
        {
            self.stays = (ed.doc.revision(), ed.whole_of(r, false));
        }
        let mut under = ed.edges_at(p.raw, p.tolerance);
        if let Some(r) = &self.reference {
            under.retain(|e| !ed.same_thing(r, e));
        }
        let of = |edges: &[Edge]| edges.iter().map(|e| e.of).collect::<Vec<Source>>();
        if of(&under) != of(&self.under) {
            self.nth = 0;
            self.ask.flip = false;
            self.held.clear();
        }
        self.under = under;
        let Some(&edge) = self.under.get(self.nth) else {
            self.hover = None;
            return;
        };
        let asked = (self.reference, self.ask, ed.doc.revision());
        if self
            .hover
            .as_ref()
            .is_some_and(|h| h.edge == edge && h.asked == asked)
        {
            return;
        }
        let plan = self.reference.map(|r| ed.plan_align(&r, &edge, self.ask));
        let whole = ed.whole_of(&edge, self.reference.is_some() && self.ask.side);
        self.hover = Some(Hover {
            edge,
            asked,
            plan,
            whole,
        });
    }

    fn click(&mut self, ed: &mut Editor) {
        let Some(edge) = self.hover.as_ref().map(|h| h.edge) else {
            ed.out.inform(match self.reference {
                None => "Click a straight edge: it stays where it is",
                Some(_) => "Click an edge to line up · Esc picks another to line up with",
            });
            return;
        };
        let Some(reference) = self.reference else {
            self.reference = Some(edge);
            self.stays = (ed.doc.revision(), ed.whole_of(&edge, false));
            self.hover = None;
            return;
        };
        self.held.clear();
        match ed.align(&reference, &edge, self.ask) {
            Ok(Aligned::Moved) => self.ask.flip = false,
            Ok(Aligned::Already) => ed.out.inform(if self.ask.parallel {
                "Already parallel"
            } else {
                "Already flush"
            }),
            Err(refused) => {
                self.held = refused
                    .held_by
                    .iter()
                    .filter_map(|id| ed.doc.constraint(*id))
                    .flat_map(Constraint::entities)
                    .collect();
                ed.out.notice = Some(refused.why);
            }
        }
        self.hover = None;
    }

    /// Let go of the reference. False if there is none.
    fn let_go(&mut self) -> bool {
        self.hover = None;
        self.held.clear();
        self.ask.flip = false;
        self.reference.take().is_some()
    }
}

impl Tool for AlignTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Align
    }

    fn hint(&self) -> String {
        match self.reference {
            None => "Click the edge that stays · Tab: the next edge under the pointer".into(),
            Some(_) => "Click each edge to line up with it · P: flush or parallel · Space: the \
                        other side · Tab: the next edge · Esc: another to line up with"
                .into(),
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        if !self.started {
            // What was picked doesn't change what moves, but stays lit.
            self.started = true;
            self.picked = match ed.selected_fill_curves() {
                Some((ids, _)) if ed.selection.is_empty() => ids,
                _ => ed.selection.iter().copied().collect(),
            };
            self.picked.extend(ed.selected_midpoints.iter().copied());
            self.picked_copies = ed.selected_instances.iter().copied().collect();
            super::select::clear_all_picks(ed);
        }
        ed.hovered = None;
        match input {
            Input::Hover(p) | Input::Drag(p) => self.look(&p, ed),
            Input::Click(p, _) => {
                self.look(&p, ed);
                self.click(ed);
            }
            Input::Finish => ed.out.tool_done = true,
            _ => {}
        }
    }

    fn cancel(&mut self, _ed: &mut Editor) -> bool {
        self.let_go()
    }

    /// Never: each alignment is done at its click, so Undo takes the last one back and leaves
    /// the reference in hand.
    fn is_busy(&self) -> bool {
        false
    }

    fn secondary_click(&mut self, ed: &mut Editor) {
        if !self.let_go() {
            ed.out.tool_done = true;
        }
    }

    fn wants_snap(&self) -> bool {
        false
    }

    fn key(&mut self, key: ToolKey, pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        match key {
            ToolKey::Next => {
                if self.under.len() > 1 {
                    self.nth = (self.nth + 1) % self.under.len();
                }
            }
            ToolKey::P => self.ask.parallel = !self.ask.parallel,
            ToolKey::Space => self.ask.flip = !self.ask.flip,
            _ => return false,
        }
        if let Some(p) = pointer {
            self.look(p, ed);
        }
        true
    }

    fn align_ask(&mut self) -> Option<&mut Ask> {
        Some(&mut self.ask)
    }

    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        let line = |e: &Edge| Shape::Line { a: e.a, b: e.b };
        let lit = |shape: Shape, how: Emphasis| SketchItem::new(shape).with_emphasis(how);
        // What was picked, and what would move, look picked. Of what stays, the edge is lit as
        // the active one of several picked is, which a relation between them keeps where it
        // is, and the rest lightly, so it shows which edge it is.
        let mut items: Vec<SketchItem> = self
            .picked
            .iter()
            .filter_map(|id| ed.doc.shape(*id))
            .chain(
                self.picked_copies
                    .iter()
                    .flat_map(|id| ed.doc.instance_items(*id).into_iter().map(|i| i.shape)),
            )
            .filter(|s| !matches!(s, Shape::Point(_)))
            .map(|s| lit(s, Emphasis::Selected))
            .collect();
        if let Some(h) = &self.hover {
            let how = match (&self.reference, &h.plan) {
                (None, _) => Some(Emphasis::Hovered),
                (_, Some(Ok(_))) => Some(Emphasis::Selected),
                // (Refused: nothing would move.)
                _ => None,
            };
            items.extend(
                how.into_iter()
                    .flat_map(|e| h.whole.iter().map(move |s| lit(*s, e))),
            );
        }
        if self.reference.is_some() {
            items.extend(self.stays.1.iter().map(|s| lit(*s, Emphasis::Hovered)));
        }
        let held = self.held.iter().filter_map(|id| ed.doc.shape(*id));
        items.extend(held.map(|s| lit(s, Emphasis::Remove)));
        if let Some(h) = &self.hover {
            let how = match self.reference {
                None => Emphasis::Active,
                Some(_) => Emphasis::Hovered,
            };
            items.push(lit(line(&h.edge), how));
            if let Some(Ok(plan)) = &h.plan
                && !plan.is_still()
            {
                items.extend(plan.ghost(ed).into_iter().map(preview));
            }
        }
        items
    }

    fn overlay(&self) -> Option<Overlay> {
        self.reference.map(|r| Overlay::Stays { edge: [r.a, r.b] })
    }

    fn measurement(&self, _pointer: &Pointer) -> Option<String> {
        let h = self.hover.as_ref()?;
        let how = if self.ask.parallel {
            "Parallel"
        } else {
            "Flush"
        };
        let more = match self.under.len() {
            0 | 1 => String::new(),
            n => format!("  ({} of {n}, Tab)", self.nth + 1),
        };
        Some(match &h.plan {
            None => format!("Stays{more}"),
            Some(Ok(plan)) if plan.is_still() => format!("Already {}{more}", how.to_lowercase()),
            Some(Ok(plan)) => format!("{} moves \u{b7} {how}{more}", plan.name),
            Some(Err(refused)) => format!("{}{more}", refused.why),
        })
    }
}
