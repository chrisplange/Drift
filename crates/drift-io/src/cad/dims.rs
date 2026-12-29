//! Dimensions as DIMENSION entities: what each measures, its text with `<>` where the value
//! goes, and a dimension style. Each has an anonymous block (`*D1`) of what it is drawn with
//! in Drift, which is what a program shows until the dimension is edited; from then on it
//! draws it itself, by the style.
//!
//! The drawing's style is a DIMSTYLE called "Drift", and each named style that is followed is
//! one of its own name. What a dimension has otherwise (a tolerance, a setting of its own) is
//! an override on the dimension, as AutoCAD keeps them: `DSTYLE` in its extended data.

use std::f64::consts::FRAC_PI_4;

use acadrust::entities::{
    AttachmentPointType, Dimension as CadDimension, DimensionAligned, DimensionAngular2Ln,
    DimensionAngular3Pt, DimensionBase, DimensionDiameter, DimensionLinear, DimensionOrdinate,
    DimensionRadius, Solid,
};
use acadrust::tables::DimStyle;
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use acadrust::{
    BlockRecord, Circle, Color, EntityType, Handle, Line, LineWeight, LwPolyline, Vector2, Vector3,
};
use drift_core::{
    AngleFormat, ArrowStyle, DVec2, DimTextAt, DraftStyle, LengthFormat, Tolerance, Units,
};
use drift_draft::dims::{Dimension, Dims, Measures, TextPlace};
use drift_draft::page::{Item, Prim};

use super::{CadWriter, cad_name, numbered, v2, v3};

/// What the drawing's own style is called.
pub const STYLE: &str = "Drift";

/// The most places a tolerance is written to.
const MOST_PLACES: i16 = 8;

/// The line weight of what is as its block is.
const BY_BLOCK: i16 = -2;

/// The gap Drift leaves between the point an ordinate is of and its leader (mm on paper): 4
/// points of 96 to the inch.
const ORDINATE_GAP: f64 = 4.0 * 25.4 / 96.0;

/// What a hairline prints at (mm).
const HAIRLINE: f64 = 0.13;

impl CadWriter {
    /// The drawing's items in model space, those of its dimensions as DIMENSION entities.
    /// `mm_per_unit` is the file's unit.
    pub(super) fn add_model(
        &mut self,
        items: &[Item],
        dims: &Dims,
        mm_per_unit: f64,
        owner: Handle,
    ) {
        let mut done = 0;
        if !dims.list.is_empty() {
            let look = Look {
                style: dims.style,
                units: dims.units,
                mm_per_unit,
            };
            let style = self.dim_style(STYLE, &look);
            self.current_dim_style(&style);
        }
        for dim in &dims.list {
            let range = dim.items.clone();
            // (Anything else about it is not to cost the drawing its lines.)
            let (Some(before), Some(own)) =
                (items.get(done..range.start), items.get(range.clone()))
            else {
                continue;
            };
            let Some(value) = dim.what.value().filter(|_| !own.is_empty()) else {
                continue;
            };
            self.add_items(before, owner);
            self.dimension(dim, value, own, (dims, mm_per_unit), owner);
            done = range.end;
        }
        self.add_items(items.get(done..).unwrap_or_default(), owner);
    }

