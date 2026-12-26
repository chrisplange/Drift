//! Tag all: a tag ([`drift_core::tags`]) for each thing of a kind a placed view shows, clear
//! of each other and of what is on the sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use drift_core::{
    Anchor, Bounds, DVec2, Document, Leader, LeaderEnd, NoteFrame, NoteStyle, OpeningId,
    PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId, SheetLeader, StyleOverride,
    TagHost, TextAlign, openings::FamilyKind,
};

use crate::editor::{EditError, Editor};
use crate::sheet_annotations::SheetPort;

/// Fills' and rooms' areas (mm²).
pub type TagAreas = BTreeMap<TagHost, f64>;

/// What Tag all tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TagKind {
    Doors,
    Windows,
    Openings,
    Blocks,
    Walls,
    Fills,
    Rooms,
}

impl TagKind {
    pub const ALL: [Self; 7] = [
        Self::Doors,
        Self::Windows,
        Self::Openings,
        Self::Blocks,
        Self::Walls,
        Self::Fills,
        Self::Rooms,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Doors => "Doors",
            Self::Windows => "Windows",
            Self::Openings => "Openings",
            Self::Blocks => "Blocks",
            Self::Walls => "Walls",
            Self::Fills => "Fills",
            Self::Rooms => "Rooms",
        }
    }

    /// `n` of them, in words: "1 door", "4 doors".
    pub fn count(self, n: usize) -> String {
        let words = self.label().to_lowercase();
        let one = words.strip_suffix('s').unwrap_or(&words);
        format!("{n} {}", if n == 1 { one } else { &words })
    }

    /// What a tag of one says, and its frame.
    fn tag(self) -> (&'static str, NoteFrame) {
        match self {
            Self::Doors | Self::Openings => ("{mark}", NoteFrame::Circle),
            Self::Windows => ("{mark}", NoteFrame::Hexagon),
            Self::Blocks => ("{type}", NoteFrame::Slot),
            Self::Walls => ("{thickness}", NoteFrame::Box),
            Self::Fills => ("{area}", NoteFrame::None),
            Self::Rooms => ("{room_number} {room}\n{area}", NoteFrame::None),
        }
    }

    fn family(self) -> Option<FamilyKind> {
        match self {
            Self::Doors => Some(FamilyKind::Door),
            Self::Windows => Some(FamilyKind::Window),
            Self::Openings => Some(FamilyKind::Opening),
            Self::Blocks | Self::Walls | Self::Fills | Self::Rooms => None,
        }
    }
}

/// Between a tag and what it stands beside (paper mm).
const GAP: f64 = 1.5;
/// Between one tag and the next thing on the sheet (paper mm).
const CLEAR: f64 = 0.5;

/// A side of a thing a tag can stand on: from `edge` (in the model) `out`, with its leader
/// `to`. With no way out (zero), the tag is on the spot itself.
struct Side {
    edge: DVec2,
    out: DVec2,
    to: Anchor,
}

/// Where a tag of what covers `region` stands: its middle or `seed` if it shows, else the spot
/// nearest the middle of what does show in `crop`.
fn spot_in(
    region: &drift_geom::regions::Region,
    seed: Option<DVec2>,
    crop: drift_core::Bounds,
    seen: &dyn Fn(DVec2) -> bool,
) -> Option<DVec2> {
    let spots = [Some(region.centroid), seed];
    let inside = |p: &DVec2| region.contains(*p) && seen(*p);
    spots.into_iter().flatten().find(inside).or_else(|| {
        let b = region.bounds;
        let (min, max) = (b.min.max(crop.min), b.max.min(crop.max));
        let n = 24;
        let grid = (0..n * n).map(|k| {
            let t = DVec2::new(f64::from(k % n) + 0.5, f64::from(k / n) + 0.5);
            min + (max - min) * t / f64::from(n)
        });
        let middle = (min + max) * 0.5;
        let far = |p: &DVec2| p.distance_squared(middle);
        let shows = min.cmplt(max).all();
        grid.filter(|p| shows && inside(p))
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    })
}

impl Editor {
    /// Whether view `v` draws what is on `layer`.
    fn view_draws(&self, v: &PlacedView, layer: drift_core::LayerId) -> bool {
        let shown = |l: &drift_core::Layer| l.visible && l.printable;
        !v.hidden_layers.contains(&layer) && self.doc.layer(layer).is_some_and(shown)
    }

