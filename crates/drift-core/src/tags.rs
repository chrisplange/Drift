//! Tags: what a sheet note's leader points at (its *host*: an opening, a wall, a block's copy
//! a fill or a room), and the `{fields}` of the note's text that read from it.
//!
//! A tag is an ordinary sheet note. One that says nothing but its host's fields goes when its
//! host does; any other keeps its words.

use crate::title_template::{fill_tokens, tokens};
use crate::walls::Owner;
use crate::{Document, EntityId, FillId, InstanceId, OpeningId, Owners, RoomId, WallId};

/// What a sheet note's leader points at, as a thing rather than a spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TagHost {
    Opening(OpeningId),
    Wall(WallId),
    Copy(InstanceId),
    Fill(FillId),
    Room(RoomId),
}

impl std::fmt::Display for TagHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TagHost::Opening(id) => id.fmt(f),
            TagHost::Wall(id) => id.fmt(f),
            TagHost::Copy(id) => id.fmt(f),
            TagHost::Fill(id) => id.fmt(f),
            TagHost::Room(id) => id.fmt(f),
        }
    }
}

impl TagHost {
    /// The host a file names (`o6`, `w3`, `i2`, `f7`); `None` for a kind this build lacks.
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, n) = text.split_at_checked(1)?;
        let digits = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        let n: u32 = n.parse().ok().filter(|_| digits)?;
        match kind {
            "o" => Some(TagHost::Opening(OpeningId(n))),
            "w" => Some(TagHost::Wall(WallId(n))),
            "i" => Some(TagHost::Copy(InstanceId(n))),
            "f" => Some(TagHost::Fill(FillId(n))),
            "h" => Some(TagHost::Room(RoomId(n))),
            _ => None,
        }
    }
}

/// The fields a note reads from what its leaders point at, with what each is.
pub const TOKENS: [(&str, &str); 13] = [
    ("mark", "A door's or window's mark"),
    ("type", "Its type, or a block's"),
    ("kind", "Door, Window or Opening"),
    ("width", "An opening's width"),
    ("leaf", "A door's leaf or a window's sash"),
    ("height", "An opening's or a wall's height"),
    ("sill", "How high an opening starts"),
    ("head", "How high an opening's top is"),
    ("block", "A block's name"),
    ("thickness", "A wall's thickness"),
    ("room", "A room's name"),
    ("room_number", "A room's number"),
    ("area", "A fill's or a room's area"),
];

/// Whether `key` is one of [`TOKENS`].
pub fn is_token(key: &str) -> bool {
    TOKENS.iter().any(|(k, _)| *k == key)
}

/// Whether a note's text reads from what its leaders point at.
pub fn reads_host(text: &str) -> bool {
    tokens(text).any(is_token)
}

/// Whether a note says nothing but what it reads from its host: no word or number of its own.
pub fn only_tag(text: &str) -> bool {
    reads_host(text)
        && !fill_tokens(text, |t| is_token(t).then(|| "-".to_owned()))
            .chars()
            .any(char::is_alphanumeric)
}

/// What entity `e` belongs to, among `owners`: the opening whose symbol or jamb it is, else
/// the wall it is a face, an edge or the centreline of.
pub fn host_in(owners: &Owners, e: EntityId) -> Option<TagHost> {
    match owners.get(e)? {
        Owner::Opening(o, _) => Some(TagHost::Opening(o)),
        Owner::Wall(w) | Owner::Centre(w) => Some(TagHost::Wall(w)),
        Owner::Offset(_) | Owner::Array(_) | Owner::Sweep(_) => None,
    }
}

impl Document {
    /// What `e` belongs to ([`host_in`]).
    pub fn host_of(&self, e: EntityId) -> Option<TagHost> {
        host_in(&self.wall_owners(), e)
    }

    pub fn host_exists(&self, host: TagHost) -> bool {
        match host {
            TagHost::Opening(o) => self.opening(o).is_some(),
            TagHost::Wall(w) => self.wall(w).is_some(),
            TagHost::Copy(i) => self.instance(i).is_some(),
            TagHost::Fill(f) => self.fill(f).is_some(),
            TagHost::Room(r) => self.room(r).is_some(),
        }
    }