    fn dimension(
        &mut self,
        dim: &Dimension,
        value: f64,
        own: &[Item],
        (dims, mm_per_unit): (&Dims, f64),
        owner: Handle,
    ) {
        let Some(first) = own.first() else { return };
        self.dimensions += 1;
        let block = format!("*D{}", self.dimensions);
        let mut record = BlockRecord::new(block.clone());
        record.flags.anonymous = true;
        let Some(record) = self.block_record(record) else {
            return;
        };
        for run in own.chunk_by(|a, b| corners(a).is_some() == corners(b).is_some()) {
            if corners(&run[0]).is_none() {
                self.add_items(run, record);
                continue;
            }
            for (item, [a, b, c, d]) in run.iter().filter_map(|i| Some((i, corners(i)?))) {
                let solid = Solid::new(v3(a), v3(b), v3(d), v3(c));
                self.add(EntityType::Solid(solid), item, record, false);
            }
        }

        let of = |style: &DraftStyle| Look {
            style: *style,
            units: dims.units,
            mm_per_unit,
        };
        let (name, look) = match &dim.named {
            Some((name, style)) => (cad_name(name), of(style)),
            None => (STYLE.to_owned(), of(&dims.style)),
        };
        let base_style = self.dim_style(&name, &look);
        let mut own_style = self.dim_style_of(&base_style.name, &of(&dim.style));
        particular(&mut own_style, dim, &of(&dim.style));
        // (A radius has one head, the first; CAD takes it from the second end.)
        if matches!(dim.what, Measures::Radius { .. }) {
            own_style.dimblk2 = own_style.dimblk1;
        }

        let mut entity = entity(&dim.what);
        let base = entity.base_mut();
        base.style_name = base_style.name.clone();
        base.block_name = block;
        base.actual_measurement = value;
        base.attachment_point = AttachmentPointType::MiddleCenter;
        base.text_middle_point = v3(dim.text);
        base.text_user_positioned = dim.place != TextPlace::Middle;
        base.set_text_override(text(dim));
        if let Some(data) = overrides(&base_style, &own_style) {
            base.common.extended_data.add_record(data);
        }
        self.add(EntityType::Dimension(Box::new(entity)), first, owner, true);
    }

    /// The dimension style called `name` (or "name (2)", where one that looks otherwise has
    /// the name), added if it isn't there yet.
    fn dim_style(&mut self, name: &str, look: &Look) -> DimStyle {
        let mut k = 1;
        loop {
            let called = if k == 1 {
                name.to_owned()
            } else {
                numbered(name, k)
            };
            let mut style = self.dim_style_of(&called, look);
            match self.doc.dim_styles.get(&called) {
                Some(there) => {
                    style.handle = there.handle;
                    style.name.clone_from(&there.name);
                    if *there == style {
                        return style;
                    }
                }
                None => {
                    style.handle = self.doc.allocate_handle();
                    let _ = self.doc.dim_styles.add(style.clone());
                    return style;
                }
            }
            k += 1;
        }
    }

    /// Make `style` the one new dimensions are drawn in. The drawing's own variables say the
    /// same: AutoCAD takes any that don't for settings over the style, and simpler programs
    /// draw every dimension by them.
    fn current_dim_style(&mut self, style: &DimStyle) {
        let (h, d) = (&mut self.doc.header, style);
        h.current_dimstyle_name.clone_from(&d.name);
        h.current_dimstyle_handle = d.handle;
        h.dim_scale = d.dimscale;
        h.dim_arrow_size = d.dimasz;
        h.dim_ext_line_offset = d.dimexo;
        h.dim_line_increment = d.dimdli;
        h.dim_ext_line_extension = d.dimexe;
        h.dim_rounding = d.dimrnd;
        h.dim_line_extension = d.dimdle;
        h.dim_text_height = d.dimtxt;
        h.dim_center_mark = d.dimcen;
        h.dim_tick_size = d.dimtsz;
        h.dim_alt_scale = d.dimaltf;
        h.dim_linear_scale = d.dimlfac;
        h.dim_text_vertical_pos = d.dimtvp;
        h.dim_tolerance_scale = d.dimtfac;
        h.dim_line_gap = d.dimgap;
        h.dim_alt_rounding = d.dimaltrnd;
        h.dim_text_inside_horizontal = d.dimtih;
        h.dim_text_outside_horizontal = d.dimtoh;
        h.dim_text_above = d.dimtad;
        h.dim_zero_suppression = d.dimzin;
        // (acadrust's name for DIMAZIN.)
        h.dim_alt_zero_suppression = d.dimazin;
        h.dim_alternate_units = d.dimalt;
        h.dim_alt_decimal_places = d.dimaltd;
        h.dim_force_line_inside = d.dimtofl;
        h.dim_separate_arrows = d.dimsah;
        h.dim_angular_decimal_places = d.dimadec;
        h.dim_decimal_places = d.dimdec;
        h.dim_tolerance_decimal_places = d.dimtdec;
        h.dim_alt_units_format = d.dimaltu;
        h.dim_alt_tolerance_decimal_places = d.dimalttd;
        h.dim_angular_units = d.dimaunit;
        h.dim_fraction_format = d.dimfrac;
        h.dim_linear_unit_format = d.dimlunit;
        h.dim_text_movement = d.dimtmove;
        h.dim_tolerance_justification = d.dimtolj;
        h.dim_tolerance_zero_suppression = d.dimtzin;
        // (And for DIMALTZ and DIMALTTZ.)
        h.dim_alt_tolerance_zero_suppression = d.dimaltz;
        h.dim_alt_tolerance_zero_tight = d.dimalttz;
        h.dim_fit = d.dimatfit;
        h.dim_post.clone_from(&d.dimpost);
        h.dim_alt_post.clone_from(&d.dimapost);
        h.dim_text_style_name.clone_from(&d.dimtxsty);
        h.dim_text_style_handle = d.dimtxsty_handle;
        h.dim_arrow_block_handle = d.dimblk;
        h.dim_arrow_block1_handle = d.dimblk1;
        h.dim_arrow_block2_handle = d.dimblk2;
        h.dim_line_weight = d.dimlwd;
        h.dim_ext_line_weight = d.dimlwe;
        h.dim_fixed_ext_line_length = d.dimfxl;
        h.dim_fixed_ext_line_on = d.dimfxlon;
        (h.dim_suppress_ext1, h.dim_suppress_ext2) = (d.dimse1, d.dimse2);
        h.dim_jog_angle = d.dimjogang;
    }

