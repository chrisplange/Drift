//! Sheets as layouts: each a paper-space tab at its paper's size, its views viewports onto the one
//! model, and what a viewport can't show drawn on the paper.
//!
//! A layout's unit is a millimetre, or an inch in an imperial drawing, so that a viewport's scale
//! reads as it does there. Line types are in mm on paper: `$LTSCALE` has them so on every layout,
//! and the Model tab's by its current scale (`MSLTSCALE`, `CANNOSCALE`).

use std::collections::BTreeSet;

use acadrust::entities::{Viewport, ViewportStatusFlags, Wipeout};
use acadrust::objects::{KnownXRecordKind, ObjectType, PlotFlags, Scale, XRecordValue};
use acadrust::{Circle, Color, EntityType, Handle};
use drift_core::{Bounds, DVec2, PaperSize, QuarterTurn, Rgb};
use drift_draft::page::{Drawing, Item, LayerInfo, Prim};

use super::{CadWriter, Look, cad_layer, cad_name, numbered, v2, v3, weight};
use crate::dxf::DxfUnits;

/// The scales a drawing has to choose from, besides its own: 1 to these.
const USUAL: [f64; 11] = [
    1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0, 1000.0,
];

fn scale_name(n: f64) -> String {
    format!("1:{}", (n * 1e6).round() / 1e6)
}

/// The layer viewports are on, which doesn't print.
const VIEWPORTS: &str = "VIEWPORTS";

/// A sheet as a layout.
pub struct Layout<'a> {
    pub name: &'a str,
    /// What is on the paper itself (mm), in drawing order.
    pub page: &'a Drawing,
    /// Its views, in the order they are drawn.
    pub views: Vec<LayoutView>,
}

impl Layout<'_> {
    /// Whether a view covers part of one before it: there is paper under it, which plotted after
    /// the views would hide it. (Then they are plotted in their order.)
    fn has_views_over_views(&self) -> bool {
        self.views.iter().any(|v| {
            let under = self.page.items.iter().take(v.after);
            let mut paper = under.filter(|i| matches!(i.prim, Prim::Fill { mask: true, .. }));
            paper.any(|i| i.bounds().intersects(&v.frame))
        })
    }
}

/// A view of the model as a viewport. Layers are by the model's own names.
#[derive(Clone, Debug)]
pub struct LayoutView {
    /// How many of the page's items lie under it.
    pub after: usize,
    /// Where it is on the paper (mm).
    pub frame: Bounds,
    /// Seen through a circle as wide as the frame.
    pub round: bool,
    /// The model point at its middle (mm), and its scale 1 : n.
    pub center: DVec2,
    pub scale: f64,
    pub turn: QuarterTurn,
    /// Layers that don't show in it.
    pub frozen: Vec<String>,
    /// Layers that look otherwise in it, as they look there.
    pub looks: Vec<LayerInfo>,
}

/// Millimetres to a unit of a layout.
fn paper_unit(units: DxfUnits) -> f64 {
    if units.measurement == 0 { 25.4 } else { 1.0 }
}

/// Layouts' names as CAD takes them: none blank, none twice whatever the case, none the model's.
fn tab_names(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut taken = BTreeSet::from(["model".to_owned()]);
    let mut out = Vec::new();
    for (k, name) in names.enumerate() {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let base = match name.as_str() {
            "" => format!("Sheet {}", k + 1),
            n => cad_name(n),
        };
        let named = |n: usize| {
            if n == 1 {
                return base.clone();
            }
            let tail = numbered("", n);
            let room = 255 - tail.chars().count();
            base.chars().take(room).chain(tail.chars()).collect()
        };
        let name = (1..)
            .map(named)
            .find(|n: &String| !taken.contains(&n.to_lowercase()));
        let name = name.unwrap_or_default();
        taken.insert(name.to_lowercase());
        out.push(name);
    }
    out
}

