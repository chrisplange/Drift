//! Rooms in a file (54.7).

use drift_core::{DVec2, Room, RoomId};
use serde::{Deserialize, Serialize};

use crate::LoadError;

/// A room: a point, and what the area round it is called. Its area isn't written: it is found
/// from the walls and lines.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct RoomRecord {
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    number: String,
    at: [f64; 2],
    /// Drawn lines bound it too, not only walls.
    #[serde(default, skip_serializing_if = "crate::preds::is_false")]
    lines: bool,
}

pub(crate) fn room_record((id, r): (RoomId, &Room)) -> RoomRecord {
    RoomRecord {
        id: id.to_string(),
        name: r.name.clone(),
        number: r.number.clone(),
        at: r.at.to_array(),
        lines: r.lines,
    }
}

pub(crate) fn parse_room(r: RoomRecord) -> Result<(RoomId, Room), LoadError> {
    let id = crate::parse_prefixed(&r.id, 'h')?;
    if id >= u32::MAX / 2 {
        return Err(LoadError::BadId(r.id));
    }
    let at = DVec2::from_array(r.at);
    if !at.is_finite() {
        return Err(LoadError::NonFinite(r.id));
    }
    let room = Room {
        name: r.name,
        number: r.number,
        at,
        lines: r.lines,
    };
    Ok((RoomId(id), room))
}
