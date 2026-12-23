//! Linked views in `.drift` files: the `linked_views` and `links` tables (format 54). The
//! guides links made are ordinary construction lines, so a file opens without making any.
//!
//! What a link follows is written as a string, by what lasts (never the id of something
//! generated):
//!
//! - `point:e12`, a sketch point;
//! - `jamb:o2.1.left`, opening o2's far jamb at its wall's left face;
//! - `edge:e5.right`, the edge of circle, arc or ellipse e5 to the looker's right;
//! - `vertex:x3.e4>`, the point offset x3 made opposite point e4 of its source, where the
//!   piece leaving it starts (`<`: where the piece arriving there ends);
//! - `pair:END|END`, `pairb:END|END`, `own:END+` (or `-`) and `node:END`, a wall's corner,
//!   as `walls.rs` writes one but for its ends: `e7@start:e1>` is the end of centreline curve
//!   e7 that starts at point e1, leaving forwards. A station is `start:POINT`, `end:POINT`,
//!   `tee:POINT.N` (end N, 0 or 1, of the wall that ends at the point) or `x:CURVE.N` (the
//!   Nth crossing of that centreline curve).

use std::collections::HashSet;

use drift_core::{
    AnnotationId, CornerAt, Dir, Document, EntityKind, GuideMade, LastingEnd, LastingStation, Link,
    LinkId, LinkSource, LinkedView, LinkedViewId, OffsetId, OpeningId, ViewPlace, ViewRange,
    WallFace,
};
use serde::{Deserialize, Serialize};

use crate::{LoadError, Maker, parse_id, parse_prefixed, preds::is_false, take_made};

