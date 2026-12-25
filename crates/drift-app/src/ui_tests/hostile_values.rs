//! A `.drift` file holding hostile expressions (#600) still opens: each such value shows its
//! error, and the rest of the drawing evaluates.

use super::*;
use drift_core::{Constraint, Kind, Variable};

#[test]
fn a_file_with_hostile_expressions_opens_with_errors_on_those_values() {
    let Some(mut h) = harness() else { return };
    let deep = format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000));
    let long_sum = format!("{}1", "1 mm + ".repeat(20_000));
    let mut doc = h.state().new_document();
    let var = |name: &str, expr: &str| Variable {
        name: name.into(),
        expr: expr.into(),
        kind: Kind::Length,
    };
    let bad = doc.add_variable(var("bad", &deep)).unwrap();
    let big = doc.add_variable(var("big", "1mm^64 * 1mm^64")).unwrap();
    let ok = doc.add_variable(var("ok", "5'-6")).unwrap();
    let p = doc.add_point(DVec2::ZERO);
    let q = doc.add_point(DVec2::new(10.0, 0.0));
    let d = doc
        .add_constraint(Constraint::Distance {
            a: p,
            b: q,
            value: 10.0,
        })
        .unwrap();
    doc.set_expression(d, Some(long_sum));
    let text = drift_io::save(&doc, &drift_io::Metadata::default());

    h.state().files.deliver(drift_platform::FileEvent::Opened {
        name: "Hostile.drift".into(),
        time: None,
        path: None,
        contents: text.into_bytes(),
    });
    h.run_steps(3);

    let state = h.state();
    assert_eq!(state.drawing.file.name, "Hostile.drift");
    let ed = &state.drawing.editor;
    let error = |id| ed.evaluation().value(&ed.doc, id).unwrap().unwrap_err().0;
    assert!(error(bad).contains("nests too deeply"), "{}", error(bad));
    assert!(error(big).contains("too large"), "{}", error(big));
    assert_eq!(
        ed.evaluation().value(&ed.doc, ok),
        Some(Ok(66.0 * drift_core::units::MM_PER_INCH))
    );
    let e = ed.evaluation().dimensions[&d].as_ref().unwrap_err();
    assert!(e.0.contains("too long"), "{e}");
}