/// What the paper of `size` (mm, as the sheet lies) is called, and the plotter that has it.
fn paper_name(size: DVec2) -> (&'static str, String) {
    let (long, short) = (size.max_element(), size.min_element());
    let is = |p: &PaperSize| {
        let (l, s) = p.sides();
        (l - long).abs() < 0.5 && (s - short).abs() < 0.5
    };
    let pdf = "DWG To PDF.pc3";
    let Some(paper) = PaperSize::STANDARD.into_iter().find(is) else {
        return (
            "none_device",
            format!("Drift_({:.2}_x_{:.2}_MM)", size.x, size.y),
        );
    };
    let label = paper.label();
    let short = label.split_once(" (").map_or(label.as_str(), |(n, _)| n);
    match short.strip_prefix("ANSI ") {
        Some(letter) => {
            let inches = size / 25.4;
            let name = format!(
                "ANSI_full_bleed_{letter}_({:.2}_x_{:.2}_Inches)",
                inches.x, inches.y
            );
            (pdf, name)
        }
        None => (
            pdf,
            format!("ISO_full_bleed_{short}_({:.2}_x_{:.2}_MM)", size.x, size.y),
        ),
    }
}

/// A colour as a layer's override in a viewport holds it.
fn override_color(c: Rgb) -> i32 {
    let [r, g, b] = c.0.map(u32::from);
    let v = match c {
        // (Black is colour 7, as everywhere.)
        Rgb([0, 0, 0]) => 0xC300_0007,
        _ => 0xC200_0000 | r << 16 | g << 8 | b,
    };
    v.cast_signed()
}

/// Rings as the one a WIPEOUT has: its holes are joined to the outside by a slit.
fn one_ring(rings: &[Vec<DVec2>]) -> Vec<DVec2> {
    let Some((outer, holes)) = rings.split_first() else {
        return Vec::new();
    };
    let area = |r: &[DVec2]| -> f64 {
        let next = r.iter().cycle().skip(1);
        r.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum()
    };
    let mut out = outer.clone();
    for hole in holes.iter().filter(|h| h.len() > 2) {
        // From the corner of what there is so far nearest the hole's first point.
        let from = hole[0];
        let near = (0..out.len()).min_by(|a, b| {
            let d = |i: usize| out[i].distance_squared(from);
            d(*a).total_cmp(&d(*b))
        });
        let Some(near) = near else { continue };
        let mut way = hole.clone();
        if area(hole).signum() == area(outer).signum() {
            way.reverse();
            way.rotate_right(1);
        }
        way.push(way[0]);
        way.push(out[near]);
        out.splice(near + 1..near + 1, way);
    }
    out
}

impl CadWriter {
    /// Add `layouts`, in order, after the model ([`CadWriter::add_drawing`]) they look at.
    pub fn add_layouts(&mut self, layouts: &[Layout], units: DxfUnits) -> Result<(), String> {
        if layouts.is_empty() {
            return Ok(());
        }
        let unit = paper_unit(units);
        let scales = layouts.iter().flat_map(|l| &l.views).map(|v| v.scale);
        self.line_type_scales(units, unit, scales);
        // Every layer before any viewport, each with a handle, which freezing one goes by.
        for l in layouts {
            self.add_layers(l.page);
        }
        let viewports = self.free_layer(VIEWPORTS);
        let grey = Look {
            color: Rgb([0x80; 3]),
            width: 0.0,
            line_type: drift_core::LineType::Continuous,
        };
        cad_layer(&mut self.doc, &viewports, grey);
        if let Some(l) = self.doc.layers.get_mut(&viewports) {
            l.color = Color::Index(8);
            l.is_plottable = false;
        }
        self.doc.assign_table_entry_handles();
        self.doc.set_wipeout_frame(0);

        let names = tab_names(layouts.iter().map(|l| l.name.to_owned()));
        for (k, (l, name)) in layouts.iter().zip(&names).enumerate() {
            let owner = self.layout_tab(k, name, l.page.size, unit, !l.has_views_over_views())?;
            self.spaces.push(owner);
            let page = l.page.scaled(1.0 / unit);
            let mut done = 0;
            for (i, v) in l.views.iter().enumerate() {
                let after = v.after.clamp(done, page.items.len());
                self.add_page(&page.items[done..after], owner);
                done = after;
                let id = i16::try_from(i + 2).unwrap_or(i16::MAX);
                self.viewport(v, id, name, &viewports, (units.mm_per_unit, unit))?;
            }
            self.add_page(&page.items[done..], owner);
        }
        Ok(())
    }

