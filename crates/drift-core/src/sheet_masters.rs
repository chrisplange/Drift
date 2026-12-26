//! Title block masters: a title block, and guide lines, that any number of sheets share.

use std::sync::Arc;

use glam::DVec2;

use crate::sheets::{Sheet, TitleBlock};
use crate::title_template::TitleBlockTemplate;

/// Stable identifier of a title block master, numbered with the named styles, view templates,
/// rooms and keynotes (`h7`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetMasterId(pub u32);

impl std::fmt::Display for SheetMasterId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "h{}", self.0)
    }
}

/// The farthest a guide is from the paper's edge (mm), and the most there are each way.
pub const FARTHEST_GUIDE: f64 = 5000.0;
pub const MOST_GUIDES: usize = 100;
/// Guides nearer each other than this (mm) are one.
const ONE_GUIDE: f64 = 0.01;

/// Guide lines on a sheet, drawn on screen only: those up the paper by how far they are from its
/// left edge, and those across it by how far from its bottom edge (mm).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guides {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

impl Guides {
    /// Those at a place in x (0), or in y (1).
    pub fn along(&self, k: usize) -> &[f64] {
        if k == 0 { &self.x } else { &self.y }
    }

    pub fn along_mut(&mut self, k: usize) -> &mut Vec<f64> {
        if k == 0 { &mut self.x } else { &mut self.y }
    }

    pub fn is_empty(&self) -> bool {
        self.x.is_empty() && self.y.is_empty()
    }

    /// As a master keeps them: in order, each once, and none where no paper is.
    pub fn settled(&self) -> Self {
        let keep = |all: &[f64]| {
            let there = |v: &f64| v.is_finite() && (0.0..=FARTHEST_GUIDE).contains(v);
            let mut out: Vec<f64> = all.iter().copied().filter(there).collect();
            out.sort_by(f64::total_cmp);
            out.dedup_by(|b, a| *b - *a < ONE_GUIDE);
            out.truncate(MOST_GUIDES);
            out
        };
        Self {
            x: keep(&self.x),
            y: keep(&self.y),
        }
    }

    /// Those on a paper of `size` (mm).
    pub fn on(&self, size: DVec2) -> Self {
        let on = |k: usize| {
            let all = self.along(k).iter().copied();
            all.filter(|v| (0.0..=size[k]).contains(v)).collect()
        };
        Self { x: on(0), y: on(1) }
    }
}

/// A title block and guide lines that sheets share. What a sheet on it shows is written on the
/// sheet too (see [`crate::Document::set_sheet_master`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SheetMaster {
    pub name: String,
    pub title_block: TitleBlock,
    pub template: Option<Arc<TitleBlockTemplate>>,
    pub guides: Guides,
}

impl SheetMaster {
    /// One with the title block `sheet` has.
    pub fn of(name: impl Into<String>, sheet: &Sheet) -> Self {
        Self {
            name: name.into(),
            title_block: sheet.title_block,
            template: sheet.template().and(sheet.template.clone()),
            guides: Guides::default(),
        }
    }

    pub fn set_template(&mut self, template: Arc<TitleBlockTemplate>) {
        self.title_block = template.fallback();
        self.template = Some(template);
    }

    pub fn set_title_block(&mut self, title_block: TitleBlock) {
        (self.title_block, self.template) = (title_block, None);
    }

    /// Whether `sheet` has its title block.
    pub fn fits(&self, sheet: &Sheet) -> bool {
        let same = match (&self.template, &sheet.template) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (None, None) => true,
            _ => false,
        };
        self.title_block == sheet.title_block && same
    }

    /// Have `sheet` show its title block. (Not by [`Sheet::set_template`], which is a title block of
    /// the sheet's own.)
    pub fn give(&self, sheet: &mut Sheet) {
        sheet.title_block = self.title_block;
        sheet.template.clone_from(&self.template);
    }
}

/// Why a master can't be kept as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetMasterError {
    Blank,
    Taken,
}

impl std::fmt::Display for SheetMasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SheetMasterError::Blank => "A title block master needs a name",
            SheetMasterError::Taken => "Another title block master has that name",
        })
    }
}

impl std::error::Error for SheetMasterError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guides_are_kept_in_order_once_each() {
        let g = Guides {
            x: vec![210.0, 30.0, 30.001, f64::NAN, -1.0, 9000.0],
            y: (0..300).map(f64::from).collect(),
        }
        .settled();
        assert_eq!(g.x, [30.0, 210.0]);
        assert_eq!(g.y.len(), MOST_GUIDES);
        assert_eq!(g.on(DVec2::new(100.0, 10.0)).x, [30.0]);
        assert_eq!(g.on(DVec2::new(100.0, 10.0)).y.len(), 11);
        assert_eq!(g.settled(), g);
    }
}
