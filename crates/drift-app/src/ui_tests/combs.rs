//! Curvature combs on the canvas: a size in the drawing, so they zoom with their curve.

use super::*;

/// A chain of three curves, smooth at its joins but for the last, all picked.
fn curves(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let v = DVec2::new;
    let p = [
        v(0.0, 0.0),
        v(10.0, 40.0),
        v(50.0, 50.0),
        v(80.0, 30.0),
        v(110.0, 10.0),
        v(120.0, -30.0),
        v(160.0, -20.0),
        v(175.0, -16.0),
        v(200.0, 30.0),
        v(240.0, 20.0),
    ]
    .map(|q| ed.doc.add_point(q));
    let picked: Vec<_> = [0, 3, 6]
        .into_iter()
        .map(|i| {
            ed.doc
                .add_bezier(p[i], p[i + 1], p[i + 2], p[i + 3])
                .unwrap()
        })
        .collect();
    ed.commit("Curves");
    ed.selection = picked.into_iter().collect();
}

/// An arc and an ellipse beside the chain, picked with it.
fn rounds(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let v = DVec2::new;
    let [c, a, b] = [v(60.0, -70.0), v(90.0, -70.0), v(60.0, -40.0)].map(|q| ed.doc.add_point(q));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    let [c, major, minor] =
        [v(180.0, -70.0), v(220.0, -70.0), v(180.0, -50.0)].map(|q| ed.doc.add_point(q));
    let ellipse = ed.doc.add_ellipse(c, major, minor).unwrap();
    ed.commit("Rounds");
    ed.selection.extend([arc, ellipse]);
}

fn fit(h: &mut Harness<'_, DriftApp>, min: DVec2, max: DVec2) {
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds { min, max });
    h.run();
}

/// How far the comb's tallest point stands from its curve, on the screen.
fn tallest_px(h: &Harness<'_, DriftApp>) -> f64 {
    let d = &h.state().drawing;
    let px = d.view.camera.scale;
    let view = drift_edit::combs::CombView::all(px);
    d.editor
        .curvature_combs(&view)
        .strips
        .iter()
        .flatten()
        .map(|[base, tip]| base.distance(*tip) * px)
        .fold(0.0, f64::max)
}

/// How many pixels of the canvas are the comb's own colour on the dark theme (its tip line;
/// nothing else on the canvas is that purple).
fn comb_pixels(h: &mut Harness<'_, DriftApp>) -> usize {
    let image = h.render().expect("render");
    image
        .pixels()
        .filter(|p| {
            let [r, g, b, _] = p.0;
            r.abs_diff(0xd9) < 24 && g.abs_diff(0x8c) < 24 && b.abs_diff(0xff) < 24
        })
        .count()
}

#[test]
fn combs_zoom_with_their_curves() {
    let Some(mut h) = harness() else { return };
    curves(&mut h);
    let v = DVec2::new;
    fit(&mut h, v(-40.0, -90.0), v(280.0, 110.0));
    save_png("drift_ui_combs.png", &mut h);
    // They are painted: there with the switch on, gone with it off.
    let painted = comb_pixels(&mut h);
    assert!(painted > 400, "{painted} pixels of comb");
    h.state_mut().show_combs = false;
    h.run();
    assert_eq!(comb_pixels(&mut h), 0);
    h.state_mut().show_combs = true;
    h.run();
    let (far, scale) = (tallest_px(&h), h.state().drawing.view.camera.scale);
    assert!(far > 20.0, "a comb to see: {far} px");
    // Closer in, the comb is bigger by as much as its curve is.
    fit(&mut h, v(60.0, -10.0), v(140.0, 40.0));
    save_png("drift_ui_combs_near.png", &mut h);
    let zoom = h.state().drawing.view.camera.scale / scale;
    assert!(zoom > 2.0);
    let near = tallest_px(&h);
    assert!((near / far - zoom).abs() < 0.02 * zoom, "{far} to {near}");
    // Far in on a join.
    fit(&mut h, v(76.0, 26.0), v(84.0, 34.0));
    save_png("drift_ui_combs_join.png", &mut h);
    // The Pen bar's factor makes them taller.
    fit(&mut h, v(-40.0, -90.0), v(280.0, 110.0));
    h.state_mut().comb_gain = 2.0;
    h.run();
    let taller = comb_pixels(&mut h);
    assert!(taller > painted + painted / 5, "{painted} to {taller}");
    h.ctx.set_theme(egui::Theme::Light);
    h.run();
    save_png("drift_ui_combs_light.png", &mut h);
    // Arcs and ellipses picked with them are combed at the same scale.
    h.state_mut().comb_gain = 1.0;
    rounds(&mut h);
    assert_eq!(h.state().drawing.editor.combed_curves().len(), 5);
    let view = drift_edit::combs::CombView::all(4.0);
    assert_eq!(
        h.state().drawing.editor.curvature_combs(&view).strips.len(),
        5
    );
    fit(&mut h, v(-40.0, -130.0), v(280.0, 110.0));
    save_png("drift_ui_combs_rounds.png", &mut h);
}

