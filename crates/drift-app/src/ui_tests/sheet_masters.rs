//! Title block masters (#805): chosen in Sheet setup, kept in Drawing settings, and their guides on
//! the sheet.

use drift_core::{Sheet, SheetId, SheetMaster, SheetMasterId, TitleBlock};
use egui_kittest::kittest::{NodeT, Queryable};

use super::sheet_annotations::{TALL, V, click, depth, drag, on_paper, secondary_click};
use super::*;
use crate::sheet_notes::tests::{Plan, plan};

/// The plan on its sheet and two sheets more, in a tall window; the plan's sheet is on the canvas.
fn office() -> Option<(Harness<'static, DriftApp>, Plan, [SheetId; 3])> {
    let mut p = plan();
    let mut more = ["A-102", "A-103"].map(|n| {
        let mut s = Sheet::new(n);
        s.fields.number = n.into();
        Some(p.ed.doc.add_sheet(s))
    });
    let ids = [p.sheet, more[0].take()?, more[1].take()?];
    let mut h = harness_sized(1280.0, TALL)?;
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    whole_view(&mut h);
    h.run();
    Some((h, p, ids))
}

fn sheet(h: &Harness<'_, DriftApp>, id: SheetId) -> Sheet {
    h.state().drawing.editor.doc.sheet(id).unwrap().clone()
}

/// A master with title block `t` and `x` guides, which `sheets` follow.
fn master(
    h: &mut Harness<'_, DriftApp>,
    t: TitleBlock,
    x: &[f64],
    sheets: &[SheetId],
) -> SheetMasterId {
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut from = Sheet::new("");
    from.set_title_block(t);
    let mut m = SheetMaster::of("Studio", &from);
    m.guides.x = x.to_vec();
    let id = doc.add_sheet_master(m).unwrap();
    for s in sheets {
        let mut sheet = doc.sheet(*s).unwrap().clone();
        sheet.master = Some(id);
        doc.set_sheet(*s, sheet);
    }
    h.run();
    id
}

fn setup(h: &mut Harness<'_, DriftApp>, id: SheetId) {
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, id);
    h.run();
    h.run();
}

fn undo(h: &mut Harness<'_, DriftApp>) {
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Undo);
    h.run();
}

/// The menu on the row called `row`.
fn menu<'a>(h: &'a Harness<'_, DriftApp>, row: &str) -> egui_kittest::Node<'a> {
    let y = h.get_by_label(row).rect().center().y;
    h.query_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.rect().y_range().contains(y))
        .expect("a menu on the row")
}

#[test]
fn picking_a_master_for_a_sheet_swaps_its_title_block() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[], &[]);
    let was = sheet(&h, ids[0]);
    assert_ne!(was.title_block, TitleBlock::Iso);
    setup(&mut h, ids[0]);
    let steps = depth(&h);
    menu(&h, "Master").click();
    h.run();
    h.get_by_label("Studio").click();
    h.run();
    h.run();
    let now = sheet(&h, ids[0]);
    assert_eq!((now.master, now.title_block), (Some(id), TitleBlock::Iso));
    assert_eq!(depth(&h), steps + 1);
    assert!(menu(&h, "Style").accesskit_node().is_disabled());
    save_png("drift_ui_sheet_master_row.png", &mut h);
    // The rest of the window goes on, and leaves the link alone.
    super::sheet_setup::focus_row(&mut h, "Company");
    h.event(egui::Event::Text("Ours".into()));
    h.run();
    let now = sheet(&h, ids[0]);
    assert_eq!(
        (now.master, now.fields.company.as_str()),
        (Some(id), "Ours")
    );
    undo(&mut h);
    undo(&mut h);
    let now = sheet(&h, ids[0]);
    assert_eq!((now.master, now.title_block), (None, was.title_block));
}

#[test]
fn a_master_is_made_from_a_sheet_which_follows_it() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let was = sheet(&h, ids[0]);
    setup(&mut h, ids[0]);
    let steps = depth(&h);
    menu(&h, "Master").click();
    h.run();
    h.get_by_label("New master name").focus();
    h.run();
    h.event(egui::Event::Text("Office".into()));
    h.run();
    h.get_by_label("Add master").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let (id, m) = doc.sheet_masters().iter().next().expect("a master");
    assert_eq!(
        (m.name.as_str(), m.title_block),
        ("Office", was.title_block)
    );
    assert_eq!(doc.sheets_on_master(*id), [ids[0]]);
    assert_eq!(depth(&h), steps + 1);
}

