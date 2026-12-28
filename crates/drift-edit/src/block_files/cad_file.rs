//! A DWG or DXF drawing as read, and the parts of it that can be brought in by themselves:
//! the whole drawing, a block it holds, or the plan, front and side of the 3D model it holds.
//! Inserting a block, linking a file and importing one all offer these.

use drift_core::{Appearance, BlockItem, Bounds, DVec2, Instance, LineKind, Units};
use drift_io::dxf::{DxfBlock, DxfImport};
use drift_io::model::{self, Angle, Mesh, Side, cad::CadModel};

use super::{BlockFile, ModelViews};

/// The most curves a part's picture is made of: more than one shows.
const MOST_DRAWN: usize = 200_000;

/// What of a DWG or DXF drawing to bring in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CadPart {
    #[default]
    Whole,
    /// Every view there is of its 3D model, laid out as on a drawing.
    Views,
    /// One of them.
    View(Side),
    /// A block it holds, by the name its copies have for it ([`DxfBlock::name`]).
    Block(String),
}

/// A part of a drawing, to choose it by.
#[derive(Clone, Debug)]
pub struct PartLook {
    pub part: CadPart,
    /// What it is called: a block or a view of the model as [`BlockFile`] names it, none for
    /// the others.
    pub name: String,
    pub items: Vec<BlockItem>,
}

/// A DWG or DXF drawing as read, at full size, with the views of the 3D model it holds, if
/// it holds one ([`drift_io::model::cad`]): faces and meshes have no drawing of their own,
/// and their edges seen from above (which is what the drawing's curves have of them) are no
/// plan. A drawing whose faces are all in one plane holds none: those are flat areas, drawn
/// as 3D faces.
#[derive(Clone, Debug)]
pub struct CadFile {
    /// Its name without its extension.
    stem: String,
    /// Its own curves, texts, hatches and copies.
    import: DxfImport,
    /// Why there are none, where they couldn't be read (but its model could).
    unread: Option<String>,
    views: ModelViews,
    /// The model's size.
    about: Vec<String>,
    /// What of the model was left out, or why it can't be drawn.
    said: Vec<String>,
    /// The model itself, and the millimetres to one of its unit.
    mesh: Option<(Mesh, f64)>,
}

impl CadFile {
    /// The DXF drawing `text` in the file called `file`. One that doesn't say its unit is in
    /// `units`.
    pub fn of_dxf(file: &str, text: &str, units: Units) -> Result<CadFile, String> {
        let flat = drift_io::dxf::read(text, units.length.mm_per_unit());
        Self::with_model(file, flat, &model::cad::model(text), units)
    }

    /// The DWG drawing `bytes` in the file called `file`, decoded once for its curves and its
    /// model.
    pub fn of_dwg(file: &str, bytes: &[u8], units: Units) -> Result<CadFile, String> {
        let unit = units.length.mm_per_unit();
        let (import, text) = crate::underlays::read_dwg_with_text(bytes, unit)?;
        Self::with_model(file, Ok(import), &model::cad::model(&text), units)
    }