#[test]
fn the_comb_scale_is_saved() {
    let Some(mut h) = harness() else { return };
    assert_eq!(h.state().comb_gain, 1.0);
    h.state_mut().comb_gain = 2.5;
    let saved = h.state().view_prefs();
    assert!(saved.contains("combscale=2.5;"), "{saved}");
    let Some(mut next) = harness() else { return };
    next.state_mut().apply_view_prefs(&saved);
    assert_eq!(next.state().comb_gain, 2.5);
    // A scale no field could have set is brought into what it offers, and the Normalize
    // switch an earlier build saved is passed over.
    next.state_mut()
        .apply_view_prefs("combscale=1e9;combnorm=0");
    assert_eq!(next.state().comb_gain, crate::app::COMB_GAIN.1);
    assert!(!next.state().view_prefs().contains("combnorm"));
}

#[test]
fn arcs_are_combed_only_beside_a_curve_and_the_inspector_has_the_controls() {
    let Some(mut h) = harness() else { return };
    curves(&mut h);
    let chain = h.state().drawing.editor.selection.clone();
    rounds(&mut h);
    fit(&mut h, DVec2::new(-40.0, -130.0), DVec2::new(280.0, 110.0));
    let kind = |h: &Harness<'_, DriftApp>, arc: bool| {
        let doc = &h.state().drawing.editor.doc;
        doc.iter()
            .find(|(_, e)| match e.kind {
                EntityKind::Arc { .. } => arc,
                EntityKind::Ellipse { .. } => !arc,
                _ => false,
            })
            .map(|(id, _)| id)
            .unwrap()
    };
    let (arc, ellipse) = (kind(&h, true), kind(&h, false));
    // The arc alone: no comb (a ring round it would say nothing), and no controls.
    h.state_mut().drawing.editor.selection = [arc].into();
    h.run();
    assert!(h.state().drawing.editor.combed_curves().is_empty());
    assert_eq!(comb_pixels(&mut h), 0);
    assert!(h.query_by_label("Curvature combs").is_none());
    // With a pen curve it is combed too, to be read against it; and with an ellipse.
    let mut picks = chain.clone();
    picks.insert(arc);
    h.state_mut().drawing.editor.selection = picks;
    h.run();
    assert_eq!(h.state().drawing.editor.combed_curves().len(), 4);
    assert!(comb_pixels(&mut h) > 400);
    h.state_mut().drawing.editor.selection = [arc, ellipse].into();
    h.run();
    assert_eq!(h.state().drawing.editor.combed_curves().len(), 2);
    // The Inspector has the switch and the scale, with Select in hand.
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    h.get_by_label("Curvature combs").click();
    h.run();
    assert!(!h.state().show_combs);
    assert_eq!(comb_pixels(&mut h), 0);
    save_png("drift_ui_combs_inspector.png", &mut h);
    h.get_by_label("Curvature combs").click();
    h.run();
    assert!(h.state().show_combs);
    save_png("drift_ui_combs_inspector_on.png", &mut h);
}