    /// The opening whose middle is at `p`, where its wall is now.
    pub(crate) fn opening_at(&self, p: DVec2) -> Option<OpeningId> {
        let near = drift_core::tolerance::NEAR;
        let mut all = self.doc.openings().map(|(id, _)| id);
        all.find(|o| {
            self.opening_centre(*o)
                .is_some_and(|c| c.distance(p) <= near)
        })
    }

    fn opening_centre(&self, o: OpeningId) -> Option<DVec2> {
        let f = self.opening_frame(o)?;
        Some(f.point(DVec2::new(f.width, f.thickness) * 0.5))
    }

    /// The sides a tag of `host` can stand on in `v`, the best first; none if the view
    /// doesn't show it.
    fn tag_sides(&mut self, v: &PlacedView, host: TagHost) -> Vec<Side> {
        let out = self.left_out(&v.hidden_layers, &v.hidden_things);
        if out.host(host) {
            return Vec::new();
        }
        let crop = v.crop();
        let seen = |p: DVec2| {
            let inside = p.cmpge(crop.min).all() && p.cmple(crop.max).all();
            inside && !(v.is_round() && p.distance(crop.center()) > crop.size().x * 0.5)
        };
        let side = |edge, out, to| Side { edge, out, to };
        match host {
            TagHost::Opening(o) => {
                let on = self.doc.opening(o).and_then(|op| {
                    let wall = || self.doc.wall(op.wall).map(|w| w.layer);
                    op.layer.or_else(wall)
                });
                let (Some(middle), Some((edge, out)), Some(f)) = (
                    self.opening_centre(o).filter(|m| seen(*m)),
                    self.opening_side(o),
                    self.opening_frame(o),
                ) else {
                    return Vec::new();
                };
                if !on.is_some_and(|l| self.view_draws(v, l)) {
                    return Vec::new();
                }
                // (The other side of the wall, beside what the opening swings into.)
                let across = 2.0 * (middle - edge).dot(out).abs().max(f.thickness / 2.0);
                vec![
                    side(edge, out, Anchor::Free(middle)),
                    side(edge - out * across, -out, Anchor::Free(middle)),
                ]
            }
            TagHost::Copy(i) => {
                let b = self.instance_bounds(i);
                let on = self.doc.instance(i).map(|i| i.layer);
                if b.is_empty() || !seen(b.center()) || !on.is_some_and(|l| self.view_draws(v, l)) {
                    return Vec::new();
                }
                let (c, half) = (b.center(), b.size() * 0.5);
                [DVec2::Y, -DVec2::Y, DVec2::X, -DVec2::X]
                    .map(|out| {
                        let edge = c + out * half;
                        side(edge, out, Anchor::Free(edge))
                    })
                    .into()
            }
            TagHost::Wall(w) => {
                let Some(wall) = self.doc.wall(w).filter(|x| self.view_draws(v, x.layer)) else {
                    return Vec::new();
                };
                let (left, right) = wall.offsets();
                let (Some(path), Ok((segs, ..))) = (
                    self.doc.path(wall.centre),
                    drift_geom::walls::regen::centreline(&self.doc, wall),
                ) else {
                    return Vec::new();
                };
                let cuts: Vec<(DVec2, f64)> = self
                    .doc
                    .openings()
                    .filter(|(_, o)| o.wall == w)
                    .filter_map(|(id, o)| Some((self.opening_centre(id)?, o.width / 2.0)))
                    .collect();
                let deep = left.abs().max(right.abs());
                let clear = |p: DVec2| cuts.iter().all(|(c, half)| c.distance(p) > half + deep);
                // In the middle of the longest stretch that shows and is wall, else of the
                // longest that shows.
                let pieces = || path.curves.iter().zip(&segs);
                let longest = |fits: &dyn Fn(DVec2) -> bool| {
                    let runs = pieces().filter_map(|(c, seg)| {
                        let (u, long) = longest_run(seg, fits)?;
                        Some((long, *c, seg.at(u), seg.tangent(u).perp()))
                    });
                    runs.reduce(|a, b| {
                        if b.0 > a.0 + drift_core::tolerance::NEAR {
                            b
                        } else {
                            a
                        }
                    })
                };
                let Some((_, curve, at, normal)) =
                    longest(&|p| seen(p) && clear(p)).or_else(|| longest(&seen))
                else {
                    return Vec::new();
                };
                let to = crate::labels::anchor_at(&self.doc, None, Some(curve), at);
                vec![
                    side(at + normal * left, normal, to),
                    side(at + normal * right, -normal, to),
                ]
            }
            TagHost::Fill(f) => {
                let on = self.doc.fill(f).map(|f| f.layer);
                if !v.fills || !on.is_some_and(|l| self.view_draws(v, l)) {
                    return Vec::new();
                }
                let Some(shape) = self.fill_shapes().get(&f).filter(|s| !s.lost).cloned() else {
                    return Vec::new();
                };
                let seed = self.doc.fill(f).map(|f| f.seed);
                spot_in(&shape.region, seed, crop, &seen)
                    .map(|p| side(p, DVec2::ZERO, Anchor::Free(p)))
                    .into_iter()
                    .collect()
            }
            // (By its walls, or the lines round it: a room is on no layer.)
            TagHost::Room(r) => {
                let shapes = self.room_shapes();
                let area = shapes.get(&r).filter(|s| s.shares.is_none());
                let Some(area) = area.and_then(|s| s.area.as_ref()) else {
                    return Vec::new();
                };
                let drawn = |e: &drift_geom::rooms::RoomEdge| {
                    let on = match e {
                        drift_geom::rooms::RoomEdge::Face(w, ..) => {
                            let wall = self.doc.wall(*w).filter(|_| !out.host(TagHost::Wall(*w)));
                            wall.map(|w| w.layer)
                        }
                        drift_geom::rooms::RoomEdge::Curve(e) => {
                            self.doc.get(*e).filter(|_| !out.hides(*e)).map(|e| e.layer)
                        }
                    };
                    on.is_some_and(|l| self.view_draws(v, l))
                };
                if !area.edges.iter().any(drawn) {
                    return Vec::new();
                }
                let at = self.doc.room(r).map(|r| r.at);
                spot_in(&area.region, at, crop, &seen)
                    .map(|p| side(p, DVec2::ZERO, Anchor::Free(p)))
                    .into_iter()
                    .collect()
            }
        }
    }