    /// `flat` (its curves, or why they can't be read) with the views of `model`. The model is
    /// in the drawing's unit, or in that of `units` where the drawing says none, as its curves
    /// are.
    fn with_model(
        file: &str,
        flat: Result<DxfImport, String>,
        model: &CadModel,
        units: Units,
    ) -> Result<CadFile, String> {
        let plural =
            |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
        let mut said: Vec<String> = Vec::new();
        let unread: usize = model.unread.values().sum();
        if unread > 0 {
            let kinds: Vec<&str> = model.unread.keys().map(String::as_str).collect();
            said.push(format!(
                "{unread} 3D {} ({}) can't be read: export {} as a mesh",
                plural(unread, "solid", "solids"),
                kinds.join(", "),
                plural(unread, "it", "them")
            ));
        }
        // (Thin against its own next size, not against its longest: something stray far
        // off makes a model long, not flat.)
        let (lo, hi) = model.mesh.bounds();
        let mut size = (hi - lo).to_array();
        size.sort_by(f64::total_cmp);
        let is_3d =
            !model.mesh.triangles.is_empty() && size[0] > size[1] * drift_core::tolerance::NEAR;
        let unit_mm = model.unit_mm.unwrap_or(units.length.mm_per_unit());
        let views = is_3d.then(|| BlockFile::model_views(file, &model.mesh, Some(unit_mm), units));
        let (mut made, mut about, mut mesh) = (Vec::new(), Vec::new(), None);
        match views {
            Some(Ok((views, notes))) => {
                if model.hidden > 0 {
                    said.push(format!(
                        "{} 3D {} the drawing doesn't show (off or frozen layers) left out",
                        model.hidden,
                        plural(model.hidden, "object", "objects")
                    ));
                }
                if model.partial {
                    said.push(
                        "the 3D model is too large to read whole: its views show part".into(),
                    );
                }
                (made, about) = (views, notes);
                mesh = Some((model.mesh.clone(), unit_mm));
            }
            Some(Err(why)) => said.push(format!("its 3D model can't be drawn: {why}")),
            None => {}
        }
        let (import, unread) = match flat {
            Ok(import) => (import, None),
            Err(why) if made.is_empty() => return Err(with_said(why, &said)),
            Err(why) => (DxfImport::default(), Some(why)),
        };
        Ok(CadFile {
            stem: file
                .rsplit_once('.')
                .map_or(file, |(stem, _)| stem)
                .to_owned(),
            import,
            unread,
            views: made,
            about,
            said,
            mesh,
        })
    }

    /// Its own curves, texts, hatches and copies, without the views.
    pub fn import(&self) -> &DxfImport {
        &self.import
    }

    /// [`import`](Self::import), taken out.
    pub fn into_import(self) -> DxfImport {
        self.import
    }

    /// The size of the 3D model it holds, in words; none if it holds none.
    pub fn about(&self) -> &[String] {
        &self.about
    }

    /// What of its 3D objects was left out, in words, or why they can't be drawn.
    pub fn said(&self) -> &[String] {
        &self.said
    }

    /// The 3D model it holds, and the millimetres to one of its unit.
    pub fn mesh(&self) -> Option<&(Mesh, f64)> {
        self.mesh.as_ref()
    }

    /// How many views of its 3D model there are: the last of its [`blocks`](Self::blocks).
    pub fn view_count(&self) -> usize {
        self.views.len()
    }

    /// Whether it has anything of its own to draw, besides the views of its model.
    fn has_drawing(&self) -> bool {
        let i = &self.import;
        !(i.entities.is_empty()
            && i.texts.is_empty()
            && i.hatches.is_empty()
            && i.inserts.is_empty()
            && i.xrefs.iter().all(|x| x.inserts.is_empty()))
    }

    /// Whether the drawing is nothing but a copy of one block, as it is, with its base point
    /// at the origin: a block's own file. (Then the block is the whole drawing.)
    fn is_one_block(&self) -> bool {
        let i = &self.import;
        let [copy] = i.inserts.as_slice() else {
            return false;
        };
        i.entities.is_empty()
            && i.texts.is_empty()
            && i.hatches.is_empty()
            && copy.at.length() <= super::SAME
            && (copy.angle, copy.scale, copy.mirror) == (0.0, 1.0, false)
            && (i.blocks.iter()).any(|b| b.name == copy.block && b.texts.is_empty())
    }

    /// The blocks its copies place, in the order they are first placed, each with the name it
    /// has as a block of the drawing ([`drift_io::dxf::add_to_document`] gives them the same):
    /// two that look the same are one, and others called the same are numbered.
    fn held(&self) -> Vec<(String, &DxfBlock)> {
        let defs = self.import.blocks_by_name();
        let mut seen = std::collections::HashSet::new();
        let mut held: Vec<(String, &DxfBlock)> = Vec::new();
        for insert in &self.import.inserts {
            let Some(def) = defs.get(insert.block.as_str()).copied() else {
                continue;
            };
            if !seen.insert(insert.block.as_str()) {
                continue;
            }
            let label = if def.label.is_empty() {
                &def.name
            } else {
                &def.label
            };
            if held.iter().any(|(name, b)| {
                name == label && looks(b) == looks(def) && b.hatches == def.hatches
            }) {
                continue;
            }
            let mut name = label.clone();
            let mut n = 2;
            while held.iter().any(|(has, _)| *has == name) {
                name = format!("{label} ({n})");
                n += 1;
            }
            held.push((name, def));
        }
        held
    }