#[test]
fn two_sheets_take_a_master_together() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[], &ids[..1]);
    h.state_mut().drawing.sheets_list.picked = ids[..2].iter().copied().collect();
    h.state_mut().drawing.sheets_list.setup = true;
    h.state_mut().show_sheet_setup = true;
    h.run();
    h.run();
    assert_eq!(menu(&h, "Master").value().as_deref(), Some("Mixed"));
    assert!(menu(&h, "Style").accesskit_node().is_disabled());
    let steps = depth(&h);
    menu(&h, "Master").click();
    h.run();
    h.get_by_label("Studio").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheets_on_master(id), ids[..2]);
    assert_eq!(depth(&h), steps + 1);
}

#[test]
fn applying_the_editor_on_a_linked_sheet_changes_all_of_them_in_one_step() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[], &ids[..2]);
    h.state_mut().edit_title_block(ids[0]);
    h.run();
    h.get_by_label("Master Studio · 2 sheets");
    let e = h.state_mut().drawing.title_block_editor.as_mut().unwrap();
    e.template.name = "Ours".into();
    h.run();
    let steps = depth(&h);
    h.get_by_label("Apply").click();
    h.run();
    h.run();
    let name = |h: &Harness<'_, DriftApp>, i: usize| {
        let s = sheet(h, ids[i]);
        (s.master, s.template().map(|t| t.name.clone()))
    };
    for i in [0, 1] {
        assert_eq!(name(&h, i), (Some(id), Some("Ours".to_owned())));
    }
    assert_eq!(name(&h, 2), (None, None));
    assert_eq!(depth(&h), steps + 1);
    undo(&mut h);
    assert_eq!(name(&h, 1), (Some(id), None));
    assert_eq!(
        h.state().current_sheet(),
        Some(ids[0]),
        "the same sheet shown"
    );

    // One opened for a sheet of its own, which is then given a master, takes it off again and says so.
    h.state_mut().edit_title_block(ids[2]);
    h.run();
    let e = h.state_mut().drawing.title_block_editor.as_mut().unwrap();
    e.template.name = "Mine".into();
    let mut s = sheet(&h, ids[2]);
    s.master = Some(id);
    h.state_mut().drawing.editor.doc.set_sheet(ids[2], s);
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    assert_eq!(name(&h, 2), (None, Some("Mine".to_owned())));
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        said.as_deref(),
        Some("A-103  A-103 no longer follows master Studio")
    );
}

#[test]
fn a_new_sheet_follows_the_last_ones_master_and_paper() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[], &ids[2..]);
    let mut last = sheet(&h, ids[2]);
    (last.paper, last.portrait) = (drift_core::PaperSize::A1, true);
    h.state_mut().drawing.editor.doc.set_sheet(ids[2], last);
    let new = h.state_mut().add_sheet();
    let s = sheet(&h, new);
    assert_eq!((s.master, s.title_block), (Some(id), TitleBlock::Iso));
    assert_eq!((s.paper, s.portrait), (drift_core::PaperSize::A1, true));
}

#[test]
fn loading_a_file_on_a_linked_sheet_changes_its_master() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[], &ids[..2]);
    let project = h.state().drawing.editor.doc.project().clone();
    let mut t = drift_draft::sheet::builtin_template(&sheet(&h, ids[2]), &project).unwrap();
    t.name = "Loaded".into();
    let text = drift_io::title_blocks::save_title_block(&t, None);
    let steps = depth(&h);
    let starts = h.state().new_drawing.title_block.clone();
    let said = h.state_mut().load_title_block(&text).unwrap();
    assert_eq!(
        said,
        "Loaded is now master Studio's title block, on its 2 sheets"
    );
    for i in [0, 1] {
        let s = sheet(&h, ids[i]);
        assert_eq!(
            (s.master, s.template().unwrap().name.as_str()),
            (Some(id), "Loaded")
        );
    }
    assert_eq!(depth(&h), steps + 1);
    assert_eq!(h.state().new_drawing.title_block, starts);
}