    /// What `host` has for field `key` ([`TOKENS`]), written as a schedule writes it: `None`
    /// if things of its kind have no such field. `area` gives a fill's or a room's area (mm²).
    pub fn host_text(
        &self,
        host: TagHost,
        key: &str,
        area: &dyn Fn(TagHost) -> Option<f64>,
    ) -> Option<String> {
        match host {
            TagHost::Opening(o) => match key {
                "mark" | "type" | "kind" | "width" | "leaf" | "height" | "sill" | "head" => {
                    Some(self.opening_cell(self.opening(o)?, key))
                }
                _ => None,
            },
            TagHost::Wall(w) => {
                let w = self.wall(w)?;
                let size = |v| self.units().format_length(v);
                match key {
                    "thickness" => Some(size(w.thickness)),
                    // (Nothing where it isn't known, as an opening's.)
                    "height" => Some(self.height_of(w).map(size).unwrap_or_default()),
                    _ => None,
                }
            }
            TagHost::Copy(i) => {
                let i = self.instance(i)?;
                let b = self.block(i.block)?;
                match key {
                    "block" => Some(b.name.clone()),
                    "type" => {
                        let of = b.type_of(i.set).and_then(|t| b.sets.get(&t));
                        Some(of.map_or(&b.name, |t| &t.name).clone())
                    }
                    _ => None,
                }
            }
            TagHost::Fill(f) => {
                self.fill(f).filter(|_| key == "area")?;
                let text = area(host).map(|a| self.units().format_tag_area(a));
                Some(text.unwrap_or_default())
            }
            TagHost::Room(id) => {
                let r = self.room(id)?;
                match key {
                    "room" => Some(r.name.clone()),
                    "room_number" => Some(r.number.clone()),
                    // (A room with no closed area has a dash, as in the schedule.)
                    "area" => Some(self.room_area_text(area(host))),
                    _ => None,
                }
            }
        }
    }

    /// A room's area as a tag and a schedule write it: a dash where it has none.
    pub fn room_area_text(&self, area: Option<f64>) -> String {
        area.map_or_else(
            || "\u{2013}".to_owned(),
            |a| self.units().format_tag_area(a),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Anchor, Block, Bounds, DVec2, FaceKey, Fill, FillKind, History, Instance, LayerId, Opening,
        Part, Path, Sheet, SheetAnnotation, SheetAnnotationId, SheetId, SheetLeader, Station, View,
        Viewport, Wall,
    };

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A wall with a door in it, as the walls' regeneration leaves them (its jambs at x = 400
    /// and 600, a face, and the door's swing), seen on a sheet at 1:10.
    struct Plan {
        doc: Document,
        sheet: SheetId,
        wall: WallId,
        door: OpeningId,
        face: EntityId,
        swing: EntityId,
        jamb: EntityId,
    }

    fn plan() -> Plan {
        let mut doc = Document::new();
        let line = |doc: &mut Document, a: DVec2, b: DVec2| {
            let (a, b) = (doc.add_point(a), doc.add_point(b));
            doc.add_line(a, b).unwrap()
        };
        let centre = line(&mut doc, V(0.0, 0.0), V(1000.0, 0.0));
        let face = line(&mut doc, V(0.0, 50.0), V(400.0, 50.0));
        let jambs = [400.0, 600.0].map(|x| line(&mut doc, V(x, -50.0), V(x, 50.0)));
        let ends = [V(400.0, 50.0), V(600.0, 50.0), V(400.0, 250.0)].map(|p| doc.add_point(p));
        let swing = doc.add_arc(ends[0], ends[1], ends[2]).unwrap();
        let path = Path {
            curves: vec![centre],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        let mut w = Wall::new(path, 100.0, LayerId::DEFAULT);
        let wall = doc.add_wall(w.clone()).unwrap();
        let door = doc.add_opening(Opening::new(wall, 0, 200.0)).unwrap();
        let key = |part, from| FaceKey { seg: 0, part, from };
        w.made
            .curves
            .insert(key(Part::Left, Station::SegStart), face);
        for (n, e) in jambs.iter().enumerate() {
            let at = Station::Jamb(door, n as u8);
            w.made.curves.insert(key(Part::Jamb, at), *e);
        }
        doc.set_wall(wall, w).unwrap();
        let mut o = doc.opening(door).unwrap().clone();
        o.made.curves.insert(0, swing);
        doc.set_opening(door, o).unwrap();
        let crop = Bounds {
            min: V(0.0, -500.0),
            max: V(1000.0, 500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 10.0));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(100.0, 100.0)));
        let sheet = doc.add_sheet(s);
        Plan {
            doc,
            sheet,
            wall,
            door,
            face,
            swing,
            jamb: jambs[0],
        }
    }

