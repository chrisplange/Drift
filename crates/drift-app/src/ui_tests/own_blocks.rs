//! The drawing's own blocks with no copy picked (#615): found by the Blocks tab's search,
//! placed from there, deleted with their copies, and purged when no copy is left.

use super::*;
use crate::commands::Command;

/// `table_block`, renamed "Plinth" (a name the library doesn't use), with its one copy
/// deleted: a block the drawing has and doesn't show.
fn unused_table(h: &mut Harness<'static, DriftApp>) -> drift_core::BlockId {
    let block = table_block(h);
    let ed = &mut h.state_mut().drawing.editor;
    let mut b = ed.doc.block(block).unwrap().clone();
    b.name = "Plinth".into();
    ed.doc.begin();
    ed.doc.set_block(block, b);
    ed.commit("Rename block");
    ed.delete_selection();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 0);
    block
}

fn found_in_blocks_tab(h: &mut Harness<'static, DriftApp>, search: &str) {
    h.state_mut().show_panel(Panel::Blocks);
    h.state_mut().block_search = search.into();
    h.run();
}

#[test]
fn a_block_with_no_copies_is_found_placed_and_purged() {
    let Some(mut h) = harness() else { return };
    let block = unused_table(&mut h);
    // With no search, the drawing's blocks aren't listed.
    h.state_mut().show_panel(Panel::Blocks);
    h.run();
    assert!(h.query_by_label("Plinth").is_none());
    found_in_blocks_tab(&mut h, "plin");
    h.get_by_label("Plinth").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    assert_eq!(h.state().drawing.editor.place_block, Some(block));
    click_world(&mut h, DVec2::ZERO);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 1);
    // Purge leaves a block with a copy alone.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::PurgeBlocks);
    h.run();
    assert!(h.state().drawing.editor.doc.block(block).is_some());
    // With its copy gone, it is purged, and undo brings it back.
    let ed = &mut h.state_mut().drawing.editor;
    ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
    ed.delete_selection();
    h.state_mut().run_command(&ctx, Command::PurgeBlocks);
    h.run();
    assert!(h.state().drawing.editor.doc.block(block).is_none());
    h.state_mut().drawing.editor.undo();
    assert!(h.state().drawing.editor.doc.block(block).is_some());
}

#[test]
fn a_found_block_with_no_copies_is_deleted_from_its_menu() {
    let Some(mut h) = harness() else { return };
    let block = unused_table(&mut h);
    found_in_blocks_tab(&mut h, "Plinth");
    h.get_by_label("Plinth").click_secondary();
    h.run();
    h.get_by_label("Delete block").click();
    h.run();
    assert!(h.state().drawing.editor.doc.block(block).is_none());
    assert_eq!(
        h.state().drawing.confirm_delete_block,
        None,
        "nothing to ask"
    );
}

#[test]
fn deleting_a_block_from_a_copy_asks_then_takes_every_copy() {
    let Some(mut h) = harness() else { return };
    let block = table_block(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.place_instance(block, DVec2::new(3000.0, 0.0), 0.0, false);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 2);
    h.get_by_label("Delete block…").click();
    h.run();
    assert_eq!(h.state().drawing.confirm_delete_block, Some(block));
    assert!(
        h.state().drawing.editor.doc.block(block).is_some(),
        "not yet"
    );
    h.get_by_label("Delete block").click();
    h.run();
    let ed = &h.state().drawing.editor;
    assert!(ed.doc.block(block).is_none());
    assert_eq!(ed.doc.instances().count(), 0);
    assert!(ed.selected_instances.is_empty());
    assert_eq!(h.state().drawing.confirm_delete_block, None);
    h.state_mut().drawing.editor.undo();
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 2);
}
