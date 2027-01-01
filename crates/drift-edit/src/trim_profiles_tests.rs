//! Square stock of any size, a picked shape as a profile, and one drawn in place.

use super::*;
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, Tool, ToolKind};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn stock(width: f64, thickness: f64) -> Stock {
    Stock { width, thickness }
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    tool.handle(Input::Hover(Pointer::new(at, 1.0)), ed);
    tool.handle(
        Input::Click(Pointer::new(at, 1.0), Modifiers::default()),
        ed,
    );
}

fn run(ed: &mut Editor, pts: &[DVec2]) -> SweepId {
    let mut tool = ToolKind::Sweep.create();
    for at in pts {
        click(ed, tool.as_mut(), *at);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.sweeps().last().unwrap().0
}

fn height(ed: &Editor, id: SweepId) -> f64 {
    let shapes = ed
        .sweep_curves(id)
        .into_iter()
        .filter_map(|c| ed.doc.shape(c));
    let b = shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()));
    b.max.y - b.min.y
}

fn metric() -> Editor {
    let mut ed = Editor::default();
    ed.doc.begin();
    ed.doc.set_units(drift_core::units::Units::default());
    ed.commit("Units");
    assert!(ed.doc.units().length.is_metric());
    ed
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

#[test]
fn stock_is_drawn_in_the_size_it_is_given() {
    let mut ed = metric();
    ed.choose_stock(stock(45.0, 18.0)).unwrap();
    assert_eq!(ed.doc.blocks().count(), 0, "only when it is used");
    let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
    near(height(&ed, id), 45.0);
    let block = ed.doc.block(ed.doc.sweep(id).unwrap().profile).unwrap();
    assert_eq!(block.name, "Stock 45 × 18");
    assert!(Stock::of(block).unwrap().same(stock(45.0, 18.0)));
    // The same size again is the same block.
    let other = run(&mut ed, &[v(0., 500.), v(1000., 500.)]);
    assert_eq!(ed.doc.blocks().count(), 1);
    // One given another size: the other keeps its own. One undo step.
    let was = ed.doc.clone();
    let steps = ed.history.recorded();
    ed.set_sweep_stock(&[other], stock(70.0, 18.0)).unwrap();
    near(height(&ed, other), 70.0);
    near(height(&ed, id), 45.0);
    assert_eq!(ed.doc.blocks().count(), 2);
    assert!(ed.history.recorded() > steps);
    // The size nothing is of any more goes.
    ed.set_sweep_stock(&[other], stock(80.0, 18.0)).unwrap();
    assert_eq!(ed.doc.blocks().count(), 2);
    ed.undo();
    near(height(&ed, other), 70.0);
    ed.undo();
    assert!(ed.doc == was);
    for bad in [0.0, -3.0, f64::NAN, f64::INFINITY] {
        assert!(ed.set_sweep_stock(&[id], stock(bad, 18.0)).is_err());
        assert!(ed.choose_stock(stock(45.0, bad)).is_err());
    }
    assert!(ed.doc == was);
}

#[test]
fn the_size_changes_on_the_run_being_drawn() {
    let mut ed = metric();
    ed.choose_stock(stock(45.0, 18.0)).unwrap();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    for w in [50.0, 55.0, 60.0] {
        ed.choose_stock(stock(w, 18.0)).unwrap();
        tool.handle(Input::Hover(Pointer::new(v(1200., 0.), 1.0)), &mut ed);
    }
    let id = ed.doc.sweeps().next().unwrap().0;
    near(height(&ed, id), 60.0);
    assert_eq!(ed.doc.blocks().count(), 1, "none left from the way there");
    ed.undo();
    assert!(!ed.doc.has_sweeps() && ed.doc.blocks().count() == 0);
}

#[test]
fn stock_too_wide_for_its_path_is_refused_and_leaves_nothing() {
    let mut ed = metric();
    ed.choose_stock(stock(20.0, 18.0)).unwrap();
    let id = run(
        &mut ed,
        &[v(0., 0.), v(100., 0.), v(100., 100.), v(0., 100.)],
    );
    let was = ed.doc.clone();
    assert!(ed.set_sweep_stock(&[id], stock(300.0, 18.0)).is_err());
    assert!(ed.doc == was);
}

fn outline(ed: &mut Editor, corners: &[DVec2]) -> Vec<EntityId> {
    ed.doc.begin();
    let p: Vec<EntityId> = corners.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = p.len();
    let lines = (0..n)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % n]).unwrap())
        .collect();
    ed.commit("Outline");
    lines
}