    /// `look` as a dimension style, with the blocks of its heads.
    fn dim_style_of(&mut self, name: &str, look: &Look) -> DimStyle {
        let mut style = look.dim_style(name);
        style.dimtxsty = self.style(None, false);
        style.dimtxsty_handle = self
            .doc
            .text_styles
            .get(&style.dimtxsty)
            .map_or(Handle::NULL, |s| s.handle);
        let far = look.style.arrow_far.unwrap_or(look.style.arrow);
        [style.dimblk1, style.dimblk2] = [self.head(look.style.arrow), self.head(far)];
        style.dimblk = style.dimblk1;
        style
    }

    /// The block of a dimension's head, by the name AutoCAD has for the shape (none for a
    /// closed arrowhead, which is what a style has without one).
    fn head(&mut self, head: ArrowStyle) -> Handle {
        let name = match head {
            ArrowStyle::Closed => return Handle::NULL,
            ArrowStyle::Open => "_Open30",
            ArrowStyle::Tick => "_Oblique",
            ArrowStyle::HeavyTick => "_ArchTick",
            ArrowStyle::Dot => "_DotSmall",
            ArrowStyle::OpenDot => "_Small",
            ArrowStyle::Box => "_BoxFilled",
            ArrowStyle::Triangle => "_DatumFilled",
            ArrowStyle::Loop => "Drift loop",
            ArrowStyle::None => "_None",
        };
        if let Some(block) = self.doc.block_records.get(name) {
            return block.handle;
        }
        let Some(handle) = self.block_record(BlockRecord::new(name)) else {
            return Handle::NULL;
        };
        for mut part in head_parts(head) {
            let c = part.common_mut();
            c.owner_handle = handle;
            c.color = Color::ByBlock;
            c.linetype = "ByBlock".into();
            c.line_weight = LineWeight::ByBlock;
            let _ = self.doc.add_entity(part);
        }
        handle
    }
}