    /// The areas (mm²) of the fills and rooms `sheet`'s notes write one of, and of every room
    /// if it has a schedule of them, as they were last found: nothing is looked for unless
    /// something on it does.
    pub fn tag_areas(&mut self, sheet: &Sheet) -> Rc<TagAreas> {
        let mut hosts = BTreeSet::new();
        let mut schedule = false;
        for a in sheet.annotations.values() {
            match a {
                SheetAnnotation::Note { text, .. }
                    if drift_core::title_template::tokens(text).any(|t| t == "area") =>
                {
                    hosts.extend(a.hosts());
                }
                SheetAnnotation::Table(t) => {
                    schedule |= t.source == drift_core::TableSource::Areas;
                }
                _ => {}
            }
        }
        let mut out = TagAreas::new();
        if hosts.iter().any(|h| matches!(h, TagHost::Fill(_))) {
            let shapes = self.fill_shapes();
            out.extend(hosts.iter().filter_map(|h| match h {
                TagHost::Fill(f) => {
                    let shape = shapes.get(f).filter(|s| !s.lost)?;
                    Some((*h, shape.region.area))
                }
                _ => None,
            }));
        }
        if schedule || hosts.iter().any(|h| matches!(h, TagHost::Room(_))) {
            let shapes = self.room_shapes();
            out.extend(shapes.iter().filter_map(|(id, s)| {
                let host = TagHost::Room(*id);
                let wanted = schedule || hosts.contains(&host);
                Some((host, s.own().filter(|_| wanted)?))
            }));
        }
        Rc::new(out)
    }

    /// The things of `kind` that `v` shows.
    pub fn hosts_in(&mut self, v: &PlacedView, kind: TagKind) -> Vec<TagHost> {
        // (A block open for editing has its fills and curves among the drawing's.)
        if self.block_edit.is_some() {
            return Vec::new();
        }
        let all: Vec<TagHost> = match (kind, kind.family()) {
            (_, Some(family)) => {
                let of = self.doc.openings().filter(|(_, o)| o.kind() == family);
                of.map(|(id, _)| TagHost::Opening(id)).collect()
            }
            (TagKind::Blocks, _) => {
                let copies = self.doc.instances();
                copies.map(|(id, _)| TagHost::Copy(id)).collect()
            }
            (TagKind::Walls, _) => self.doc.walls().map(|(id, _)| TagHost::Wall(id)).collect(),
            (TagKind::Rooms, _) => self.doc.rooms().map(|(id, _)| TagHost::Room(id)).collect(),
            // (A wall's poché is the wall's.)
            (_, None) => {
                let owners = self.wall_owners();
                let fills = self.doc.fills().map(|(id, _)| id);
                let own = fills.filter(|id| !owners.fills.contains_key(id));
                own.map(TagHost::Fill).collect()
            }
        };
        all.into_iter()
            .filter(|h| !self.tag_sides(v, *h).is_empty())
            .collect()
    }

