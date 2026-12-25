//! Room: click inside an area to name it.

use super::*;

#[derive(Default)]
pub struct RoomTool {
    hover: Option<DVec2>,
}

impl Tool for RoomTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Room
    }

    fn hint(&self) -> String {
        "Click inside an area to make it a room".into()
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn wants_snap(&self) -> bool {
        false
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Hover(p) | Input::Drag(p) => self.hover = Some(p.raw),
            Input::Click(p, _) => {
                let result = match ed.repick_room {
                    Some(id) => ed.repick_room_at(id, p.raw).map(|()| id),
                    None => ed.add_room_at(p.raw, ed.room_lines),
                };
                match result {
                    Ok(id) => {
                        ed.repick_room = None;
                        select::clear_all_picks(ed);
                        ed.selected_room = Some(id);
                    }
                    Err(e) => ed.out.notice = Some(e),
                }
            }
            _ => {}
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        ed.repick_room.take().is_some()
    }

    fn overlay(&self) -> Option<Overlay> {
        self.hover.map(|at| Overlay::Room { at })
    }
}