#[test]
fn a_picked_shape_is_a_profile() {
    let mut ed = metric();
    assert!(!ed.can_make_profile());
    let lines = outline(
        &mut ed,
        &[v(500., 40.), v(500., 60.), v(530., 52.), v(530., 40.)],
    );
    ed.selection = lines.iter().copied().collect();
    assert!(ed.can_make_profile());
    let block = ed.profile_from_picked().unwrap();
    assert!(lines.iter().all(|l| ed.doc.contains(*l)), "the shape stays");
    assert_eq!(ed.trim_profile_now(), TrimProfile::Block(block, AS_DRAWN));
    assert_eq!(ed.trim_blocks(), [block]);
    let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
    assert_eq!(ed.doc.sweep(id).unwrap().profile, block);
    near(height(&ed, id), 30.0);
    // A lone upright line has no width.
    let up = outline(&mut ed, &[v(700., 0.), v(700., 60.)]);
    ed.selection = [up[0]].into();
    let was = ed.doc.clone();
    assert!(ed.profile_from_picked().is_err());
    assert!(ed.doc == was);
}

#[test]
fn a_new_profile_is_drawn_in_place_and_its_copy_goes() {
    let mut ed = metric();
    ed.choose_stock(stock(45.0, 18.0)).unwrap();
    let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
    let whole = ed.sweep_pick_set(id);
    ed.selection = whole.clone();
    let block = ed.new_profile(&[id]).unwrap();
    let place = ed.edit_profile(block).unwrap();
    assert!(place.min.x > 1000.0, "clear of the drawing");
    assert!(ed.block_edit.is_some());
    // Its right side is pulled out.
    let scope = ed.edit_scope().unwrap();
    let right: Vec<EntityId> = (ed.doc.iter())
        .filter(|(p, e)| e.kind.is_point() && scope.contains(p))
        .map(|(p, _)| p)
        .filter(|p| (ed.doc.point(*p).unwrap().x - place.max.x).abs() < 1e-6)
        .collect();
    assert!(!right.is_empty());
    let dragged: Vec<_> = right
        .iter()
        .flat_map(|p| drift_solver::Param::point(*p))
        .collect();
    ed.doc.begin();
    assert!(ed.drag(&right, v(15.0, 0.0), &dragged));
    ed.commit("Move");
    // Saved now, there is no copy in the file.
    let saved = ed.doc_as_saved().into_owned();
    assert_eq!(saved.instances().count(), 0);
    ed.close_open_group();
    assert_eq!(ed.doc.instances().count(), 0);
    near(height(&ed, id), 60.0);
    assert_eq!(ed.selection, whole, "the trim is picked again");
    // Back in the edit with undo, and out again with redo.
    ed.undo();
    assert!(ed.block_edit.is_some() && ed.doc.instances().count() == 1);
    ed.redo();
    assert_eq!(ed.doc.instances().count(), 0);
    near(height(&ed, id), 60.0);
}

#[test]
fn a_section_deleted_to_draw_another_stays_open() {
    for draws in [true, false] {
        let mut ed = metric();
        ed.choose_stock(stock(45.0, 18.0)).unwrap();
        let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
        ed.selection = ed.sweep_pick_set(id);
        let block = ed.new_profile(&[id]).unwrap();
        let at = ed.edit_profile(block).unwrap().min;
        ed.select_all();
        ed.delete_selection();
        assert!(ed.block_edit.is_some(), "still open");
        assert!(ed.doc_as_saved().block(block).unwrap().items.len() == 4);
        if draws {
            let mut tool = ToolKind::Line.create();
            for p in [v(0., 0.), v(0., 10.), v(70., 10.), v(70., 0.)] {
                click(&mut ed, tool.as_mut(), at + p);
            }
            tool.handle(Input::Finish, &mut ed);
            // (And all of that again.)
            ed.select_all();
            ed.delete_selection();
            assert!(ed.block_edit.is_some());
            let mut tool = ToolKind::Line.create();
            for p in [v(0., 0.), v(0., 10.), v(80., 10.), v(80., 0.)] {
                click(&mut ed, tool.as_mut(), at + p);
            }
            tool.handle(Input::Finish, &mut ed);
        }
        ed.close_open_group();
        assert!(ed.block_edit.is_none() && ed.doc.instances().count() == 0);
        near(height(&ed, id), if draws { 80.0 } else { 45.0 });
        let items = &ed.doc.block(block).unwrap().items;
        assert_eq!(items.len(), if draws { 3 } else { 4 });
        // Nothing of it is left in the drawing.
        let trim = ed.sweep_pick_set(id);
        let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
        assert!(curves.into_iter().all(|(c, _)| trim.contains(&c)));
        let loose = ed
            .doc
            .iter()
            .filter(|(p, e)| e.kind.is_point() && ed.doc.users_of(*p).next().is_none());
        assert_eq!(loose.count(), 0);
    }
}