    impl Plan {
        /// A note of `text` pointing at `to`, on `host`.
        fn note(&mut self, text: &str, to: Anchor, host: Option<TagHost>) -> SheetAnnotationId {
            let port = self.doc.tie_viewport(self.sheet, 0).unwrap();
            let mut a = SheetAnnotation::note(text, V(20.0, 20.0));
            if let SheetAnnotation::Note { leaders, .. } = &mut a {
                leaders.push(SheetLeader {
                    host,
                    ..SheetLeader::through(port, to)
                });
            }
            self.doc.add_sheet_annotation(self.sheet, a).unwrap()
        }

        fn leaders(&self, id: SheetAnnotationId) -> Option<Vec<SheetLeader>> {
            match self.doc.sheet_annotation(self.sheet, id)? {
                SheetAnnotation::Note { leaders, .. } => Some(leaders.clone()),
                _ => None,
            }
        }
    }

    #[test]
    fn host_of_finds_the_opening_a_swing_arc_belongs_to() {
        let mut p = plan();
        assert_eq!(p.doc.host_of(p.swing), Some(TagHost::Opening(p.door)));
        assert_eq!(p.doc.host_of(p.jamb), Some(TagHost::Opening(p.door)));
        assert_eq!(p.doc.host_of(p.face), Some(TagHost::Wall(p.wall)));
        let (a, b) = (
            p.doc.add_point(V(0.0, 900.0)),
            p.doc.add_point(V(9.0, 900.0)),
        );
        let plain = p.doc.add_line(a, b).unwrap();
        assert_eq!(p.doc.host_of(plain), None);
        let none = |_: TagHost| None;
        let text = |h, k| p.doc.host_text(h, k, &none);
        assert_eq!(
            text(TagHost::Opening(p.door), "mark").as_deref(),
            Some("O01")
        );
        assert_eq!(
            text(TagHost::Opening(p.door), "height").as_deref(),
            Some("")
        );
        assert_eq!(text(TagHost::Opening(p.door), "thickness"), None);
        assert_eq!(
            text(TagHost::Wall(p.wall), "thickness").as_deref(),
            Some("100")
        );
        assert_eq!(text(TagHost::Wall(WallId(99)), "thickness"), None);
        // How high things are: nothing where it isn't known.
        assert_eq!(text(TagHost::Wall(p.wall), "height").as_deref(), Some(""));
        assert_eq!(text(TagHost::Wall(p.wall), "sill"), None);
        assert_eq!(text(TagHost::Opening(p.door), "head").as_deref(), Some(""));
        let mut raised = p.doc.clone();
        raised.set_wall_height(Some(2700.0.into())).unwrap();
        let mut o = raised.opening(p.door).unwrap().clone();
        (o.sill, o.height) = (Some(900.0.into()), 1200.0);
        raised.set_opening(p.door, o).unwrap();
        let text = |h, k| raised.host_text(h, k, &none);
        assert_eq!(
            text(TagHost::Wall(p.wall), "height").as_deref(),
            Some("2700")
        );
        for (key, want) in [("sill", "900"), ("head", "2100")] {
            let said = text(TagHost::Opening(p.door), key);
            assert_eq!(said.as_deref(), Some(want));
        }
        // One's area as a plan says it, and as small as it is.
        let units = p.doc.units();
        assert_eq!(units.format_tag_area(12_345_678.0), "12.35 m²");
        assert_eq!(units.format_tag_area(900.0), "900 mm²");
    }