    /// Dashes as long on every layout as on paper, and on the Model tab as they were.
    fn line_type_scales(&mut self, units: DxfUnits, unit: f64, scales: impl Iterator<Item = f64>) {
        let n = self.doc.header.linetype_scale * units.mm_per_unit;
        self.doc.header.linetype_scale = 1.0 / unit;
        self.doc.header.paper_space_linetype_scaling = true;
        // The list a program offers is the drawing's: the usual ones, and those in use.
        let mut all: Vec<f64> = USUAL.to_vec();
        for more in std::iter::once(n).chain(scales) {
            let there = all.iter().any(|a| drift_core::sheets::same_scale(*a, more));
            if !there && more.is_finite() && more > 0.0 {
                all.push(more);
            }
        }
        all.sort_by(f64::total_cmp);
        let list = self.doc.ensure_subdictionary("ACAD_SCALELIST");
        for (k, n) in all.into_iter().enumerate() {
            let handle = self.doc.allocate_handle();
            let mut scale = Scale::new(&scale_name(n), 1.0, n * unit / units.mm_per_unit);
            (scale.handle, scale.owner_handle) = (handle, list);
            scale.is_unit_scale = n == 1.0;
            self.doc.objects.insert(handle, ObjectType::Scale(scale));
            if let Some(ObjectType::Dictionary(d)) = self.doc.objects.get_mut(&list) {
                d.add_entry(format!("A{k}"), handle);
            }
        }
        self.doc.set_drawing_variable("MSLTSCALE", "1");
        self.doc.set_drawing_variable("CANNOSCALE", &scale_name(n));
    }

    /// A name for a layer of the writer's own that no layer of the drawing has, whatever its case.
    fn free_layer(&self, name: &str) -> String {
        let taken = |n: &str| {
            let mut all = self.layers.names.iter();
            all.any(|(a, b)| a.eq_ignore_ascii_case(n) || b.eq_ignore_ascii_case(n))
        };
        let named = |k: usize| match k {
            1 => name.to_owned(),
            k => numbered(name, k),
        };
        (1..).map(named).find(|n| !taken(n)).unwrap_or_default()
    }