    /// Those of them with no tag on `sheet` through that placement of the view: a note that
    /// reads from what it points at, pointing at them.
    pub fn untagged_in(&mut self, sheet: SheetId, v: &PlacedView, kind: TagKind) -> Vec<TagHost> {
        let mut hosts = self.hosts_in(v, kind);
        let (Some(port), Some(s)) = (v.port, self.doc.sheet(sheet)) else {
            return hosts;
        };
        let owners = self.wall_owners();
        let mut tagged = std::collections::BTreeSet::new();
        for a in s.annotations.values() {
            if let SheetAnnotation::Note { text, leaders, .. } = a
                && drift_core::tags::reads_host(text)
            {
                tagged.extend(
                    leaders
                        .iter()
                        .filter(|l| l.port == Some(port))
                        .filter_map(|l| {
                            let of = l.leader.to.entity();
                            of.and_then(|e| drift_core::tags::host_in(&owners, e))
                                .or(l.host)
                        }),
                );
            }
        }
        hosts.retain(|h| !tagged.contains(h));
        hosts
    }

    /// Tag everything of `kind` that `sheet`'s viewport `port` shows and that has no tag
    /// through it yet: one undo step (none if all have). The tags keep clear of `taken` (the
    /// boxes on the paper of what is there), of each other, and inside `area`, as far as there
    /// is room. `size` says how big a note comes out on the paper, its frame included.
    pub fn tag_all(
        &mut self,
        sheet: SheetId,
        port: SheetPort,
        kind: TagKind,
        mut taken: Vec<Bounds>,
        area: Bounds,
        size: &dyn Fn(&Document, &Sheet, &SheetAnnotation) -> DVec2,
    ) -> Result<Vec<SheetAnnotationId>, EditError> {
        let views = self.doc.sheet(sheet).map(|s| self.doc.placed_views(s));
        let view = views.and_then(|v| v.into_iter().nth(port.index));
        let Some(view) = view.filter(|v| v.id == port.view) else {
            return Ok(Vec::new());
        };
        let hosts = self.untagged_in(sheet, &view, kind);
        let sides: Vec<(TagHost, Vec<Side>)> = hosts
            .into_iter()
            .map(|h| (h, self.tag_sides(&view, h)))
            .collect();
        if sides.is_empty() {
            return Ok(Vec::new());
        }
        let label = format!("Tag all {}", kind.label().to_lowercase());
        self.sheet_step(&label, |ed| {
            let id = ed.tied(sheet, port)?;
            // (Marks are given before the tags that say them are measured.)
            if kind.family().is_some() {
                ed.doc.mark_openings();
            }
            let mut made = Vec::new();
            for (host, sides) in sides {
                let mut a = tag(kind, id, host, sides[0].to);
                let Some(s) = ed.doc.sheet(sheet) else {
                    break;
                };
                let box_size = size(&ed.doc, s, &a);
                let (at, to) = place(&view, &sides, box_size, &taken, area);
                if let SheetAnnotation::Note {
                    at: text, leaders, ..
                } = &mut a
                {
                    *text = at;
                    leaders.iter_mut().for_each(|l| l.leader.to = to);
                }
                taken.push(around(at, box_size));
                made.push(ed.doc.add_sheet_annotation(sheet, a)?);
            }
            Ok(made)
        })
    }
}