/// A head one unit long, its tip at the origin and its line running off to the left, in the
/// proportions Drift draws it.
fn head_parts(head: ArrowStyle) -> Vec<EntityType> {
    let v = DVec2::new;
    let line = |points: Vec<DVec2>, closed: bool| {
        let mut pl = LwPolyline::from_points(points.into_iter().map(v2).collect());
        pl.is_closed = closed;
        EntityType::LwPolyline(pl)
    };
    let filled = |points: Vec<DVec2>| {
        let ring: Vec<Vector2> = points.into_iter().map(v2).collect();
        EntityType::Hatch(Box::new(super::solid_ring(ring)))
    };
    let oblique = DVec2::from_angle(FRAC_PI_4) * 0.5;
    match head {
        // (Half its angle: 11.25°.)
        ArrowStyle::Open => vec![line(
            vec![v(-1.0, 0.199), DVec2::ZERO, v(-1.0, -0.199)],
            false,
        )],
        ArrowStyle::Tick => vec![EntityType::Line(Line::from_points(
            v3(-oblique),
            v3(oblique),
        ))],
        ArrowStyle::HeavyTick => {
            let w = oblique.perp() * 0.2;
            vec![filled(vec![
                -oblique - w,
                oblique - w,
                oblique + w,
                -oblique + w,
            ])]
        }
        ArrowStyle::Dot => vec![filled(
            (0..16)
                .map(|k| DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 16.0) * 0.25)
                .collect(),
        )],
        ArrowStyle::OpenDot => vec![EntityType::Circle(Circle::from_center_radius(
            Vector3::ZERO,
            0.25,
        ))],
        ArrowStyle::Box => vec![filled(vec![
            v(-0.3, -0.3),
            v(0.3, -0.3),
            v(0.3, 0.3),
            v(-0.3, 0.3),
        ])],
        ArrowStyle::Triangle => vec![filled(vec![
            v(0.0, -0.45),
            v(0.0, 0.45),
            v(-0.45 * 3f64.sqrt(), 0.0),
        ])],
        ArrowStyle::Loop => vec![EntityType::Ellipse(acadrust::Ellipse::from_center_axes(
            v3(v(-0.5, 0.0)),
            v3(v(0.5, 0.0)),
            0.5,
        ))],
        ArrowStyle::Closed | ArrowStyle::None => Vec::new(),
    }
}

/// The entity for what a dimension measures.
fn entity(what: &Measures) -> CadDimension {
    let on = |base: &mut DimensionBase, p: DVec2| base.definition_point = v3(p);
    match *what {
        Measures::Linear {
            from,
            to,
            line,
            turn,
        } => match turn {
            Some(turn) => {
                let mut d = DimensionLinear::rotated(v3(from), v3(to), turn);
                d.definition_point = v3(line);
                on(&mut d.base, line);
                CadDimension::Linear(d)
            }
            None => {
                let mut d = DimensionAligned::new(v3(from), v3(to));
                d.definition_point = v3(line);
                on(&mut d.base, line);
                CadDimension::Aligned(d)
            }
        },
        Measures::Radius { center, on: p } => {
            let mut d = DimensionRadius::new(v3(center), v3(p));
            on(&mut d.base, p);
            CadDimension::Radius(d)
        }
        Measures::Diameter { ends: [near, far] } => {
            CadDimension::Diameter(DimensionDiameter::new(v3(near), v3(far)))
        }
        Measures::Angle { a, b, arc } => {
            // Each line runs away from where they meet: a program that goes by the way to
            // its second point has one to go by.
            let (u, w) = (a[1] - a[0], b[1] - b[0]);
            let cross = u.perp_dot(w);
            let at = a[0] + u * ((b[0] - a[0]).perp_dot(w) / cross);
            let away = |[p, q]: [DVec2; 2]| {
                if at.distance(p) > at.distance(q) {
                    [q, p]
                } else {
                    [p, q]
                }
            };
            let (a, b) = (away(a), away(b));
            let mut d = DimensionAngular2Ln {
                dimension_arc: v3(arc),
                first_point: v3(a[0]),
                second_point: v3(a[1]),
                angle_vertex: v3(b[0]),
                definition_point: v3(b[1]),
                ..DimensionAngular2Ln::default()
            };
            on(&mut d.base, b[1]);
            CadDimension::Angular2Ln(d)
        }
        Measures::PointAngle { at, a, b, arc } => {
            let mut d = DimensionAngular3Pt {
                definition_point: v3(arc),
                first_point: v3(a),
                second_point: v3(b),
                angle_vertex: v3(at),
                ..DimensionAngular3Pt::default()
            };
            on(&mut d.base, arc);
            CadDimension::Angular3Pt(d)
        }
        Measures::Ordinate {
            origin,
            point,
            end,
            x,
        } => {
            let mut d = DimensionOrdinate::new(v3(point), v3(end), x);
            d.definition_point = v3(origin);
            on(&mut d.base, origin);
            d.refresh_measurement();
            CadDimension::Ordinate(d)
        }
    }
}