    /// The end of an edit gives a leader on an opening's or a wall's lines its host; the door
    /// becoming one without a swing leaves it on the door.
    #[test]
    fn a_leader_stays_on_its_door_when_the_door_changes() {
        let mut p = plan();
        p.doc.begin();
        let on = Anchor::Curve {
            curve: p.swing,
            t: 0.5,
        };
        let id = p.note("{mark}", on, None);
        p.doc.commit("Note");
        assert_eq!(
            p.leaders(id).unwrap()[0].host,
            Some(TagHost::Opening(p.door))
        );
        p.doc.begin();
        let mut o = p.doc.opening(p.door).unwrap().clone();
        o.made.curves.clear();
        p.doc.set_opening(p.door, o).unwrap();
        p.doc.delete([p.swing]);
        p.doc.commit("Type");
        let l = p.leaders(id).unwrap()[0];
        assert_eq!(l.host, Some(TagHost::Opening(p.door)));
        assert_eq!(l.leader.to, Anchor::Free(V(500.0, 0.0)), "its middle");
        // Its jambs moved: the tip is at the middle at once, and kept there by the edit.
        p.doc.begin();
        let end: Vec<EntityId> = p.doc.get(p.jamb).unwrap().kind.points().collect();
        for e in end {
            let at = p.doc.point(e).unwrap();
            p.doc.set_point(e, at + V(-100.0, 0.0)).unwrap();
        }
        let sheet = p.doc.sheet(p.sheet).unwrap();
        let tip = p.doc.sheet_leader_tip(sheet, &l).unwrap();
        let view = &p.doc.placed_views(sheet)[0];
        assert!(tip.distance(view.to_paper(V(450.0, 0.0))) < 1e-9);
        // (No solve is asked for by it.)
        let mut o = p.doc.opening(p.door).unwrap().clone();
        o.leaf = 150.0;
        p.doc.set_opening(p.door, o).unwrap();
        p.doc.commit("Slide");
        assert_eq!(
            p.leaders(id).unwrap()[0].leader.to,
            Anchor::Free(V(450.0, 0.0))
        );
        p.doc.begin();
        let mut o = p.doc.opening(p.door).unwrap().clone();
        o.leaf = 160.0;
        p.doc.set_opening(p.door, o).unwrap();
        let mut s = p.doc.sheet(p.sheet).unwrap().clone();
        s.name = "Plan".into();
        p.doc.set_sheet(p.sheet, s);
        assert!(p.doc.only_openings_touched_in_transaction());
        p.doc.commit("Both");
    }

    #[test]
    fn a_tag_goes_with_its_door_and_undo_brings_it_back() {
        let mut p = plan();
        let mut history = History::default();
        let door = Some(TagHost::Opening(p.door));
        let free = Anchor::Free(V(500.0, 0.0));
        let on = Anchor::Curve {
            curve: p.swing,
            t: 0.5,
        };
        let face = Anchor::Curve {
            curve: p.face,
            t: 0.5,
        };
        p.doc.begin();
        let tags = [p.note("{mark}", free, door), p.note("({mark})", on, None)];
        let words = [p.note("Door {mark}", free, door), p.note("Oak", on, None)];
        let wall = p.note("{thickness}", face, None);
        p.doc.commit("Notes");
        let before = p.doc.clone();
        p.doc.begin();
        p.doc.delete([p.swing]);
        p.doc.remove_opening(p.door);
        history.push(p.doc.commit("Delete door"));
        assert!(tags.iter().all(|t| p.leaders(*t).is_none()));
        assert!(words.iter().all(|w| p.leaders(*w) == Some(vec![])));
        assert!(p.leaders(wall).is_some());
        assert!(history.undo(&mut p.doc));
        assert_eq!(p.doc, before);
        // The wall takes its door and both their tags.
        p.doc.begin();
        let w = p.doc.wall(p.wall).unwrap().centre;
        let centre = p.doc.path(w).unwrap().curves[0];
        p.doc.delete([centre]);
        history.push(p.doc.commit("Delete wall"));
        assert!(p.doc.opening(p.door).is_none());
        assert!(tags.iter().chain([&wall]).all(|t| p.leaders(*t).is_none()));
        assert!(words.iter().all(|w| p.leaders(*w) == Some(vec![])));
        assert!(history.undo(&mut p.doc));
        assert_eq!(p.doc, before);
        // So does the view it is seen through.
        let mut s = p.doc.sheet(p.sheet).unwrap().clone();
        s.viewports.clear();
        p.doc.begin();
        p.doc.set_sheet(p.sheet, s);
        history.push(p.doc.commit("Take view off"));
        assert!(p.leaders(tags[0]).is_none() && p.leaders(words[0]).is_some());
        // A tag whose leader is taken off by hand is left as it is.
        assert!(history.undo(&mut p.doc));
        p.doc.begin();
        let bare = SheetAnnotation::note("{mark}", V(20.0, 20.0));
        p.doc.set_sheet_annotation(p.sheet, tags[0], bare).unwrap();
        p.doc.commit("No leader");
        assert_eq!(p.leaders(tags[0]), Some(vec![]));
    }