/// A tag of `host` through viewport `port`.
fn tag(kind: TagKind, port: drift_core::PortId, host: TagHost, to: Anchor) -> SheetAnnotation {
    let (text, frame) = kind.tag();
    let leader = Leader {
        end: LeaderEnd::None,
        shoulder: false,
        attach: drift_core::Attach::Middle,
        ..Leader::to(to)
    };
    SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: text.to_owned(),
        at: DVec2::ZERO,
        leaders: vec![SheetLeader {
            leader,
            port: Some(port),
            host: Some(host),
            spot: None,
        }],
        style: NoteStyle {
            align: TextAlign::Center,
            frame,
            mask: true,
            ..NoteStyle::default()
        },
        look: StyleOverride::default(),
    }
}

fn around(at: DVec2, size: DVec2) -> Bounds {
    Bounds {
        min: at - size * 0.5,
        max: at + size * 0.5,
    }
}

/// The middle of the longest stretch of `seg` where `fits`, as far along it as that is, and
/// how long the stretch is.
fn longest_run(seg: &drift_geom::walls::Seg, fits: &dyn Fn(DVec2) -> bool) -> Option<(f64, f64)> {
    const STEPS: u32 = 128;
    let step = seg.length() / f64::from(STEPS);
    let mut best: Option<(u32, u32)> = None;
    let mut from = None;
    for k in 0..=STEPS {
        let on = k < STEPS && fits(seg.at((f64::from(k) + 0.5) * step));
        match (on, from) {
            (true, None) => from = Some(k),
            (false, Some(a)) => {
                if best.is_none_or(|(x, y)| k - a > y - x) {
                    best = Some((a, k));
                }
                from = None;
            }
            _ => {}
        }
    }
    let (a, b) = best?;
    Some((f64::from(a + b) / 2.0 * step, f64::from(b - a) * step))
}

/// Where a tag `size` big goes on the paper, and what its leader points at: beside the thing
/// on its best side, else further out or along, else on another side; the first of them if
/// nothing is free.
fn place(
    v: &PlacedView,
    sides: &[Side],
    size: DVec2,
    taken: &[Bounds],
    area: Bounds,
) -> (DVec2, Anchor) {
    let free = |at: DVec2| {
        let own = around(at, size + DVec2::splat(2.0 * CLEAR));
        area.contains(&around(at, size)) && !taken.iter().any(|b| b.intersects(&own))
    };
    let mut first = None;
    for s in sides {
        let edge = v.to_paper(s.edge);
        // (A tag on a spot moves up and down from it, a line at a time.)
        let (out, start) = if s.out == DVec2::ZERO {
            (DVec2::Y, 0.0)
        } else {
            let out = v.paper_way(s.out);
            (out, out.abs().dot(size) * 0.5 + GAP)
        };
        let (step, along) = (out.abs().dot(size) + 2.0 * CLEAR, out.perp());
        let aside = along.abs().dot(size) + 2.0 * CLEAR;
        let mut spots = vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        spots.extend([(2.0, 0.0), (1.0, 1.0), (1.0, -1.0), (3.0, 0.0)]);
        if s.out == DVec2::ZERO {
            spots.extend([(-1.0, 0.0), (-2.0, 0.0), (-3.0, 0.0)]);
        }
        for (k, side) in spots {
            let at = edge + out * (start + k * step) + along * (side * aside);
            first.get_or_insert((at, s.to));
            if free(at) {
                return (at, s.to);
            }
        }
    }
    first.unwrap_or((area.center(), Anchor::Free(DVec2::ZERO)))
}

#[cfg(test)]
mod tests {
    use drift_core::{Block, Instance, LayerId, Opening, Path, View, Viewport, Wall};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;
    const PAPER: Bounds = Bounds {
        min: DVec2::new(10.0, 10.0),
        max: DVec2::new(410.0, 287.0),
    };