    /// What can be brought in by itself: the whole drawing, the views of its model (all of
    /// them, then each), and the blocks it holds. One, if there is nothing to choose.
    pub fn parts(&self) -> Vec<PartLook> {
        let mut parts = Vec::new();
        if self.has_drawing() || self.views.is_empty() {
            parts.push(PartLook {
                part: CadPart::Whole,
                name: String::new(),
                items: self.whole_items(),
            });
        }
        if self.views.len() > 1 {
            // (However they are laid out when they come in: this is a picture of them.)
            let views = self.placed_views(None, Angle::Third).into_iter();
            parts.push(PartLook {
                part: CadPart::Views,
                name: String::new(),
                items: views
                    .flat_map(|(items, at)| {
                        let copy = Instance::new(drift_core::BlockId(0), at);
                        items.iter().map(move |i| BlockItem {
                            shape: copy.apply_shape(&i.shape),
                            ..*i
                        })
                    })
                    .collect(),
            });
        }
        parts.extend(self.views.iter().map(|(side, b)| PartLook {
            part: CadPart::View(*side),
            name: b.block.name.clone(),
            items: b.block.items.clone(),
        }));
        if !self.is_one_block() {
            parts.extend(self.held().into_iter().map(|(name, b)| PartLook {
                part: CadPart::Block(b.name.clone()),
                name,
                items: items_of(b.entities.iter().map(|e| e.shape)),
            }));
        }
        parts
    }

    /// The part to start on: the whole drawing, or the views of its model where it has
    /// nothing else to draw.
    pub fn first_part(&self) -> CadPart {
        match self.views.as_slice() {
            _ if self.has_drawing() => CadPart::Whole,
            [] => CadPart::Whole,
            [(side, _)] => CadPart::View(*side),
            _ => CadPart::Views,
        }
    }

    /// The drawing's own curves, with those its copies show.
    fn whole_items(&self) -> Vec<BlockItem> {
        let i = &self.import;
        let defs = i.blocks_by_name();
        let copies = i.inserts.iter().flat_map(|insert| {
            let copy = Instance {
                angle: insert.angle,
                scale: insert.scale,
                mirror: insert.mirror,
                ..Instance::new(drift_core::BlockId(0), insert.at)
            };
            let def = defs.get(insert.block.as_str()).copied();
            def.into_iter()
                .flat_map(|d| &d.entities)
                .map(move |e| copy.apply_shape(&e.shape))
        });
        items_of(i.entities.iter().map(|e| e.shape).chain(copies))
    }

    /// The views of `side`, or all of them, each with where its base point goes: a single
    /// one's at the origin, several laid out as [`model::views`] does, the front view's
    /// middle at the origin.
    fn placed_views(&self, side: Option<Side>, angle: Angle) -> Vec<(&[BlockItem], DVec2)> {
        if side.is_some() {
            return (self.views.iter())
                .filter(|(s, _)| Some(*s) == side)
                .map(|(_, b)| (b.block.items.as_slice(), DVec2::ZERO))
                .collect();
        }
        let size = |side: Side| {
            let view = self.views.iter().find(|(s, _)| *s == side);
            let b = view.map_or(Bounds::EMPTY, |(_, b)| b.block.bounds());
            if b.is_empty() {
                DVec2::ZERO
            } else {
                b.max - b.min
            }
        };
        let (front, plan, right) = (size(Side::Front), size(Side::Top), size(Side::Right));
        let gap = front.max(plan).max(right).max_element() * model::VIEW_GAP;
        let row = front.y.max(right.y);
        let column = front.x.max(plan.x);
        (self.views.iter())
            .map(|(side, b)| {
                let (across, up) = side.cell(angle).unwrap_or((0, 0));
                let at = DVec2::new(
                    f64::from(across) * ((column + right.x) * 0.5 + gap),
                    f64::from(up) * ((row + plan.y) * 0.5 + gap),
                );
                // (The plan's base point is its middle, the others' the middle of what they
                // stand on.)
                let foot = if *side == Side::Top { 0.0 } else { row * 0.5 };
                (b.block.items.as_slice(), at - DVec2::new(0.0, foot))
            })
            .collect()
    }