#[test]
fn a_profile_is_not_drawn_on_a_locked_or_hidden_layer() {
    for hidden in [true, false] {
        let mut ed = metric();
        let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
        let layer = ed.doc.current_layer();
        let shut = drift_core::Layer {
            locked: !hidden,
            visible: !hidden,
            ..ed.doc.layer(layer).unwrap().clone()
        };
        ed.doc.begin();
        ed.doc.set_layer(layer, shut);
        ed.commit("Shut");
        let was = ed.doc.clone();
        assert!(ed.new_profile(&[id]).is_err());
        let block = ed.doc.sweep(id).unwrap().profile;
        assert!(ed.edit_profile(block).is_none());
        assert!(ed.out.notice.take().is_some());
        assert!(ed.doc == was);
    }
}

#[test]
fn stock_is_told_by_its_name_and_size_together() {
    let mut ed = metric();
    ed.doc.begin();
    let mine = ed
        .doc
        .add_block(stock(50.0, 20.0).block("Stock tank lid".into()));
    ed.commit("Lid");
    ed.choose_stock(stock(50.0, 20.0)).unwrap();
    let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
    assert_ne!(ed.doc.sweep(id).unwrap().profile, mine);
    ed.set_sweep_profile(&[id], mine).unwrap();
    ed.set_sweep_stock(&[id], stock(60.0, 20.0)).unwrap();
    assert!(ed.doc.block(mine).is_some(), "someone's own");
    // Changed by hand, it is called what it is.
    let block = ed.doc.sweep(id).unwrap().profile;
    let to = stock(75.0, 20.0).block("Stock 60 × 20".into());
    assert_eq!(
        ed.stock_renamed(ed.doc.block(block).unwrap(), &to)
            .as_deref(),
        Some("Stock 75 × 20")
    );
}

#[test]
fn a_parametric_profile_keeps_its_types_and_a_linked_one_is_not_opened() {
    let mut ed = metric();
    // A section with its width a dimension, made a block.
    let lines = outline(&mut ed, &[v(0., 0.), v(0., 20.), v(60., 20.), v(60., 0.)]);
    ed.doc.begin();
    for (k, l) in lines.iter().enumerate() {
        let c = match k % 2 {
            0 => drift_core::Constraint::Vertical { line: *l },
            _ => drift_core::Constraint::Horizontal { line: *l },
        };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.commit("Held");
    ed.selection = lines.iter().copied().collect();
    let copy = ed.make_block_at("Section", Some(v(0., 0.))).unwrap();
    let block = ed.doc.instance(copy).unwrap().block;
    assert!(ed.doc.block(block).unwrap().sketch.is_some());
    ed.choose_trim_profile(TrimProfile::Block(block, AS_DRAWN));
    let id = run(&mut ed, &[v(0., 500.), v(1000., 500.)]);
    near(height(&ed, id), 60.0);
    ed.edit_profile(block).unwrap();
    assert_eq!(ed.doc.instances().count(), 2);
    ed.close_open_group();
    // Only the copy put there for it goes; the block is as it was.
    assert_eq!(
        ed.doc.instances().map(|(i, _)| i).collect::<Vec<_>>(),
        [copy]
    );
    assert!(ed.doc.block(block).unwrap().sketch.is_some());
    near(height(&ed, id), 60.0);
    // One that follows a file can't be changed here.
    let mut linked = ed.doc.block(block).unwrap().clone();
    linked.link = Some(drift_core::blocks::BlockLink::default());
    ed.doc.begin();
    ed.doc.set_block(block, linked);
    ed.commit("Linked");
    let was = ed.doc.clone();
    assert!(ed.edit_profile(block).is_none());
    assert!(ed.out.notice.take().is_some());
    assert!(ed.doc == was && ed.block_edit.is_none());
}