    /// The `k`th tab, with its paper: the block its entities are in.
    fn layout_tab(
        &mut self,
        k: usize,
        name: &str,
        size: DVec2,
        unit: f64,
        paper_last: bool,
    ) -> Result<Handle, String> {
        let said = |e: acadrust::DxfError| format!("could not write layout {name}: {e}");
        // A new document has one tab already, which would be left blank.
        let first = self.doc.objects.values().find_map(|o| match o {
            ObjectType::Layout(l) if k == 0 && l.name != "Model" => Some(l.handle),
            _ => None,
        });
        let handle = match first {
            Some(h) => {
                let list = self.doc.header.acad_layout_dict_handle;
                if let Some(ObjectType::Dictionary(d)) = self.doc.objects.get_mut(&list) {
                    let entry = d.entries.iter_mut().find(|(_, e)| *e == h);
                    entry.into_iter().for_each(|e| name.clone_into(&mut e.0));
                }
                if let Some(ObjectType::Layout(l)) = self.doc.objects.get_mut(&h) {
                    name.clone_into(&mut l.name);
                }
                let paper = Viewport {
                    id: 1,
                    status: ViewportStatusFlags::default_on(),
                    ..Viewport::new()
                };
                let paper = EntityType::Viewport(Box::new(paper));
                self.doc.add_entity_to_layout(paper, name).map_err(said)?;
                h
            }
            None => self.doc.add_layout(name).map_err(said)?,
        };
        let on_paper = size / unit;
        let Some(ObjectType::Layout(l)) = self.doc.objects.get_mut(&handle) else {
            return Err(format!("could not write layout {name}"));
        };
        // (Its line types at their size on paper.)
        l.flags = 1;
        l.tab_order = i16::try_from(k + 1).unwrap_or(i16::MAX);
        (l.paper_width, l.paper_height) = (size.x, size.y);
        l.plot_paper_units = i16::from(unit == 1.0);
        l.plot_type = 5;
        (l.plot_scale_numerator, l.plot_scale_denominator) = (1.0, 1.0);
        (l.plot_scale_type, l.plot_scale_factor) = (16, 1.0);
        // Standard scale, plot styles and line weights; and what is on the paper plotted over the
        // viewports, which it covers and adds to.
        let over = if paper_last { 512 } else { 0 };
        l.plot_flags = PlotFlags::from_bits(16 | 32 | 128 | over);
        let (plotter, paper) = paper_name(size);
        (l.plot_printer_name, l.paper_size) = (plotter.to_owned(), paper);
        (l.min_limits, l.max_limits) = ((0.0, 0.0), (on_paper.x, on_paper.y));
        l.min_extents = (0.0, 0.0, 0.0);
        l.max_extents = (on_paper.x, on_paper.y, 0.0);
        let (owner, paper) = (l.block_record, l.viewport);
        if let Some(EntityType::Viewport(v)) = self.doc.get_entity_mut(paper) {
            v.center = v3(on_paper * 0.5);
            v.view_center = v3(on_paper * 0.5);
            (v.width, v.height, v.view_height) = (on_paper.x, on_paper.y, on_paper.y);
        }
        Ok(owner)
    }

    fn viewport(
        &mut self,
        view: &LayoutView,
        id: i16,
        layout: &str,
        layer: &str,
        (mm, unit): (f64, f64),
    ) -> Result<(), String> {
        let size = view.frame.size() / unit;
        let height = view.frame.size().y * view.scale / mm;
        if !(size.min_element() > 0.0 && height.is_finite() && height > 0.0) {
            return Ok(());
        }
        let said = |e: acadrust::DxfError| format!("could not write layout {layout}: {e}");
        let center = view.frame.center() / unit;
        let mut v = Viewport::new();
        v.id = id;
        v.common.layer = layer.to_owned();
        v.center = v3(center);
        (v.width, v.height, v.view_height) = (size.x, size.y, height);
        v.view_center = v3(view.turn.apply(view.center) / mm);
        // (A program turns what is seen counterclockwise by its twist, and tells its middle after.)
        v.twist_angle = view.turn.radians();
        v.status = ViewportStatusFlags {
            locked: true,
            ..ViewportStatusFlags::default_on()
        };
        if view.round {
            let mut circle = Circle::from_center_radius(v3(center), size.x * 0.5);
            circle.common.layer = layer.to_owned();
            let circle = EntityType::Circle(circle);
            let clip = self
                .doc
                .add_entity_to_layout(circle, layout)
                .map_err(said)?;
            v.clip_boundary_handle = clip;
            v.status.non_rectangular_clipping = true;
        }
        let written = |w: &Self, name: &str| {
            let name = w.layers.names.get(name)?;
            Some((w.doc.layers.get(name)?.handle, name.clone()))
        };
        for name in &view.frozen {
            if let Some((handle, _)) = written(self, name)
                && !v.frozen_layers.contains(&handle)
            {
                v.frozen_layers.push(handle);
            }
        }
        let v = EntityType::Viewport(Box::new(v));
        let handle = self.doc.add_entity_to_layout(v, layout).map_err(said)?;
        for look in &view.looks {
            let Some((of, name)) = written(self, &look.name) else {
                continue;
            };
            let Some(was) = self.layers.looks.get(&name).copied() else {
                continue;
            };
            let mut set = |kind, value| {
                self.doc
                    .set_layer_viewport_override(of, kind, handle, value);
            };
            if look.color != was.color {
                let value = XRecordValue::Int32(override_color(look.color));
                set(KnownXRecordKind::LayerViewportColorOverride, value);
            }
            if weight(look.width) != weight(was.width) {
                let value = XRecordValue::Int32(i32::from(weight(look.width).value()));
                set(KnownXRecordKind::LayerViewportLineweightOverride, value);
            }
            if look.line_type != was.line_type {
                let name = Self::line_type(look.line_type);
                if let Some(lt) = self.doc.line_types.get(&name).map(|l| l.handle) {
                    let kind = KnownXRecordKind::LayerViewportLinetypeOverride;
                    let value = XRecordValue::Handle(lt);
                    self.doc
                        .set_layer_viewport_override(of, kind, handle, value);
                }
            }
        }
        Ok(())
    }