    /// A wall with `n` doors 200 apart in it, `n` copies of a block over it and a fill round
    /// one of them, on a sheet at 1:50.
    fn plan(n: usize) -> (Editor, SheetId, SheetPort) {
        let mut doc = Document::new();
        doc.begin();
        let long = 1000.0 + 200.0 * n as f64;
        let ends = [V(0.0, 0.0), V(long, 0.0)].map(|p| doc.add_point(p));
        let path = Path {
            curves: vec![doc.add_line(ends[0], ends[1]).unwrap()],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        let wall = Wall::new(path, 100.0, LayerId::DEFAULT);
        let wall = doc.add_wall(wall).unwrap();
        let block = doc.add_block(Block {
            name: "Chair".into(),
            items: vec![drift_core::BlockItem {
                shape: drift_core::Shape::Circle {
                    center: V(0.0, 0.0),
                    radius: 50.0,
                },
                style: drift_core::LineKind::Solid,
                appearance: Default::default(),
                under: false,
                hidden: false,
            }],
            ..Block::default()
        });
        for k in 0..n {
            let mut o = Opening::new(wall, 0, 100.0);
            o.at = drift_core::OpeningAt::From {
                end: drift_core::SegEnd::Start,
                offset: 100.0 + 200.0 * k as f64,
                expr: None,
            };
            o.symbol = drift_core::Symbol::Library {
                family: "door.single".into(),
                type_name: String::new(),
            };
            doc.add_opening(o).unwrap();
            let copy = Instance::new(block, V(150.0 + 200.0 * k as f64, 800.0));
            doc.add_instance(copy).unwrap();
        }
        let corners = [
            V(0.0, 600.0),
            V(400.0, 600.0),
            V(400.0, 1000.0),
            V(0.0, 1000.0),
        ];
        let c = corners.map(|p| doc.add_point(p));
        let sides = (0..4).map(|i| doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
        let sides: Vec<_> = sides.collect();
        doc.add_fill(drift_core::Fill::new(
            sides,
            V(20.0, 620.0),
            drift_core::FillKind::Solid,
        ));
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(long + 500.0, 1500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 50.0));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        doc.commit("");
        let mut ed = Editor::new(doc);
        // (An edit, for the walls to make their faces and the doors their symbols.)
        ed.doc.begin();
        let w = ed.doc.wall(wall).unwrap().clone();
        ed.doc
            .set_wall(
                wall,
                Wall {
                    thickness: 101.0,
                    ..w
                },
            )
            .unwrap();
        assert!(ed.commit("Wall"));
        let port = SheetPort::of(ed.doc.sheet(sheet).unwrap(), 0).unwrap();
        (ed, sheet, port)
    }

    fn all(ed: &mut Editor, on: (SheetId, SheetPort), kind: TagKind) -> Vec<SheetAnnotationId> {
        let size = |_: &Document, _: &Sheet, _: &SheetAnnotation| V(9.0, 6.0);
        ed.tag_all(on.0, on.1, kind, Vec::new(), PAPER, &size)
            .unwrap()
    }

    fn leader(ed: &Editor, sheet: SheetId, id: SheetAnnotationId) -> SheetLeader {
        match ed.doc.sheet_annotation(sheet, id) {
            Some(SheetAnnotation::Note { leaders, .. }) => leaders[0],
            other => panic!("a note: {other:?}"),
        }
    }

    #[test]
    fn tags_placed_together_do_not_overlap() {
        // (Doors 4 mm apart on the paper, their tags 9 mm wide.)
        let (mut ed, sheet, port) = plan(8);
        for kind in [TagKind::Doors, TagKind::Blocks] {
            let made = all(&mut ed, (sheet, port), kind);
            assert_eq!(made.len(), 8, "{kind:?}");
            let boxes: Vec<Bounds> = made
                .iter()
                .map(|id| match ed.doc.sheet_annotation(sheet, *id) {
                    Some(SheetAnnotation::Note { at, .. }) => around(*at, V(9.0, 6.0)),
                    _ => panic!("a note"),
                })
                .collect();
            for (i, a) in boxes.iter().enumerate() {
                assert!(PAPER.contains(a));
                assert!(
                    boxes[i + 1..].iter().all(|b| !a.intersects(b)),
                    "{kind:?}: {boxes:?}"
                );
            }
            assert!(all(&mut ed, (sheet, port), kind).is_empty(), "all have one");
        }
    }

    /// In a view on its side the wall runs up the paper, and wide tags stand clear of it.
    #[test]
    fn tags_stand_clear_of_their_doors_in_a_turned_view() {
        let (mut ed, sheet, port) = plan(3);
        let mut s = ed.doc.sheet(sheet).unwrap().clone();
        s.viewports[0].turn = drift_core::QuarterTurn::Left;
        ed.doc.set_sheet(sheet, s);
        let made = all(&mut ed, (sheet, port), TagKind::Doors);
        assert_eq!(made.len(), 3);
        let s = ed.doc.sheet(sheet).unwrap();
        let wall = ed.doc.placed_views(s)[0].to_paper(V(0.0, 0.0)).x;
        for id in made {
            let Some(SheetAnnotation::Note { at, .. }) = ed.doc.sheet_annotation(sheet, id) else {
                panic!("a note");
            };
            // (The wall is 101 mm thick at 1:50, a tag 9 mm wide.)
            assert!((at.x - wall).abs() > 1.0 + 4.5 + GAP - 0.1, "{at} {wall}");
        }
    }

    #[test]
    fn a_view_tags_only_what_it_shows() {
        let (mut ed, sheet, _) = plan(2);
        let s = ed.doc.sheet(sheet).unwrap().clone();
        let v = ed.doc.placed_views(&s).remove(0);
        let count = |ed: &mut Editor, v: &PlacedView| TagKind::ALL.map(|k| ed.hosts_in(v, k).len());
        assert_eq!(count(&mut ed, &v), [2, 0, 0, 2, 1, 1, 0]);
        let mut near = v.clone();
        near.frame.size.x = 16.0;
        near.center = V(-150.0, 500.0);
        // (To x = 250: the first door and chair, and an end of the wall and of the fill.)
        assert_eq!(count(&mut ed, &near), [1, 0, 0, 1, 1, 1, 0]);
        near.center = V(-50.0, 900.0);
        near.frame.size = V(4.0, 4.0);
        assert_eq!(
            count(&mut ed, &near),
            [0, 0, 0, 0, 0, 1, 0],
            "a corner of the fill"
        );
        let mut bare = v.clone();
        bare.fills = false;
        bare.hidden_layers.insert(LayerId::DEFAULT);
        assert_eq!(count(&mut ed, &bare), [0; 7]);
        // Nor anything while a block is edited: what is drawn of it is only there for that.
        let copy = ed.doc.instances().next().unwrap().0;
        ed.edit_block(copy);
        assert_eq!(count(&mut ed, &v), [0; 7]);
    }

    /// The base point of a block moved: nothing on the drawing did, and no tag's tip.
    #[test]
    fn moving_a_blocks_base_point_leaves_its_tags_where_they_are() {
        let (mut ed, sheet, port) = plan(2);
        let made = all(&mut ed, (sheet, port), TagKind::Blocks);
        let was: Vec<_> = made
            .iter()
            .map(|id| leader(&ed, sheet, *id).leader)
            .collect();
        let copy = ed.doc.instances().next().unwrap().0;
        ed.set_base_point(copy, V(200.0, 800.0)).unwrap();
        let now: Vec<_> = made
            .iter()
            .map(|id| leader(&ed, sheet, *id).leader)
            .collect();
        assert_eq!(now, was);
        assert!(ed.undo());
        assert_eq!(leader(&ed, sheet, made[0]).leader, was[0]);
    }

    /// A view duplicated with its part of the model: the copy's tags are of the copies.
    #[test]
    fn a_duplicated_views_tags_are_of_what_was_copied() {
        let (mut ed, sheet, port) = plan(2);
        let kinds = [
            TagKind::Doors,
            TagKind::Blocks,
            TagKind::Walls,
            TagKind::Fills,
        ];
        let made: Vec<_> = kinds
            .iter()
            .flat_map(|k| all(&mut ed, (sheet, port), *k))
            .collect();
        assert_eq!(made.len(), 6);
        // (One of a chair that isn't copied goes, and one with words of its own stays.)
        let had: Vec<_> = ed
            .doc
            .sheet(sheet)
            .unwrap()
            .annotations
            .keys()
            .copied()
            .collect();
        let to = Some((sheet, 0, V(200.0, 80.0)));
        ed.duplicate_view(port.view, to).unwrap();
        let s = ed.doc.sheet(sheet).unwrap().clone();
        let new: Vec<SheetLeader> = s
            .annotations
            .iter()
            .filter(|(id, _)| !had.contains(id))
            .map(|(id, _)| leader(&ed, sheet, *id))
            .collect();
        assert_eq!(new.len(), 6);
        for (l, old) in new.iter().zip(&made) {
            let old = leader(&ed, sheet, *old);
            let (now, was) = (l.host.expect("a host"), old.host.unwrap());
            assert_ne!(now, was);
            assert_eq!(std::mem::discriminant(&now), std::mem::discriminant(&was));
            assert!(ed.doc.host_exists(now));
        }
        let placed = ed.doc.placed_views(&s);
        for kind in kinds {
            assert!(
                ed.untagged_in(sheet, &placed[1], kind).is_empty(),
                "{kind:?}"
            );
        }
    }
}
