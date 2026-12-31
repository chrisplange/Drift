//! Drawing onto a layer that can't take it (#692). What a drawing tool makes goes on the
//! current layer; a locked layer's objects can't be picked and a hidden one's aren't seen,
//! so drawing there looked as if the tool did nothing. As in Illustrator, a tool that would
//! make something there doesn't start: the status bar names the layer and says why, and a
//! click on the message unlocks or shows it.

use drift_core::LayerId;
use drift_edit::tools::ToolKind;

use crate::DriftApp;

/// Whether the tool `kind` puts what it makes on the current layer.
pub(crate) fn makes_on_current_layer(kind: ToolKind) -> bool {
    kind.draws_curves()
        || matches!(
            kind,
            ToolKind::Wall
                | ToolKind::Sweep
                | ToolKind::Opening
                | ToolKind::Point
                | ToolKind::Text
                | ToolKind::Block
                | ToolKind::Fill
                | ToolKind::Grid
        )
}

/// What the status bar says when the current layer `name` is locked and/or hidden, or
/// `None` when it can be drawn on.
pub(crate) fn closed_layer_message(name: &str, locked: bool, visible: bool) -> Option<String> {
    let (why, fix) = match (locked, visible) {
        (false, true) => return None,
        (true, true) => ("locked", "unlock it"),
        (false, false) => ("hidden", "show it"),
        (true, false) => ("hidden and locked", "show and unlock it"),
    };
    Some(format!(
        "Layer “{name}” is {why}, so nothing is drawn on it. Click here to {fix}, or pick \
         another layer"
    ))
}

impl DriftApp {
    /// Before the tool in hand starts (its first click or drag on the canvas): if it would
    /// make something on the current layer and that layer is locked or hidden, it doesn't
    /// start, and the status bar says so with the offer to open the layer. True if refused.
    pub(crate) fn refuse_on_closed_layer(&mut self) -> bool {
        makes_on_current_layer(self.tool.kind())
            && !self.tool.is_busy()
            && self.closed_layer_refused()
    }

    /// If the current layer is locked or hidden, say so with the offer to open it. True if it
    /// is.
    pub(crate) fn closed_layer_refused(&mut self) -> bool {
        let doc = &self.drawing.editor.doc;
        let id = doc.current_layer();
        let Some(text) = doc
            .layer(id)
            .and_then(|l| closed_layer_message(&l.name, l.locked, l.visible))
        else {
            return false;
        };
        self.drawing.layer_offer = Some((text.clone(), id));
        self.status_error_next = Some(text);
        true
    }

    /// The message's offer taken: unlock and show layer `id`, one undo step.
    pub(crate) fn open_offered_layer(&mut self, id: LayerId) {
        self.drawing.layer_offer = None;
        let ed = &mut self.drawing.editor;
        let Some(mut layer) = ed.doc.layer(id).cloned() else {
            return;
        };
        let name = layer.name.clone();
        layer.locked = false;
        layer.visible = true;
        ed.update_layers(&[(id, layer)], "Open layer");
        self.status_next = Some(format!("Layer “{name}” can be drawn on"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_says_why_and_what_a_click_does() {
        assert_eq!(closed_layer_message("A", false, true), None);
        let m = closed_layer_message("Furniture", true, true).unwrap();
        assert!(
            m.contains("“Furniture” is locked") && m.contains("unlock it"),
            "{m}"
        );
        let m = closed_layer_message("Furniture", false, false).unwrap();
        assert!(m.contains("is hidden,") && m.contains("show it"), "{m}");
        let m = closed_layer_message("Furniture", true, false).unwrap();
        assert!(
            m.contains("hidden and locked") && m.contains("show and unlock"),
            "{m}"
        );
    }

    #[test]
    fn tools_that_make_on_the_current_layer() {
        for kind in [
            ToolKind::Line,
            ToolKind::Text,
            ToolKind::Block,
            ToolKind::Wall,
            ToolKind::Sweep,
        ] {
            assert!(makes_on_current_layer(kind), "{kind:?}");
        }
        for kind in [
            ToolKind::Select,
            ToolKind::Dimension,
            ToolKind::Trim,
            ToolKind::Offset,
        ] {
            assert!(!makes_on_current_layer(kind), "{kind:?}");
        }
    }
}