    #[test]
    fn a_leader_on_a_copy_moves_and_turns_with_it() {
        let mut p = plan();
        let block = p.doc.add_block(Block {
            name: "Chair".into(),
            ..Block::default()
        });
        let copy = p
            .doc
            .add_instance(Instance::new(block, V(100.0, 0.0)))
            .unwrap();
        let on = Anchor::Free(V(110.0, 0.0));
        p.doc.begin();
        let id = p.note("{type}", on, Some(TagHost::Copy(copy)));
        let bare = p.note("Here", on, None);
        p.doc.commit("Note");
        let mut i = *p.doc.instance(copy).unwrap();
        (i.at, i.angle) = (V(300.0, 50.0), 90.0);
        p.doc.begin();
        p.doc.set_instance(copy, i).unwrap();
        p.doc.commit("Move");
        let Anchor::Free(at) = p.leaders(id).unwrap()[0].leader.to else {
            panic!("a spot");
        };
        assert!(at.distance(V(300.0, 60.0)) < 1e-9, "{at}");
        assert_eq!(
            p.leaders(bare).unwrap()[0].leader.to,
            on,
            "it was put on the spot"
        );
        // (Seen there while it is dragged, before the edit is done.)
        i.at = V(500.0, 50.0);
        p.doc.set_instance(copy, i).unwrap();
        let l = p.leaders(id).unwrap()[0];
        let sheet = p.doc.sheet(p.sheet).unwrap();
        let view = &p.doc.placed_views(sheet)[0];
        let tip = p.doc.sheet_leader_tip(sheet, &l).unwrap();
        assert!(tip.distance(view.to_paper(V(500.0, 60.0))) < 1e-9);
        let text = |k| p.doc.host_text(TagHost::Copy(copy), k, &|_| None);
        assert_eq!(text("type").as_deref(), Some("Chair"));
        p.doc.begin();
        p.doc.remove_instance(copy);
        p.doc.commit("Delete");
        assert!(p.leaders(id).is_none() && p.leaders(bare).is_some());
    }

    /// (As trimming a boundary does.)
    #[test]
    fn a_fill_put_back_under_its_id_in_one_step_keeps_its_tag() {
        let mut p = plan();
        let of = Fill::new(vec![p.face], V(5.0, 5.0), FillKind::Solid);
        let fill = p.doc.add_fill(of.clone());
        p.doc.begin();
        let id = p.note(
            "{area}",
            Anchor::Free(V(5.0, 5.0)),
            Some(TagHost::Fill(fill)),
        );
        p.doc.commit("Note");
        p.doc.begin();
        p.doc.remove_fill(fill);
        p.doc.insert_fill(fill, of).unwrap();
        p.doc.commit("Trim");
        assert_eq!(p.leaders(id).unwrap()[0].host, Some(TagHost::Fill(fill)));
        let area = |_| Some(2.5e6);
        let text = p.doc.host_text(TagHost::Fill(fill), "area", &area);
        assert_eq!(text.as_deref(), Some("2.5 m²"));
        // The fill moved: its tag points into it where it is now.
        let mut f = p.doc.fill(fill).unwrap().clone();
        f.seed = V(700.0, 5.0);
        p.doc.begin();
        p.doc.set_fill(fill, f);
        p.doc.commit("Move");
        assert_eq!(
            p.leaders(id).unwrap()[0].leader.to,
            Anchor::Free(V(700.0, 5.0))
        );
        p.doc.begin();
        p.doc.remove_fill(fill);
        p.doc.commit("Delete");
        assert!(p.leaders(id).is_none());
    }

    /// A wall in two pieces: its tag on the first stays with the wall when that goes.
    #[test]
    fn a_walls_tag_moves_to_what_is_left_of_it() {
        let mut p = plan();
        let path = p.doc.wall(p.wall).unwrap().centre;
        let first = p.doc.path(path).unwrap().curves[0];
        let corner = p.doc.get(first).unwrap().kind.points().last().unwrap();
        let end = p.doc.add_point(V(1000.0, 400.0));
        let second = p.doc.add_line(corner, end).unwrap();
        let both = Path {
            curves: vec![first, second],
            closed: false,
        };
        p.doc.set_path(path, both).unwrap();
        let on = Anchor::Curve {
            curve: first,
            t: 0.5,
        };
        p.doc.begin();
        let id = p.note("{thickness}", on, None);
        p.doc.commit("Note");
        p.doc.begin();
        p.doc.delete([first]);
        p.doc.commit("Trim");
        assert!(p.doc.wall(p.wall).is_some());
        let l = p.leaders(id).expect("the tag")[0];
        assert_eq!(l.host, Some(TagHost::Wall(p.wall)));
        assert_eq!(
            l.leader.to,
            Anchor::Curve {
                curve: second,
                t: 0.5
            }
        );
    }