#[derive(Debug, Serialize, Deserialize)]
struct PlaceRecord {
    at: [f64; 2],
    /// The unit direction guides are spaced along.
    along: [f64; 2],
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LinkedViewRecord {
    id: String,
    from: PlaceRecord,
    to: PlaceRecord,
    reach: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<String>,
    near: f64,
    depth: f64,
    crop: [f64; 2],
    #[serde(default, skip_serializing_if = "is_false")]
    auto: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LinkRecord {
    id: String,
    view: String,
    source: String,
    #[serde(default, skip_serializing_if = "is_false")]
    auto: bool,
    /// The guide: its line, and its points at the start and end of the view's reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guide: Option<[String; 3]>,
}

// ----- Sources as strings ---------------------------------------------------------------------

fn dir(d: Dir) -> char {
    match d {
        Dir::Fwd => '>',
        Dir::Back => '<',
    }
}

fn end(e: &LastingEnd) -> String {
    let at = match e.at {
        LastingStation::Start(p) => format!("start:{p}"),
        LastingStation::End(p) => format!("end:{p}"),
        LastingStation::Tee { point, n } => format!("tee:{point}.{n}"),
        LastingStation::Cross { curve, n } => format!("x:{curve}.{n}"),
    };
    format!("{}@{at}{}", e.curve, dir(e.dir))
}

fn source(s: &LinkSource) -> String {
    let side = |left: bool| if left { "left" } else { "right" };
    match s {
        LinkSource::Point(p) => format!("point:{p}"),
        LinkSource::Jamb { opening, n, face } => {
            format!("jamb:{opening}.{n}.{}", side(*face == WallFace::Left))
        }
        LinkSource::Edge { curve, right } => format!("edge:{curve}.{}", side(!right)),
        LinkSource::OffsetVertex {
            offset,
            at,
            leaving,
        } => format!("vertex:{offset}.{at}{}", if *leaving { '>' } else { '<' }),
        LinkSource::Corner(CornerAt::Pair { a, b, second }) => {
            let kind = if *second { "pairb" } else { "pair" };
            format!("{kind}:{}|{}", end(a), end(b))
        }
        LinkSource::Corner(CornerAt::Own { end: e, ccw }) => {
            format!("own:{}{}", end(e), if *ccw { '+' } else { '-' })
        }
        LinkSource::Corner(CornerAt::Node(e)) => format!("node:{}", end(e)),
    }
}

/// `s` less its last character, which is `yes` (true) or `no` (false).
fn flag(s: &str, yes: char, no: char) -> Option<(&str, bool)> {
    s.strip_suffix(yes)
        .map(|s| (s, true))
        .or_else(|| s.strip_suffix(no).map(|s| (s, false)))
}

fn parse_left(s: &str) -> Option<bool> {
    match s {
        "left" => Some(true),
        "right" => Some(false),
        _ => None,
    }
}

/// An end of a wall or a jamb: 0 or 1.
fn parse_which(s: &str) -> Option<u8> {
    s.parse().ok().filter(|n| *n < 2)
}

fn parse_end(s: &str) -> Option<LastingEnd> {
    let (s, forward) = flag(s, '>', '<')?;
    let (curve, at) = s.split_once('@')?;
    let (kind, of) = at.split_once(':')?;
    let numbered = || of.split_once('.');
    Some(LastingEnd {
        curve: parse_id(curve).ok()?,
        at: match kind {
            "start" => LastingStation::Start(parse_id(of).ok()?),
            "end" => LastingStation::End(parse_id(of).ok()?),
            "tee" => {
                let (point, n) = numbered()?;
                LastingStation::Tee {
                    point: parse_id(point).ok()?,
                    n: parse_which(n)?,
                }
            }
            "x" => {
                let (curve, n) = numbered()?;
                LastingStation::Cross {
                    curve: parse_id(curve).ok()?,
                    n: n.parse().ok()?,
                }
            }
            _ => return None,
        },
        dir: if forward { Dir::Fwd } else { Dir::Back },
    })
}

fn parse_source(s: &str) -> Option<LinkSource> {
    let (kind, rest) = s.split_once(':')?;
    let pair = |second| {
        let (a, b) = rest.split_once('|')?;
        Some(LinkSource::Corner(CornerAt::Pair {
            a: parse_end(a)?,
            b: parse_end(b)?,
            second,
        }))
    };
    Some(match kind {
        "point" => LinkSource::Point(parse_id(rest).ok()?),
        "jamb" => {
            let (opening, rest) = rest.split_once('.')?;
            let (n, face) = rest.split_once('.')?;
            LinkSource::Jamb {
                opening: OpeningId(parse_prefixed(opening, 'o').ok()?),
                n: parse_which(n)?,
                face: if parse_left(face)? {
                    WallFace::Left
                } else {
                    WallFace::Right
                },
            }
        }
        "edge" => {
            let (curve, side) = rest.split_once('.')?;
            LinkSource::Edge {
                curve: parse_id(curve).ok()?,
                right: !parse_left(side)?,
            }
        }
        "vertex" => {
            let (rest, leaving) = flag(rest, '>', '<')?;
            let (offset, at) = rest.split_once('.')?;
            LinkSource::OffsetVertex {
                offset: OffsetId(parse_prefixed(offset, 'x').ok()?),
                at: parse_id(at).ok()?,
                leaving,
            }
        }
        "pair" => pair(false)?,
        "pairb" => pair(true)?,
        "own" => {
            let (rest, ccw) = flag(rest, '+', '-')?;
            LinkSource::Corner(CornerAt::Own {
                end: parse_end(rest)?,
                ccw,
            })
        }
        "node" => LinkSource::Corner(CornerAt::Node(parse_end(rest)?)),
        _ => return None,
    })
}

// ----- Writing --------------------------------------------------------------------------------

pub(crate) fn linked_view_record(id: LinkedViewId, v: &LinkedView) -> LinkedViewRecord {
    let place = |p: ViewPlace| PlaceRecord {
        at: p.at.to_array(),
        along: p.along.to_array(),
    };
    LinkedViewRecord {
        id: id.to_string(),
        from: place(v.from),
        to: place(v.to),
        reach: v.reach,
        mark: v.mark.map(|m| m.to_string()),
        near: v.range.near,
        depth: v.range.depth,
        crop: v.range.crop,
        auto: v.auto,
    }
}

pub(crate) fn link_record(id: LinkId, l: &Link) -> LinkRecord {
    LinkRecord {
        id: id.to_string(),
        view: l.view.to_string(),
        source: source(&l.source),
        auto: l.auto,
        guide: l.made.map(|g| [g.line, g.a, g.b].map(|e| e.to_string())),
    }
}

// ----- Reading --------------------------------------------------------------------------------

/// How an error names a link and the guide it made.
const LINKS: Maker = Maker {
    many: "links",
    curve: "a link's guide",
    point: "a guide's end",
};

/// Read the linked views and their links into `doc`, after everything they name. A source
/// that is gone is no fault (its guide is broken, and says so); what only a hand edit could
/// make (a guide that isn't a line or is something else's, a link that follows a guide) is refused.
pub(crate) fn insert_all(
    doc: &mut Document,
    views: Vec<LinkedViewRecord>,
    links: Vec<LinkRecord>,
) -> Result<(), LoadError> {
    let view_id = |s: &str| parse_prefixed(s, 'z').map(LinkedViewId);
    for r in views {
        let id = view_id(&r.id)?;
        if doc.linked_view(id).is_some() {
            return Err(LoadError::DuplicateId(r.id));
        }
        let mark = match &r.mark {
            Some(m) => Some(AnnotationId(parse_prefixed(m, 'n')?)),
            None => None,
        };
        let place = |p: PlaceRecord| ViewPlace {
            at: p.at.into(),
            along: p.along.into(),
        };
        let v = LinkedView {
            from: place(r.from),
            to: place(r.to),
            reach: r.reach,
            mark,
            range: ViewRange {
                near: r.near,
                depth: r.depth,
                crop: r.crop,
            },
            auto: r.auto,
        };
        doc.insert_linked_view(id, v).map_err(LoadError::Document)?;
    }
    if links.is_empty() {
        return Ok(());
    }
    let mut seen: HashSet<_> = doc.generated_entities();
    let mut named = Vec::new();
    for r in links {
        let id = LinkId(parse_prefixed(&r.id, 'y')?);
        if doc.link(id).is_some() {
            return Err(LoadError::DuplicateId(r.id));
        }
        let Some(source) = parse_source(&r.source) else {
            return Err(LoadError::InvalidField {
                id: r.id,
                field: "source",
            });
        };
        named.extend(source.entities().iter().map(|e| e.to_string()));
        match source {
            LinkSource::Jamb { opening, .. } => named.push(opening.to_string()),
            LinkSource::OffsetVertex { offset, .. } => named.push(offset.to_string()),
            _ => {}
        }
        // (A guide whose line is gone is made again on opening. One whose line runs between
        // other points is that line still: a file must never fail to open for that.)
        let made = match &r.guide {
            Some([line, a, b]) => {
                let (a, b) = (parse_id(a)?, parse_id(b)?);
                match take_made(doc, &mut seen, &LINKS, line, false)? {
                    Some(line) => {
                        let guide = GuideMade { line, a, b };
                        Some(match doc.get(line).map(|e| e.kind) {
                            Some(EntityKind::Line { a, b }) => {
                                for end in [a, b] {
                                    take_made(doc, &mut seen, &LINKS, &end.to_string(), true)?;
                                }
                                guide.on(a, b)
                            }
                            _ => guide,
                        })
                    }
                    None => None,
                }
            }
            None => None,
        };
        let link = Link {
            view: view_id(&r.view)?,
            source,
            auto: r.auto,
            made,
        };
        doc.insert_link(id, link).map_err(LoadError::Document)?;
    }
    // (Each link was checked against the guides read before it.)
    let guides = doc.constants();
    let follows_guide = |l: &Link| l.source.entities().iter().any(|e| guides.contains(e));
    if let Some((id, _)) = doc.links().find(|(_, l)| follows_guide(l)) {
        return Err(LoadError::InvalidField {
            id: id.to_string(),
            field: "source",
        });
    }
    // A source that is gone stays gone: nothing made from now on may take its id, or its
    // guide would follow that.
    doc.reserve_ids(named.iter().map(String::as_str));
    Ok(())
}

#[cfg(test)]
mod tests {
    use drift_core::EntityId;

    use super::*;

    #[test]
    fn sources_read_back_as_written() {
        let e = EntityId;
        let start = LastingEnd {
            curve: e(7),
            at: LastingStation::Start(e(1)),
            dir: Dir::Fwd,
        };
        let with = |at, dir| LastingEnd {
            curve: e(8),
            at,
            dir,
        };
        let pair = |b, second| {
            LinkSource::Corner(CornerAt::Pair {
                a: start,
                b,
                second,
            })
        };
        let cases = [
            (LinkSource::Point(e(12)), "point:e12"),
            (
                LinkSource::Jamb {
                    opening: OpeningId(2),
                    n: 1,
                    face: WallFace::Left,
                },
                "jamb:o2.1.left",
            ),
            (
                LinkSource::Jamb {
                    opening: OpeningId(2),
                    n: 0,
                    face: WallFace::Right,
                },
                "jamb:o2.0.right",
            ),
            (
                LinkSource::Edge {
                    curve: e(5),
                    right: true,
                },
                "edge:e5.right",
            ),
            (
                LinkSource::Edge {
                    curve: e(5),
                    right: false,
                },
                "edge:e5.left",
            ),
            (
                LinkSource::OffsetVertex {
                    offset: OffsetId(3),
                    at: e(4),
                    leaving: true,
                },
                "vertex:x3.e4>",
            ),
            (
                LinkSource::OffsetVertex {
                    offset: OffsetId(3),
                    at: e(4),
                    leaving: false,
                },
                "vertex:x3.e4<",
            ),
            (
                pair(with(LastingStation::End(e(2)), Dir::Back), false),
                "pair:e7@start:e1>|e8@end:e2<",
            ),
            (
                pair(
                    with(LastingStation::Tee { point: e(2), n: 1 }, Dir::Fwd),
                    true,
                ),
                "pairb:e7@start:e1>|e8@tee:e2.1>",
            ),
            (
                LinkSource::Corner(CornerAt::Own {
                    end: with(LastingStation::Cross { curve: e(9), n: 1 }, Dir::Back),
                    ccw: false,
                }),
                "own:e8@x:e9.1<-",
            ),
            (
                LinkSource::Corner(CornerAt::Node(start)),
                "node:e7@start:e1>",
            ),
        ];
        for (s, text) in cases {
            assert_eq!(source(&s), text);
            assert_eq!(parse_source(text), Some(s), "{text}");
        }
    }

    /// Anything else is refused, whatever it is cut from (never a panic: `é` is two bytes).
    #[test]
    fn other_sources_are_refused() {
        for text in [
            "",
            "e12",
            "point:",
            "point:x3",
            "point:e0",
            "jamb:o2.2.left",
            "jamb:o2.1",
            "jamb:o2.1.up",
            "edge:e5",
            "vertex:x3.e4",
            "vertex:e3.e4>",
            "own:e7@start:e1>",
            "own:e7@start:e1é",
            "own:é",
            "node:e7@jamb:o2.0>",
            "node:e7@tee:e1>",
            "node:e7@tee:e1.2>",
            "pair:e7@start:e1>",
            "corner:e7@start:e1>",
        ] {
            assert_eq!(parse_source(text), None, "{text}");
        }
    }
}
