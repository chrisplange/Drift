//! Kitchen islands in plan, based at their centre. Cabinets and appliances are in
//! [`super::cabinets`].

use super::{Category, Entry, Pen, Sketch, inches};

/// A sink in a counter: its rim, one or two bowls, and the faucet behind. `cx` is the
/// middle of the sink, `back` how far its rim sits from the counter's back edge.
fn sink(s: &mut Sketch, cx: f64, back: f64, width: f64, depth: f64, bowls: usize) {
    let (x0, x1) = (cx - width / 2.0, cx + width / 2.0);
    let (y1, y0) = (-back, -back - depth);
    s.pen(Pen::Normal);
    s.rounded(x0, y0, x1, y1, 1.5);
    s.pen(Pen::Thin);
    let bowls = bowls.max(1);
    let gap = 2.0;
    let bowl = (width - 2.0 - gap * (bowls - 1) as f64) / bowls as f64;
    for k in 0..bowls {
        let bx = x0 + 1.0 + k as f64 * (bowl + gap);
        s.rounded(bx, y0 + 1.0, bx + bowl, y1 - 1.0, 2.5);
        s.circle((bx + bowl / 2.0, (y0 + y1) / 2.0), 1.0);
    }
    s.circle((cx, y1 + back / 2.0), 0.75);
}

/// An island `width` × `depth`, centred: cabinets along the back, and the seating
/// overhang in front (its cabinet face hidden). With a sink if `bowls` > 0.
pub fn island(width: f64, depth: f64, overhang: f64, bowls: usize) -> Sketch {
    let mut s = Sketch::new();
    let (x0, y0, x1, y1) = (-width / 2.0, -depth / 2.0, width / 2.0, depth / 2.0);
    s.rect(x0, y0, x1, y1);
    s.fill((x0 + 0.5, y1 - 0.5));
    s.pen(Pen::Hidden);
    s.line((x0, y0 + overhang), (x1, y0 + overhang));
    s.fill((x0 + 0.5, y0 + 0.5));
    if bowls > 0 {
        // In the cabinets along the back, its faucet behind it.
        let mut sk = Sketch::new();
        sink(&mut sk, 0.0, 3.5, 30.0, 18.0, bowls);
        s.place(&sk, (0.0, y1), 0.0);
    }
    s
}

pub fn entries() -> Vec<Entry> {
    let c = Category::Kitchen;
    let mut v = super::cabinets::entries();
    for (w, d, over, bowls) in [
        (48.0, 36.0, 12.0, 0),
        (72.0, 36.0, 12.0, 0),
        (96.0, 42.0, 15.0, 2),
    ] {
        let mut name = format!("{} × {}", inches(w), inches(d));
        if bowls > 0 {
            name.push_str(" with Sink");
        }
        v.push(Entry::new(
            c,
            "Island",
            name,
            (w, d),
            island(w, d, over, bowls),
        ));
    }
    v
}