#[test]
fn guides_typed_in_a_list_are_one_undo_step() {
    let Some((mut h, _, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::Iso, &[30.0], &ids[..1]);
    h.state_mut().drawing.open_master = Some(id);
    let ctx = h.ctx.clone();
    h.state_mut()
        .open_drawing_settings_at(&ctx, crate::app::start_ui::DrawingPage::Sheets);
    h.run();
    h.run();
    let steps = depth(&h);
    let typed = |h: &mut Harness<'_, DriftApp>, text: &str| {
        let field = |h: &Harness<'_, DriftApp>| {
            let all = h.query_all_by_label("Vertical guides");
            all.filter(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
                .count()
        };
        assert_eq!(field(h), 1);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Vertical guides")
            .focus();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text(text.into()));
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
        h.run();
    };
    typed(&mut h, "210, 30, 12.5");
    let guides = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet_master(id).unwrap().guides.x.clone()
    };
    assert_eq!(guides(&h), [12.5, 30.0, 210.0]);
    assert_eq!(depth(&h), steps + 1);
    save_png("drift_ui_sheet_masters_list.png", &mut h);
    typed(&mut h, "210, x");
    assert_eq!(guides(&h), [12.5, 30.0, 210.0]);
    assert_eq!(depth(&h), steps + 1);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("\"x\" isn't a length"));
}

#[test]
fn a_guide_added_from_the_paper_menu_snaps_a_dragged_view() {
    let Some((mut h, p, ids)) = office() else {
        return;
    };
    let id = master(&mut h, TitleBlock::None, &[], &ids[..1]);
    let steps = depth(&h);
    // (Hidden, they show once one is added; and that is what is said.)
    h.state_mut().show_sheet_guides = false;
    h.run();
    h.run();
    let at = on_paper(&h, V(330.2, 40.0));
    secondary_click(&mut h, at);
    assert!(h.query_by_label("Remove guide").is_none());
    h.get_by_label("Add vertical guide").click();
    h.run();
    h.run();
    let guides = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet_master(id).unwrap().guides.clone()
    };
    assert_eq!(guides(&h).x, [330.0]);
    assert_eq!(depth(&h), steps + 1);
    assert!(h.state().show_sheet_guides);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        said.as_deref(),
        Some("Guide added to master Studio, on 1 sheet")
    );
    save_png("drift_ui_sheet_guides.png", &mut h);
    // The view's right edge comes to it.
    let frame = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.placed_views(doc.sheet(p.sheet).unwrap())[0]
            .frame
            .bounds()
    };
    let grab = |h: &Harness<'_, DriftApp>| {
        let b = frame(h);
        V(b.min.x + 0.3 * b.size().x, b.min.y)
    };
    let from = on_paper(&h, grab(&h));
    click(&mut h, from);
    let by = 330.0 - frame(&h).max.x;
    let to = on_paper(&h, grab(&h) + V(by - 0.6, 3.0));
    drag(&mut h, from, to);
    assert!((frame(&h).max.x - 330.0).abs() < 1e-6, "{:?}", frame(&h));
    // Hidden, they are neither seen nor snapped to.
    undo(&mut h);
    h.state_mut().show_sheet_guides = false;
    h.run();
    let from = on_paper(&h, grab(&h));
    let to = on_paper(&h, grab(&h) + V(by - 0.6, 3.0));
    drag(&mut h, from, to);
    assert!((frame(&h).max.x - 330.0).abs() > 0.1, "{:?}", frame(&h));
    undo(&mut h);
    h.state_mut().show_sheet_guides = true;
    h.run();
    let at = on_paper(&h, V(330.0, 40.0));
    secondary_click(&mut h, at);
    h.get_by_label("Remove guide").click();
    h.run();
    assert!(guides(&h).is_empty());
}

#[test]
fn guides_are_never_on_the_page_and_read_on_both_papers() {
    let mut p = plan();
    let plain = format!("{:?}", p.page(p.sheet));
    let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
    let mut m = SheetMaster::of("Studio", &s);
    m.guides.x = vec![100.0];
    s.master = Some(p.ed.doc.add_sheet_master(m).unwrap());
    p.ed.doc.set_sheet(p.sheet, s);
    assert_eq!(format!("{:?}", p.page(p.sheet)), plain);
    let light = |c: egui::Color32| {
        let one = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * one(c.r()) + 0.7152 * one(c.g()) + 0.0722 * one(c.b())
    };
    for dark in [false, true] {
        let paper = light(crate::sheet_paper::shown(drift_core::Rgb([0xff; 3]), dark));
        let guide = light(crate::app::sheet_masters_ui::GUIDE);
        let contrast = (paper.max(guide) + 0.05) / (paper.min(guide) + 0.05);
        assert!(contrast >= 3.0, "{contrast} (dark: {dark})");
    }
}