/// A dimension's text, `<>` standing for its value (with its tolerance, its R or Ø and its
/// alternate units, all of which CAD writes itself). `None` for the value and nothing else.
fn text(dim: &Dimension) -> Option<String> {
    let note = &dim.note;
    let mut out = String::from(dim.lead);
    if !note.prefix.is_empty() {
        out += &format!("{} ", mtext(&note.prefix));
    }
    if note.text.is_empty() {
        out += dim.sign;
        out += "<>";
        if let Tolerance::Fit(fit) = &note.tolerance {
            out += &format!(" {}", mtext(fit));
        }
    } else {
        out += &mtext(&note.text);
    }
    if !note.suffix.is_empty() {
        out += &format!(" {}", mtext(&note.suffix));
    }
    if dim.driven && dim.style.brackets {
        out = format!("({out})");
    }
    // The lines over and under the value: the one across the dimension line from it, where it
    // stands to one side of that, is set apart (`\X`).
    let at = match dim.what {
        Measures::Linear { .. } => dim.style.text_at,
        _ => DimTextAt::Horizontal,
    };
    let across = |side| if at == side { "\\X" } else { "\\P" };
    if !note.above.is_empty() {
        let over = across(DimTextAt::Below);
        out = format!("{}{over}{out}", mtext(&note.above));
    }
    if !note.below.is_empty() {
        out += &format!("{}{}", across(DimTextAt::Above), mtext(&note.below));
    }
    (out != "<>").then_some(out)
}