    /// `part` as a drawing of its own, to come in as any other does: the views laid out for
    /// `angle`. None for the whole drawing, which is [`import`](Self::import), and for a part
    /// it hasn't got.
    pub fn part(&self, part: &CadPart, angle: Angle) -> Option<DxfImport> {
        let side = match part {
            CadPart::Whole => return None,
            CadPart::Block(name) => return self.import.only_block(name),
            CadPart::Views => None,
            CadPart::View(side) => Some(*side),
        };
        let views = self.placed_views(side, angle);
        (!views.is_empty()).then(|| {
            let shapes = views.into_iter();
            model::edges(shapes.flat_map(|(items, at)| items.iter().map(move |i| (i.shape, at))))
        })
    }

    /// What `part` is called as a block ([`BlockFile::named`]); none for the whole drawing
    /// and for all the views together.
    pub fn part_name(&self, part: &CadPart) -> Option<String> {
        match part {
            CadPart::Whole | CadPart::Views => None,
            CadPart::View(side) => {
                let view = self.views.iter().find(|(s, _)| s == side);
                view.map(|(_, b)| b.block.name.clone())
            }
            CadPart::Block(of) => {
                let mut held = self.held().into_iter();
                held.find(|(_, b)| b.name == *of).map(|(name, _)| name)
            }
        }
    }

    /// The drawing's blocks, and after them the views of its model. The notes say the model's
    /// size and what was left out of it; if it can't be drawn, the drawing's own blocks still
    /// come in, and the notes say why.
    pub fn blocks(self, units: Units) -> Result<BlockFile, String> {
        let flat = match self.unread {
            None => BlockFile::of_cad(&self.import, units, &self.stem),
            Some(why) => Err(why),
        };
        let mut file = match flat {
            Ok(file) => file,
            Err(why) if self.views.is_empty() => return Err(with_said(why, &self.said)),
            Err(_) => BlockFile {
                blocks: Vec::new(),
                whole: false,
                left_out: Vec::new(),
                links: Vec::new(),
                notes: Vec::new(),
            },
        };
        file.blocks.extend(self.views.into_iter().map(|(_, b)| b));
        file.notes.extend(self.about);
        file.notes.extend(self.said);
        Ok(file)
    }
}

/// Why nothing could be read, with what was said of its 3D objects.
fn with_said(why: String, said: &[String]) -> String {
    if said.is_empty() {
        why
    } else {
        format!("{why} ({})", said.join("; "))
    }
}

/// How a block's curves look, whatever layer they are on: what tells two apart.
fn looks(b: &DxfBlock) -> Vec<(drift_core::Shape, Appearance)> {
    let curves = b.entities.iter();
    curves
        .map(|e| {
            let look = Appearance {
                color: e.color,
                weight: e.weight,
                line_type: e.line_type,
            };
            (e.shape, look)
        })
        .collect()
}

/// Curves to draw a picture of.
fn items_of(shapes: impl Iterator<Item = drift_core::Shape>) -> Vec<BlockItem> {
    shapes
        .filter(|s| !matches!(s, drift_core::Shape::Point(_)))
        .take(MOST_DRAWN)
        .map(|shape| BlockItem {
            shape,
            style: LineKind::Solid,
            appearance: Appearance::default(),
            under: false,
            hidden: false,
        })
        .collect()
}
