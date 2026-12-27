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

#[test]
fn combs_zoom_with_their_curves() {
    let Some(mut h) = harness() else { return };
    curves(&mut h);
    let v = DVec2::new;
    fit(&mut h, v(-40.0, -90.0), v(280.0, 110.0));
    save_png("drift_ui_combs.png", &mut h);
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
    h.ctx.set_theme(egui::Theme::Light);
    h.run();
    save_png("drift_ui_combs_light.png", &mut h);
}