/// Words as MTEXT has them: its own signs, `\`, `{` and `}`, are escaped. (Nothing escapes
/// `<>`: typed in a dimension's text, CAD reads it as the value.)
fn mtext(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (k, line) in s.lines().enumerate() {
        if k > 0 {
            out += "\\P";
        }
        for c in crate::style::text_value(line, false).chars() {
            if matches!(c, '\\' | '{' | '}') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

/// A drafting style in a drawing's units, for a file in units of `mm_per_unit`.
struct Look {
    style: DraftStyle,
    units: Units,
    mm_per_unit: f64,
}

/// How CAD writes lengths of one of Drift's formats: DIMLUNIT, the mark after the number, and
/// the places (a fraction's as the power of two it is of).
fn length_format(f: LengthFormat, units: &Units) -> (i16, &'static str, i16) {
    let decimals = i16::from(units.decimals);
    let fraction = units.fraction.max(1).trailing_zeros() as i16;
    match f {
        LengthFormat::Millimetre | LengthFormat::Centimetre | LengthFormat::Metre => {
            (2, "", decimals)
        }
        LengthFormat::Inch => (2, "\"", decimals),
        LengthFormat::Foot => (2, "'", decimals),
        LengthFormat::Architectural => (4, "", fraction),
        LengthFormat::FractionalInch => (5, "\"", fraction),
    }
}

impl Look {
    /// The style's own units.
    fn shown(&self) -> Units {
        self.style.units(&self.units)
    }

    fn dim_style(&self, name: &str) -> DimStyle {
        let (s, units) = (&self.style, self.shown());
        // Sizes on paper, which DIMSCALE takes to the model.
        let paper = |mm: f64| mm / self.mm_per_unit;
        let shown_mm = units.length.mm_per_unit();
        let (unit, mark, places) = length_format(units.length, &units);
        let after = |mark: &str, value: &str| match mark {
            "" => String::new(),
            m => format!("{value}{m}"),
        };
        let mut d = DimStyle::new(name);
        d.dimscale = s.scale;
        d.dimtxt = paper(s.text_height);
        d.dimasz = paper(s.arrow_size);
        d.dimexo = paper(s.extension_gap);
        d.dimexe = paper(s.extension_overshoot);
        d.dimgap = paper(0.4);
        d.dimdli = paper(s.text_height * 2.0);
        d.dimcen = 0.0;
        d.dimtofl = true;
        // Each end has its own head (DIMBLK1 and DIMBLK2), also where they are the same.
        d.dimsah = true;
        // Text over its line or under it, or in a break in it, along it or level.
        d.dimtad = match s.text_at {
            DimTextAt::Above => 1,
            DimTextAt::Below => 4,
            DimTextAt::InLine | DimTextAt::Horizontal => 0,
        };
        let level = !s.text_at.along();
        (d.dimtih, d.dimtoh) = (level, level);
        // Its extension lines: those drawn, and how far back from its line if not to what is
        // measured.
        (d.dimse1, d.dimse2) = (!s.extensions.shows(0), !s.extensions.shows(1));
        if s.extension_length > 0.0 {
            (d.dimfxlon, d.dimfxl) = (true, paper(s.extension_length));
        }
        // Lines of the dimension's own weight (a hairline has a width too), or else as the
        // dimension itself.
        if s.line_weight != drift_core::LineWeight::DIMENSION {
            let mm = Some(s.line_weight.mm()).filter(|mm| *mm > 0.0);
            let of = drift_core::LineWeight::nearest_cad(mm.unwrap_or(HAIRLINE));
            (d.dimlwd, d.dimlwe) = (of.0 as i16, of.0 as i16);
        }
        // The value.
        d.dimlfac = self.mm_per_unit / shown_mm;
        d.dimlunit = unit;
        d.dimdec = places;
        d.dimpost = after(mark, "<>");
        d.dimrnd = s.round.map_or(0.0, |mm| mm / shown_mm);
        // Feet and inches: whether 0' is written (0" always is); zeros of decimals.
        let zeros = |fractional: bool| match (fractional, units.zero_feet) {
            (true, true) => 1,
            (true, false) => 3,
            _ => 4 * i16::from(!s.leading_zero) + 8 * i16::from(!s.trailing_zeros),
        };
        d.dimzin = zeros(units.length == LengthFormat::Architectural);
        // Fractions on one line, not stacked.
        d.dimfrac = 2;
        // Angles.
        (d.dimaunit, d.dimadec, d.dimazin) = match s.angles {
            AngleFormat::Decimal => (0, i16::from(units.angle_decimals), 2),
            // (4 places are degrees, minutes and seconds; any more are the seconds'.)
            AngleFormat::Dms => {
                let seconds = i16::from(s.decimals.unwrap_or(0));
                (1, (4 + seconds).min(MOST_PLACES), 0)
            }
        };
        // Alternate units, in the drawing's places.
        if let Some(alt) = s.alt_units {
            let (unit, mark, places) = length_format(alt, &self.units);
            d.dimalt = true;
            d.dimaltf = shown_mm / alt.mm_per_unit();
            // (Unstacked, as the value's own fractions are.)
            d.dimaltu = match unit {
                4 => 6,
                5 => 7,
                u => u,
            };
            (d.dimaltd, d.dimalttd) = (places, places);
            d.dimapost = after(mark, "[]");
            d.dimaltz = zeros(alt == LengthFormat::Architectural);
            d.dimalttz = d.dimaltz;
        }
        // Tolerances, for a dimension that has one: Drift's size, half way up its value.
        (d.dimtdec, d.dimtzin) = (d.dimdec, d.dimzin);
        (d.dimtfac, d.dimtolj) = (0.72, 1);
        d
    }

    /// The places a tolerance, or a limit, of `values` (mm, or degrees of an `angle`) is
    /// written to: as many as Drift writes it with.
    fn places(&self, values: [f64; 2], angle: bool) -> i16 {
        let shown = self.shown();
        let fractional = !angle && shown.length.is_fractional();
        let written = |v: &f64| {
            let text = if angle {
                self.style.angle_tolerance(&self.units, v.abs())
            } else {
                self.style.tolerance(&self.units, v.abs())
            };
            let digits =
                |s: &str| -> String { s.chars().take_while(char::is_ascii_digit).collect() };
            if !fractional {
                let after = text.split_once('.').map_or("", |(_, d)| d);
                return digits(after).len() as i16;
            }
            if let Some((_, of)) = text.split_once('/') {
                return digits(of).parse().map_or(0, u32::trailing_zeros) as i16;
            }
            // Drift goes on in decimals where no fraction says it, or writes nothing for next
            // to nothing: the finest fraction there is says that it is something.
            let nothing = *v != 0.0 && !text.contains(|c: char| ('1'..='9').contains(&c));
            if text.contains('.') || nothing {
                MOST_PLACES
            } else {
                0
            }
        };
        let least = if angle {
            i16::from(shown.angle_decimals)
        } else if fractional {
            shown.fraction.max(1).trailing_zeros() as i16
        } else {
            i16::from(shown.decimals)
        };
        values.iter().map(written).fold(least, i16::max)
    }
}

/// The corners of a head that is a filled triangle (its last twice) or a convex four-sided
/// one. In a dimension's block those are SOLIDs, as AutoCAD has them: not every program draws
/// a HATCH there.
fn corners(item: &Item) -> Option<[DVec2; 4]> {
    let Prim::Fill {
        rings, mask: false, ..
    } = &item.prim
    else {
        return None;
    };
    let [ring] = &rings[..] else { return None };
    match ring[..] {
        [a, b, c] => Some([a, b, c, c]),
        [a, b, c, d] => {
            let turn = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - q);
            let turns = [turn(a, b, c), turn(b, c, d), turn(c, d, a), turn(d, a, b)];
            let convex = turns.iter().all(|t| *t > 0.0) || turns.iter().all(|t| *t < 0.0);
            convex.then_some([a, b, c, d])
        }
        _ => None,
    }
}

/// What a style has otherwise for this dimension: its tolerance, where its text is, and that
/// a radius's, a diameter's and an angle's text is level whatever the style.
fn particular(d: &mut DimStyle, dim: &Dimension, look: &Look) {
    match dim.place {
        TextPlace::Off { leader: true } => d.dimtmove = 1,
        TextPlace::Off { leader: false } => d.dimtmove = 2,
        TextPlace::Middle | TextPlace::Moved => {}
    }
    if dim.what.is_angle()
        || matches!(
            dim.what,
            Measures::Radius { .. } | Measures::Diameter { .. }
        )
    {
        (d.dimtih, d.dimtoh, d.dimtad) = (true, true, 0);
    }
    let angle = dim.what.is_angle();
    if angle {
        // (The mark of a length's unit.)
        d.dimpost.clear();
        // Drift has its text midway even where there isn't room; CAD puts it outside, unless
        // it is told.
        d.dimtix = dim.place == TextPlace::Middle;
    }
    if matches!(dim.what, Measures::Ordinate { .. }) {
        // Drift draws these one way, whatever the style: the value alone, at the leader's end
        // and along it, the leader whole, a gap of its own from the point, and as heavy as any
        // note's.
        d.dimalt = false;
        (d.dimtad, d.dimtih, d.dimtoh) = (0, false, false);
        (d.dimse1, d.dimse2, d.dimfxlon) = (false, false, false);
        (d.dimlwd, d.dimlwe) = (BY_BLOCK, BY_BLOCK);
        d.dimexo = ORDINATE_GAP / look.mm_per_unit;
    }
    let shown = if angle {
        1.0
    } else {
        look.shown().length.mm_per_unit()
    };
    let (upper, lower) = match dim.note.tolerance {
        _ if !dim.note.text.is_empty() => return,
        Tolerance::None | Tolerance::Fit(_) => return,
        Tolerance::Symmetric(t) => {
            d.dimtol = true;
            // (On the value's row, and as tall.)
            d.dimtfac = 1.0;
            (t.abs(), t.abs())
        }
        Tolerance::Deviation { upper, lower } => {
            d.dimtol = true;
            (upper, lower)
        }
        Tolerance::Limits { upper, lower } => {
            d.dimlim = true;
            (upper, lower)
        }
    };
    (d.dimtp, d.dimtm) = (upper / shown, lower / shown);
    // Limits are written whole, to the value's places.
    let value = dim.what.value().filter(|_| d.dimlim).map_or(0.0, |v| {
        if angle {
            v.to_degrees()
        } else {
            v * look.mm_per_unit
        }
    });
    let written = if d.dimlim {
        [value + upper, value - lower]
    } else {
        [upper, lower]
    };
    d.dimtdec = if angle && look.style.angles == AngleFormat::Dms {
        // (Counted as the value's: so many of degrees, minutes and seconds.)
        d.dimadec
    } else {
        look.places(written, angle)
    };
    if d.dimlim {
        let places = if angle { &mut d.dimadec } else { &mut d.dimdec };
        *places = d.dimtdec.max(*places);
    }
}

/// The settings of a dimension style by their DXF codes, those this module sets.
fn settings(d: &DimStyle) -> Vec<(i16, XDataValue)> {
    use XDataValue::{Handle as H, Integer16 as I, Real as R, String as S};
    let on = |b: bool| I(i16::from(b));
    vec![
        (3, S(d.dimpost.clone())),
        (4, S(d.dimapost.clone())),
        (40, R(d.dimscale)),
        (41, R(d.dimasz)),
        (42, R(d.dimexo)),
        (43, R(d.dimdli)),
        (44, R(d.dimexe)),
        (45, R(d.dimrnd)),
        (47, R(d.dimtp)),
        (48, R(d.dimtm)),
        (49, R(d.dimfxl)),
        (71, on(d.dimtol)),
        (72, on(d.dimlim)),
        (73, on(d.dimtih)),
        (74, on(d.dimtoh)),
        (75, on(d.dimse1)),
        (76, on(d.dimse2)),
        (77, I(d.dimtad)),
        (78, I(d.dimzin)),
        (79, I(d.dimazin)),
        (140, R(d.dimtxt)),
        (143, R(d.dimaltf)),
        (144, R(d.dimlfac)),
        (146, R(d.dimtfac)),
        (170, on(d.dimalt)),
        (171, I(d.dimaltd)),
        (174, on(d.dimtix)),
        (179, I(d.dimadec)),
        (271, I(d.dimdec)),
        (272, I(d.dimtdec)),
        (273, I(d.dimaltu)),
        (274, I(d.dimalttd)),
        (275, I(d.dimaunit)),
        (277, I(d.dimlunit)),
        (279, I(d.dimtmove)),
        (284, I(d.dimtzin)),
        (285, I(d.dimaltz)),
        (286, I(d.dimalttz)),
        (290, on(d.dimfxlon)),
        (343, H(d.dimblk1)),
        (344, H(d.dimblk2)),
        (371, I(d.dimlwd)),
        (372, I(d.dimlwe)),
    ]
}

/// What `own` has otherwise than `style`, as a dimension's own settings.
fn overrides(style: &DimStyle, own: &DimStyle) -> Option<ExtendedDataRecord> {
    let mut changed = settings(own)
        .into_iter()
        .zip(settings(style))
        .filter(|(own, style)| own != style)
        .map(|(own, _)| own)
        .peekable();
    changed.peek()?;
    let mut data = ExtendedDataRecord::new("ACAD");
    data.add_value(XDataValue::String("DSTYLE".into()));
    data.add_value(XDataValue::ControlString("{".into()));
    for (code, value) in changed {
        data.add_value(XDataValue::Integer16(code));
        data.add_value(value);
    }
    data.add_value(XDataValue::ControlString("}".into()));
    Some(data)
}