    /// Items of a layout: as elsewhere, but that paper which covers what is under it (a mask) is
    /// kept, as a WIPEOUT.
    fn add_page(&mut self, items: &[Item], owner: Handle) {
        let mask = |i: &Item| matches!(&i.prim, Prim::Fill { mask: true, .. });
        for run in items.chunk_by(|a, b| !mask(a) && !mask(b)) {
            let Prim::Fill {
                rings, mask: true, ..
            } = &run[0].prim
            else {
                self.add_items(run, owner);
                continue;
            };
            let mut ring: Vec<_> = one_ring(rings).into_iter().map(v2).collect();
            if ring.len() < 3 {
                continue;
            }
            ring.push(ring[0]);
            let wipeout = EntityType::Wipeout(Wipeout::polygonal(&ring, 0.0));
            self.add(wipeout, &run[0], owner, false);
        }
    }
}

/// `model` (world mm) as a DWG or DXF R2018 file in `units`, with `layouts` that look at it.
pub fn write_layouts(
    model: &Drawing,
    layouts: &[Layout],
    units: DxfUnits,
    dwg: bool,
) -> Result<Vec<u8>, String> {
    let mut w = CadWriter::new(units);
    w.add_drawing(model, units);
    w.add_layouts(layouts, units)?;
    if dwg { w.dwg() } else { w.dxf() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_names_are_ones_cad_takes() {
        let long = "x".repeat(300);
        let names = ["A/1:  Plan", "a_1_ plan", "", "model", &long, &long];
        let out = tab_names(names.iter().map(|n| (*n).to_owned()));
        assert_eq!(
            out[..4],
            ["A_1_ Plan", "a_1_ plan (2)", "Sheet 3", "model (2)"]
        );
        assert_eq!(out[4].len(), 255);
        assert!(out[5].ends_with("x (2)") && out[5].len() == 255);
    }

    #[test]
    fn paper_is_called_as_autocad_does() {
        let name = |x, y| paper_name(DVec2::new(x, y)).1;
        assert_eq!(name(420.0, 297.0), "ISO_full_bleed_A3_(420.00_x_297.00_MM)");
        assert_eq!(name(297.0, 420.0), "ISO_full_bleed_A3_(297.00_x_420.00_MM)");
        assert_eq!(
            name(431.8, 279.4),
            "ANSI_full_bleed_B_(17.00_x_11.00_Inches)"
        );
        assert_eq!(name(500.0, 300.0), "Drift_(500.00_x_300.00_MM)");
    }

    #[test]
    fn a_patch_with_holes_is_one_ring_round_them() {
        let square = |c: DVec2, h: f64| -> Vec<DVec2> {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| c + DVec2::new(x, y) * h)
                .to_vec()
        };
        let rings = [
            square(DVec2::ZERO, 10.0),
            square(DVec2::new(-5.0, 0.0), 2.0),
            square(DVec2::new(5.0, 0.0), 2.0),
        ];
        let ring = one_ring(&rings);
        let next = ring.iter().cycle().skip(1);
        let twice: f64 = ring.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum();
        assert!((twice / 2.0 - (400.0 - 32.0)).abs() < 1e-9, "{twice}");
    }
}