    #[test]
    fn a_note_that_reads_a_mark_gives_the_doors_theirs() {
        let mut p = plan();
        let mut o = p.doc.opening(p.door).unwrap().clone();
        o.mark = None;
        p.doc.set_opening(p.door, o).unwrap();
        let on = Anchor::Curve {
            curve: p.swing,
            t: 0.5,
        };
        p.note("{width}", on, None);
        assert_eq!(p.doc.unmarked_openings(), 1);
        p.note("{mark}", on, None);
        assert_eq!(p.doc.unmarked_openings(), 0);
    }

    #[test]
    fn a_host_is_named_as_its_id_is() {
        for h in [
            TagHost::Opening(OpeningId(6)),
            TagHost::Wall(WallId(3)),
            TagHost::Copy(InstanceId(2)),
            TagHost::Fill(FillId(70)),
        ] {
            assert_eq!(TagHost::parse(&h.to_string()), Some(h));
        }
        for bad in ["", "o", "m3", "o+3", "o-1", "o 1", "é1", "o99999999999"] {
            assert_eq!(TagHost::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_note_is_only_a_tag_with_no_words_of_its_own() {
        for t in ["{mark}", " {mark|none} ", "{type}\n({width} / {height})"] {
            assert!(only_tag(t) && reads_host(t), "{t}");
        }
        for t in ["Door {mark}", "{mark} {sheet}", "{number}", "plain", ""] {
            assert!(!only_tag(t), "{t}");
        }
        assert!(reads_host("Door {mark}") && !reads_host("{number}"));
    }

    #[test]
    fn a_rooms_tag_reads_it_follows_its_point_and_goes_with_it() {
        use crate::{Room, RoomId};
        let mut p = plan();
        let room = Room {
            name: " Kitchen ".into(),
            number: "1".into(),
            at: V(500.0, 300.0),
            lines: false,
        };
        let id = p.doc.add_room(room.clone());
        let host = TagHost::Room(id);
        assert_eq!(TagHost::parse(&id.to_string()), Some(host));
        assert!(p.doc.holds_id(&id.to_string()) && !p.doc.holds_id("h999"));
        let area = |h| (h == host).then_some(12_346_000.0);
        let read = |doc: &Document, key| doc.host_text(host, key, &area);
        assert_eq!(read(&p.doc, "room").as_deref(), Some("Kitchen"));
        assert_eq!(read(&p.doc, "room_number").as_deref(), Some("1"));
        assert_eq!(read(&p.doc, "area").as_deref(), Some("12.35 m²"));
        assert_eq!(
            p.doc.host_text(host, "area", &|_| None).as_deref(),
            Some("–")
        );
        assert_eq!(read(&p.doc, "mark"), None);
        let mut history = History::default();
        let mut step = |p: &mut Plan, f: &mut dyn FnMut(&mut Plan)| {
            p.doc.begin();
            f(p);
            history.push(p.doc.commit(""));
        };
        let (mut tag, mut worded) = (None, None);
        step(&mut p, &mut |p| {
            let at = Anchor::Free(room.at);
            tag = Some(p.note("{room} {area}", at, Some(host)));
            worded = Some(p.note("SEE {room}", at, Some(host)));
        });
        let (tag, worded) = (tag.unwrap(), worded.unwrap());
        step(&mut p, &mut |p| {
            let at = V(700.0, 300.0);
            p.doc.set_room(id, Room { at, ..room.clone() });
        });
        let tip = p.leaders(tag).unwrap()[0].leader.to;
        assert_eq!(tip, Anchor::Free(V(700.0, 300.0)));
        step(&mut p, &mut |p| p.doc.remove_room(id));
        assert_eq!(p.doc.room(RoomId(id.0)), None);
        assert!(p.leaders(tag).is_none(), "it said nothing else");
        assert_eq!(p.leaders(worded).unwrap()[0].host, None);
        assert!(history.undo(&mut p.doc));
        assert_eq!(p.doc.room(id).unwrap().name, "Kitchen");
        assert_eq!(p.leaders(tag).unwrap()[0].host, Some(host));
    }
}
