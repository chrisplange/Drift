//! A project as text, for saving and opening: JSON.
//!
//! The file is `{"drift_rooms": 1, "project": { ... }}`: the number is the format's version,
//! so a later program can tell an older file, and this one refuses a newer one instead of
//! misreading it.

use serde::{Deserialize, Serialize};

use crate::Project;

/// The version of the format [`to_json`] writes.
pub const VERSION: u32 = 1;

#[derive(Serialize)]
struct Out<'a> {
    drift_rooms: u32,
    project: &'a Project,
}

#[derive(Deserialize)]
struct In {
    drift_rooms: u32,
    project: Project,
}

/// The project as JSON (indented, keys in a fixed order: the same project is the same text).
/// A length that isn't a number is written as `null`, which [`from_json`] refuses.
pub fn to_json(p: &Project) -> String {
    let out = Out {
        drift_rooms: VERSION,
        project: p,
    };
    // (Every key of the model is a string or a number: this cannot fail.)
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

/// The project in a file's text. `Err` says what is wrong with it, for showing to the user.
pub fn from_json(text: &str) -> Result<Project, String> {
    let file: In = serde_json::from_str(text).map_err(|e| {
        // Not a Drift Rooms file at all, or one that is damaged: say which.
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(v) if v.get("drift_rooms").is_none() => "This isn't a Drift Rooms file.".to_owned(),
            _ => format!("The file can't be read: {e}."),
        }
    })?;
    if file.drift_rooms > VERSION {
        return Err(format!(
            "The file was saved by a newer Drift Rooms (format {}; this one reads up to {VERSION}).",
            file.drift_rooms
        ));
    }
    Ok(file.project)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use glam::DVec2;

    use super::*;
    use crate::{
        Band, FaceId, Finish, FinishKind, Head, Host, Item, Opening, OpeningKind, Placed, Sheet,
        SheetId, Side, Tile, TilePattern, ViewNotes, ViewRef, WallScheme, graph,
    };

    /// A project with one of everything the model can hold.
    fn full() -> Project {
        let mut p = Project::default();
        p.settings.project = "Sample".into();
        p.settings.office = "An Office".into();
        p.settings.drawn_by = "AB".into();
        p.finishes.insert(
            "T-11".into(),
            Finish {
                kind: FinishKind::Tile,
                description: "3x6 white ceramic".into(),
                location: "Walls".into(),
                color: "#F2F2EE".into(),
                tile: Some(Tile {
                    w: 6.0,
                    h: 3.0,
                    joint: 0.125,
                    pattern: TilePattern::Brick,
                }),
                brand: String::new(),
                product: "Subway".into(),
                color_name: "White".into(),
                sheen: "Gloss".into(),
                material: "Ceramic".into(),
                sku: "X-1".into(),
            },
        );
        let room = graph::add_room_rect(&mut p, DVec2::new(0.0, 0.0), DVec2::new(90.0, 96.5))
            .expect("a room");
        graph::add_room_rect(
            &mut p,
            DVec2::new(90.0 + 4.875, 0.0),
            DVec2::new(160.0, 96.5),
        );
        let wall = *p.walls.keys().next().expect("a wall");
        let face = FaceId {
            wall,
            side: Side::Left,
        };
        {
            let r = p.rooms.get_mut(&room).expect("the room");
            r.name = "Toilet \"A\"".into();
            r.number = "101".into();
            r.floor_finish = Some("T-8".into());
            r.walls = WallScheme {
                base: Some(Band {
                    height: 12.0,
                    finish: "T-8".into(),
                }),
                wainscot: Some(Band {
                    height: 45.0,
                    finish: "T-11".into(),
                }),
                cap: Some("TR-2".into()),
                field: "WC-4".into(),
                crown: None,
            };
            let own = WallScheme {
                base: None,
                wainscot: None,
                cap: None,
                field: "PT-9".into(),
                crown: None,
            };
            r.faces.insert(crate::face_key(face), own);
        }
        graph::add_opening(
            &mut p,
            Opening {
                wall,
                center: 40.0,
                width: 36.0,
                height: 84.0,
                sill: 0.0,
                kind: OpeningKind::Door,
                head: Head::Arch,
                hinge_at_a: true,
                swing: Side::Right,
                casing: 2.0,
                finish: Some("PT-10".into()),
                mark: "101".into(),
            },
        );
        graph::add_item(
            &mut p,
            Item {
                kind: "grab_bar".into(),
                host: Host::Wall {
                    face,
                    along: 30.25,
                    z: 34.5,
                },
                sizes: BTreeMap::from([("length".to_owned(), 42.0)]),
                code: "HW-4".into(),
                finish: None,
            },
        );
        graph::add_item(
            &mut p,
            Item {
                kind: "table".into(),
                host: Host::Floor {
                    at: DVec2::new(120.0, 40.0),
                    angle: 30.0,
                    z: 0.0,
                },
                sizes: BTreeMap::new(),
                code: String::new(),
                finish: Some("WD-1".into()),
            },
        );
        let id = SheetId(p.next_id());
        p.sheets.insert(
            id,
            Sheet {
                number: "A-501".into(),
                title: "Room elevations".into(),
                size: DVec2::new(36.0, 24.0),
                views: vec![
                    Placed {
                        view: ViewRef::Elevation { room, dir: 90 },
                        scale: 24.0,
                        at: DVec2::new(3.0, 12.5),
                        number: "1".into(),
                        title: "View 1".into(),
                    },
                    Placed {
                        view: ViewRef::Plan,
                        scale: 48.0,
                        at: DVec2::new(20.0, 3.0),
                        number: "5".into(),
                        title: "Plan".into(),
                    },
                    Placed {
                        view: ViewRef::FinishSchedule,
                        scale: 1.0,
                        at: DVec2::new(26.0, 16.0),
                        number: String::new(),
                        title: "Finishes".into(),
                    },
                ],
            },
        );
        p.notes.insert(
            "plan".into(),
            ViewNotes {
                hidden: vec!["tag:i7:0".into()],
                moved: BTreeMap::from([("dim:width:r3".to_owned(), [1.5, -2.25])]),
            },
        );
        p
    }

    #[test]
    fn a_project_comes_back_from_its_json_as_it_was() {
        let p = full();
        assert!(p.walls.len() >= 7 && p.rooms.len() == 2 && p.openings.len() == 1);
        let text = to_json(&p);
        assert_eq!(from_json(&text).expect("it reads back"), p);
        // And the text is the same again: nothing is lost or reordered on the way.
        assert_eq!(to_json(&from_json(&text).unwrap()), text);
        // Lengths keep every bit.
        let mut q = p.clone();
        let n = *q.nodes.keys().next().unwrap();
        q.nodes.get_mut(&n).unwrap().at = DVec2::new(0.1 + 0.2, -1.0 / 3.0);
        assert_eq!(from_json(&to_json(&q)).unwrap(), q);
    }

    #[test]
    fn an_empty_project_round_trips_and_says_its_version() {
        let p = Project::default();
        let text = to_json(&p);
        assert!(text.contains("\"drift_rooms\": 1"));
        assert_eq!(from_json(&text).unwrap(), p);
    }

    #[test]
    fn a_file_that_is_not_one_is_refused_with_a_reason() {
        for bad in ["", "{", "[]", "42", "{\"project\": {}}", "not json"] {
            assert!(from_json(bad).is_err(), "{bad:?}");
        }
        let other = from_json("{\"name\": \"something else\"}").unwrap_err();
        assert!(other.contains("isn't a Drift Rooms file"), "{other}");
        // A project missing what it must have.
        let broken = from_json("{\"drift_rooms\": 1, \"project\": {\"walls\": 3}}").unwrap_err();
        assert!(broken.contains("can't be read"), "{broken}");
        // A newer format is not guessed at.
        let newer =
            to_json(&Project::default()).replace("\"drift_rooms\": 1", "\"drift_rooms\": 2");
        let e = from_json(&newer).unwrap_err();
        assert!(e.contains("newer"), "{e}");
    }

    #[test]
    fn a_length_that_is_not_a_number_does_not_read_back_as_one() {
        let mut p = full();
        p.settings.ceiling = f64::NAN;
        let text = to_json(&p);
        assert!(from_json(&text).is_err());
    }

    #[test]
    fn fields_a_later_version_adds_may_be_missing() {
        // What `#[serde(default)]` promises: a file without the notes still opens.
        let p = full();
        let mut v: serde_json::Value = serde_json::from_str(&to_json(&p)).unwrap();
        v["project"].as_object_mut().unwrap().remove("notes");
        let q = from_json(&v.to_string()).unwrap();
        assert!(q.notes.is_empty());
        assert_eq!(q.walls, p.walls);
    }
}
