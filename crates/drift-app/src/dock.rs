//! Where the side panels are: docked as tabs at either side of the canvas, floating over it
//! (alone, or stacked one above another in a window), or hidden. This is the layout state
//! only (no egui), so it can be tested directly; the panels themselves are drawn in
//! `app::dock_ui`.

use std::collections::{HashMap, HashSet};

/// A panel that can be docked, floated or hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Inspector,
    Parameters,
    Layers,
    Sheets,
    Blocks,
}

impl Panel {
    pub const ALL: [Panel; 5] = [
        Panel::Inspector,
        Panel::Parameters,
        Panel::Layers,
        Panel::Sheets,
        Panel::Blocks,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Panel::Inspector => "Inspector",
            Panel::Parameters => "Parameters",
            Panel::Layers => "Layers",
            Panel::Sheets => "Sheets",
            Panel::Blocks => "Blocks",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Panel::Inspector => "The selection's geometry, appearance, relations and dimensions",
            Panel::Parameters => "Variables, options and pinned measurements",
            Panel::Layers => "Layers and underlays",
            Panel::Sheets => "Sheets, title blocks and output",
            Panel::Blocks => "Blocks and their copies",
        }
    }

    /// Name in saved preferences.
    pub fn key(self) -> &'static str {
        match self {
            Panel::Inspector => "inspector",
            Panel::Parameters => "parameters",
            Panel::Layers => "layers",
            Panel::Sheets => "sheets",
            Panel::Blocks => "blocks",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Panel::ALL.into_iter().find(|p| p.key() == s)
    }
}

/// A side of the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// Where a panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Dock(Side),
    Float,
    Hidden,
}

/// The panel layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Tabs in each dock (left, right), in order.
    pub docks: [Vec<Panel>; 2],
    /// The shown tab of each dock.
    pub active: [Option<Panel>; 2],
    /// A collapsed dock shows only a rail of icons.
    pub collapsed: [bool; 2],
    /// Floating windows, each a stack of panels from top to bottom.
    pub floating: Vec<Vec<Panel>>,
    /// Where each hidden panel was, so showing it again puts it back.
    pub last: HashMap<Panel, Place>,
    /// The dock each panel was last in: where a floating panel goes back to when closed.
    pub home: HashMap<Panel, Side>,
    /// Each stacked floating panel's share of its window's height, once a divider has been
    /// dragged (until then a stack shares its height by what the panels hold).
    pub weights: HashMap<Panel, f32>,
    /// Stacked floating panels folded to just their header.
    pub folded: HashSet<Panel>,
    /// Where each panel's floating window last stood (its top left, in points): floated
    /// again, it goes back there if that is free.
    pub spots: HashMap<Panel, (f32, f32)>,
    /// The panel each dock keeps above its tabs, in sight whichever tab is in front (the
    /// Inspector over the lists, by default). It is one of the dock's panels; a dock too
    /// short for two shows it as a tab like the rest.
    pub top: [Option<Panel>; 2],
    /// The tab in front under each dock's kept panel (`active` is the front of them all,
    /// the kept one included, for when the dock shows only tabs).
    pub low: [Option<Panel>; 2],
    /// The kept panel's share of its dock's height.
    pub share: [f32; 2],
    /// Whether each dock's kept panel is folded to its header, the tabs under it taking the
    /// rest of the dock. (A dock too short for two shows it as a tab, open.)
    pub shut: [bool; 2],
    /// Whether each dock is showing its kept panel over its tabs just now (it has the
    /// height): set as the docks are drawn, not saved.
    pub stacked: [bool; 2],
}

/// The kept panel's share of its dock's height until its divider is dragged.
pub const TOP_SHARE: f32 = 0.42;

/// What [`TOP_SHARE`] was at first. The share is saved whether or not the divider was
/// dragged, so a saved one that is just this is the old default, not the user's choice.
const OLD_TOP_SHARE: f32 = 0.52;

impl Default for Layout {
    /// Everything in the right dock: the inspector kept above the other panels' tabs, the
    /// layers in front of those (and the inspector in front of them all where the dock
    /// shows only tabs).
    fn default() -> Self {
        Self {
            docks: [Vec::new(), Panel::ALL.to_vec()],
            active: [None, Some(Panel::Inspector)],
            collapsed: [false, false],
            floating: Vec::new(),
            last: HashMap::new(),
            home: HashMap::new(),
            weights: HashMap::new(),
            folded: HashSet::new(),
            spots: HashMap::new(),
            top: [None, Some(Panel::Inspector)],
            low: [None, Some(Panel::Layers)],
            share: [TOP_SHARE; 2],
            shut: [false, false],
            stacked: [false, false],
        }
    }
}

impl Layout {
    pub fn place(&self, p: Panel) -> Place {
        if self.docks[0].contains(&p) {
            Place::Dock(Side::Left)
        } else if self.docks[1].contains(&p) {
            Place::Dock(Side::Right)
        } else if self.floating.iter().any(|s| s.contains(&p)) {
            Place::Float
        } else {
            Place::Hidden
        }
    }

    pub fn dock(&self, side: Side) -> &[Panel] {
        &self.docks[side.index()]
    }

    /// The panel a dock keeps above its tabs: one of its panels, with another to tab under
    /// it.
    pub fn kept(&self, side: Side) -> Option<Panel> {
        let i = side.index();
        self.top[i].filter(|p| self.docks[i].len() > 1 && self.docks[i].contains(p))
    }

    /// The tabs under a dock's kept panel: its panels but that one.
    pub fn tabs_under(&self, side: Side) -> Vec<Panel> {
        let kept = self.kept(side);
        let all = self.docks[side.index()].iter().copied();
        all.filter(|p| Some(*p) != kept).collect()
    }

    /// The tab in front under a dock's kept panel.
    pub fn front_under(&self, side: Side) -> Option<Panel> {
        let i = side.index();
        let tabs = self.tabs_under(side);
        [self.active[i], self.low[i]]
            .into_iter()
            .flatten()
            .find(|p| tabs.contains(p))
            .or(tabs.first().copied())
    }

    /// The tab in front of a dock that shows only tabs.
    pub fn front(&self, side: Side) -> Option<Panel> {
        let i = side.index();
        self.active[i]
            .filter(|p| self.docks[i].contains(p))
            .or(self.docks[i].first().copied())
    }

    /// Bring a docked panel to the front of its dock's tabs.
    pub fn bring_front(&mut self, p: Panel) {
        let Place::Dock(side) = self.place(p) else {
            return;
        };
        let i = side.index();
        // (Over its tabs, the kept panel is in sight already: the tab in front stays.)
        if !(self.stacked[i] && self.kept(side) == Some(p)) {
            self.active[i] = Some(p);
        }
        if self.kept(side) != Some(p) {
            self.low[i] = Some(p);
        }
    }

    /// Keep a docked panel above its dock's tabs (in place of the one kept there), or let
    /// it go back among them.
    pub fn keep_above(&mut self, p: Panel, keep: bool) {
        let Place::Dock(side) = self.place(p) else {
            return;
        };
        let i = side.index();
        self.shut[i] = false;
        if keep {
            self.top[i] = Some(p);
            self.settle_kept();
        } else if self.top[i] == Some(p) {
            self.top[i] = None;
        }
    }

    /// Fold a dock's kept panel to its header, or open it again.
    pub fn toggle_kept(&mut self, side: Side) {
        let i = side.index();
        self.shut[i] = !self.shut[i] && self.kept(side).is_some();
    }

    /// Whether `p` is kept above its dock's tabs and folded to its header there.
    pub fn is_shut(&self, p: Panel) -> bool {
        matches!(self.place(p), Place::Dock(side)
            if self.shut[side.index()]
                && self.stacked[side.index()]
                && self.kept(side) == Some(p))
    }

    /// The tab remembered as in front under a kept panel is one of the dock's. (A kept
    /// panel that has left its dock is kept again when it comes back, unless another has
    /// been kept there since.)
    fn settle_kept(&mut self) {
        for i in 0..2 {
            if !self.low[i].is_some_and(|p| self.docks[i].contains(&p)) {
                self.low[i] = None;
            }
        }
    }

    /// Whether the panel can be seen: in front in an open dock (or kept above its tabs and
    /// not folded there, or in front of those), or floating.
    pub fn is_shown(&self, p: Panel) -> bool {
        match self.place(p) {
            Place::Dock(side) => {
                let i = side.index();
                let front = if self.stacked[i] && self.kept(side).is_some() {
                    (self.kept(side) == Some(p) && !self.shut[i])
                        || self.front_under(side) == Some(p)
                } else {
                    self.active[i] == Some(p)
                };
                front && !self.collapsed[i]
            }
            Place::Float => true,
            Place::Hidden => false,
        }
    }

    /// Take a panel out of wherever it is, fixing up its dock's front tab (and unfolding it).
    fn take(&mut self, p: Panel) {
        self.folded.remove(&p);
        for i in 0..2 {
            if let Some(at) = self.docks[i].iter().position(|q| *q == p) {
                self.docks[i].remove(at);
                if self.top[i] == Some(p) {
                    self.shut[i] = false;
                }
                if self.active[i] == Some(p) {
                    let next = at.min(self.docks[i].len().saturating_sub(1));
                    self.active[i] = self.docks[i].get(next).copied();
                }
            }
        }
        for stack in &mut self.floating {
            stack.retain(|q| *q != p);
        }
        self.floating.retain(|s| !s.is_empty());
        self.settle_kept();
    }

    /// The floating stack a panel is in.
    pub fn stack_of(&self, p: Panel) -> Option<&[Panel]> {
        self.floating
            .iter()
            .find(|s| s.contains(&p))
            .map(Vec::as_slice)
    }

    /// Float `p` in the stack `onto` is in, just above or (`below`) just below it. Nothing
    /// happens if `onto` isn't floating or is `p` itself.
    pub fn stack(&mut self, p: Panel, onto: Panel, below: bool) {
        if p == onto || self.place(onto) != Place::Float {
            return;
        }
        let was = self.place(p);
        if let Place::Dock(side) = was {
            if side == Side::Left {
                self.home.insert(p, side);
            } else {
                self.home.remove(&p);
            }
        }
        self.take(p);
        if let Some(stack) = self.floating.iter_mut().find(|s| s.contains(&onto)) {
            let at = stack.iter().position(|q| *q == onto).unwrap_or(0) + usize::from(below);
            stack.insert(at, p);
        }
    }

    /// Move a panel: into a dock (at `index`, or last) in front, floating, or hidden.
    pub fn move_to(&mut self, p: Panel, place: Place, index: Option<usize>) {
        let was = self.place(p);
        if place == Place::Hidden && was != Place::Hidden {
            self.last.insert(p, was);
        }
        // Reordering within a dock: the index counts the panel itself.
        let index = match (was, place, index) {
            (Place::Dock(a), Place::Dock(b), Some(i)) if a == b => {
                let from = self.docks[a.index()].iter().position(|q| *q == p);
                Some(match from {
                    Some(from) if from < i => i - 1,
                    _ => i,
                })
            }
            (_, _, i) => i,
        };
        self.take(p);
        match place {
            Place::Dock(side) => {
                // Only the left is recorded; anything else is at home on the right.
                if side == Side::Left {
                    self.home.insert(p, side);
                } else {
                    self.home.remove(&p);
                }
                let i = side.index();
                let at = index
                    .unwrap_or(self.docks[i].len())
                    .min(self.docks[i].len());
                self.docks[i].insert(at, p);
                self.active[i] = Some(p);
                self.collapsed[i] = false;
            }
            Place::Float => self.floating.push(vec![p]),
            Place::Hidden => {}
        }
        self.settle_kept();
    }

    /// The dock a floating panel came from (the right one if it never was docked).
    pub fn home(&self, p: Panel) -> Side {
        self.home.get(&p).copied().unwrap_or(Side::Right)
    }

    /// Put a floating panel back in the dock it came from.
    pub fn redock(&mut self, p: Panel) {
        self.move_to(p, Place::Dock(self.home(p)), None);
    }

    /// Bring a panel into view: [`Self::come_forward`], and open if it was folded above its
    /// dock's tabs.
    pub fn show(&mut self, p: Panel) {
        self.come_forward(p);
        if let Place::Dock(side) = self.place(p)
            && self.kept(side) == Some(p)
        {
            self.shut[side.index()] = false;
        }
    }

    /// Bring a panel to the front of its dock (opening the dock), or back where it was if
    /// hidden. One folded above its dock's tabs stays folded.
    pub fn come_forward(&mut self, p: Panel) {
        match self.place(p) {
            Place::Dock(side) => {
                self.bring_front(p);
                self.collapsed[side.index()] = false;
            }
            Place::Float => {}
            Place::Hidden => {
                let back = self
                    .last
                    .get(&p)
                    .copied()
                    .filter(|b| *b != Place::Hidden)
                    .unwrap_or(Place::Dock(Side::Right));
                self.move_to(p, back, None);
            }
        }
    }

    /// Show a panel, or hide it if it is already in view.
    pub fn toggle(&mut self, p: Panel) {
        if self.is_shown(p) {
            self.move_to(p, Place::Hidden, None);
        } else {
            self.show(p);
        }
    }

    /// Preferences as `key=value` pairs for the view settings string.
    pub fn prefs(&self) -> Vec<String> {
        let list = |v: &[Panel]| v.iter().map(|p| p.key()).collect::<Vec<_>>().join(",");
        let stacks = self
            .floating
            .iter()
            .map(|s| list(s))
            .collect::<Vec<_>>()
            .join("|");
        let active = |a: Option<Panel>| a.map_or("", Panel::key);
        let mut out = vec![
            format!("dock_left={}", list(&self.docks[0])),
            format!("dock_right={}", list(&self.docks[1])),
            format!("dock_stacks={stacks}"),
            format!("dock_front_left={}", active(self.active[0])),
            format!("dock_front_right={}", active(self.active[1])),
            format!(
                "dock_collapsed={}{}",
                u8::from(self.collapsed[0]),
                u8::from(self.collapsed[1])
            ),
        ];
        out.push(format!(
            "dock_top={},{}",
            active(self.top[0]),
            active(self.top[1])
        ));
        out.push(format!(
            "dock_low={},{}",
            active(self.low[0]),
            active(self.low[1])
        ));
        out.push(format!("dock_share={},{}", self.share[0], self.share[1]));
        out.push(format!(
            "dock_shut={}{}",
            u8::from(self.shut[0]),
            u8::from(self.shut[1])
        ));
        let mut last: Vec<String> = self
            .last
            .iter()
            .filter(|(p, _)| self.place(**p) == Place::Hidden)
            .map(|(p, place)| {
                let at = match place {
                    Place::Dock(side) => side.name(),
                    Place::Float => "float",
                    Place::Hidden => "hidden",
                };
                format!("{}:{at}", p.key())
            })
            .collect();
        last.sort();
        out.push(format!("dock_last={}", last.join(",")));
        // Only the left needs saying: the right is the default.
        let mut home: Vec<&str> = self
            .home
            .iter()
            .filter(|(_, side)| **side == Side::Left)
            .map(|(p, _)| p.key())
            .collect();
        home.sort_unstable();
        out.push(format!("dock_home_left={}", home.join(",")));
        let mut weights: Vec<String> = self
            .weights
            .iter()
            .map(|(p, w)| format!("{}:{w}", p.key()))
            .collect();
        weights.sort();
        out.push(format!("dock_weights={}", weights.join(",")));
        let mut folded: Vec<&str> = self.folded.iter().map(|p| p.key()).collect();
        folded.sort_unstable();
        out.push(format!("dock_folded={}", folded.join(",")));
        let mut spots: Vec<String> = self
            .spots
            .iter()
            .map(|(p, (x, y))| format!("{}:{}:{}", p.key(), x.round(), y.round()))
            .collect();
        spots.sort();
        out.push(format!("dock_spots={}", spots.join(",")));
        out
    }

    /// Fold a floating panel to its header, or open it again. With every panel of a stack
    /// folded (or one floating alone), its window is just the headers.
    pub fn toggle_fold(&mut self, p: Panel) {
        if !self.folded.remove(&p) && self.stack_of(p).is_some() {
            self.folded.insert(p);
        }
    }

    /// The shares of a stack's height its panels were given by dragging its dividers, if any
    /// were (a panel that joined since gets an average share).
    pub fn stack_weights(&self, stack: &[Panel]) -> Option<Vec<f32>> {
        let known: Vec<f32> = stack
            .iter()
            .filter_map(|p| self.weights.get(p).copied())
            .collect();
        if known.is_empty() {
            return None;
        }
        let mean = known.iter().sum::<f32>() / known.len() as f32;
        Some(
            stack
                .iter()
                .map(|p| self.weights.get(p).copied().unwrap_or(mean))
                .collect(),
        )
    }

    /// Read the layout back from `(key, value)` pairs (see [`Layout::prefs`]). Without any
    /// dock keys the layout is left as it is.
    pub fn apply(&mut self, pairs: &[(&str, &str)]) {
        if !pairs.iter().any(|(k, _)| k.starts_with("dock_")) {
            return;
        }
        let mut layout = Layout {
            docks: [Vec::new(), Vec::new()],
            active: [None, None],
            collapsed: [false, false],
            floating: Vec::new(),
            last: HashMap::new(),
            home: HashMap::new(),
            weights: HashMap::new(),
            folded: HashSet::new(),
            spots: HashMap::new(),
            top: [None, None],
            low: [None, None],
            share: [TOP_SHARE; 2],
            shut: [false, false],
            stacked: self.stacked,
        };
        let pair = |v: &str| -> [Option<Panel>; 2] {
            let mut parts = v.split(',').map(Panel::parse);
            [parts.next().flatten(), parts.next().flatten()]
        };
        let panels = |v: &str| -> Vec<Panel> { v.split(',').filter_map(Panel::parse).collect() };
        for (key, value) in pairs {
            match *key {
                "dock_left" => layout.docks[0] = panels(value),
                "dock_right" => layout.docks[1] = panels(value),
                // Stacks of floating panels, '|' between them.
                "dock_stacks" => {
                    layout.floating = value
                        .split('|')
                        .map(panels)
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                // Before stacks: each floating panel on its own.
                "dock_float" if !pairs.iter().any(|(k, _)| *k == "dock_stacks") => {
                    layout.floating = panels(value).into_iter().map(|p| vec![p]).collect();
                }
                "dock_top" => layout.top = pair(value),
                "dock_low" => layout.low = pair(value),
                "dock_share" => {
                    for (i, part) in value.split(',').take(2).enumerate() {
                        if let Ok(share) = part.parse::<f32>()
                            && share.is_finite()
                        {
                            let old = (share - OLD_TOP_SHARE).abs() < 1e-4;
                            layout.share[i] = if old {
                                TOP_SHARE
                            } else {
                                share.clamp(0.1, 0.9)
                            };
                        }
                    }
                }
                "dock_front_left" => layout.active[0] = Panel::parse(value),
                "dock_front_right" => layout.active[1] = Panel::parse(value),
                "dock_collapsed" => {
                    let b = value.as_bytes();
                    layout.collapsed = [b.first() == Some(&b'1'), b.get(1) == Some(&b'1')];
                }
                "dock_shut" => {
                    let b = value.as_bytes();
                    layout.shut = [b.first() == Some(&b'1'), b.get(1) == Some(&b'1')];
                }
                "dock_weights" => {
                    for entry in value.split(',') {
                        if let Some((p, w)) = entry.split_once(':')
                            && let (Some(p), Ok(w)) = (Panel::parse(p), w.parse::<f32>())
                            && w.is_finite()
                            && w > 0.0
                        {
                            layout.weights.insert(p, w);
                        }
                    }
                }
                "dock_folded" => layout.folded = panels(value).into_iter().collect(),
                "dock_spots" => {
                    for entry in value.split(',') {
                        let mut parts = entry.split(':');
                        if let (Some(p), Some(x), Some(y)) =
                            (parts.next(), parts.next(), parts.next())
                            && let (Some(p), Ok(x), Ok(y)) =
                                (Panel::parse(p), x.parse::<f32>(), y.parse::<f32>())
                            && x.is_finite()
                            && y.is_finite()
                        {
                            layout.spots.insert(p, (x, y));
                        }
                    }
                }
                "dock_home_left" => {
                    for p in panels(value) {
                        layout.home.insert(p, Side::Left);
                    }
                }
                "dock_last" => {
                    for entry in value.split(',') {
                        let Some((p, at)) = entry.split_once(':') else {
                            continue;
                        };
                        let place = match at {
                            "left" => Place::Dock(Side::Left),
                            "right" => Place::Dock(Side::Right),
                            "float" => Place::Float,
                            _ => continue,
                        };
                        if let Some(p) = Panel::parse(p) {
                            layout.last.insert(p, place);
                        }
                    }
                }
                _ => {}
            }
        }
        // Each panel in one place only.
        let mut seen = Vec::new();
        let [left, right] = &mut layout.docks;
        for list in [left, right].into_iter().chain(layout.floating.iter_mut()) {
            list.retain(|p| {
                let new = !seen.contains(p);
                seen.push(*p);
                new
            });
        }
        layout.floating.retain(|s| !s.is_empty());
        for i in 0..2 {
            if !layout.active[i].is_some_and(|a| layout.docks[i].contains(&a)) {
                layout.active[i] = layout.docks[i].first().copied();
            }
        }
        // A panel in the left dock is at home there, whatever was saved.
        for p in layout.docks[0].clone() {
            layout.home.insert(p, Side::Left);
        }
        layout.home.retain(|_, side| *side == Side::Left);
        // Only stacked panels fold, and never all of a stack.
        let mut folded = HashSet::new();
        for stack in layout.floating.iter().filter(|s| s.len() > 1) {
            let mut open = stack.len();
            for p in stack {
                if open > 1 && layout.folded.contains(p) {
                    folded.insert(*p);
                    open -= 1;
                }
            }
        }
        layout.folded = folded;
        // Saved before a dock kept a panel above its tabs, and as it came: the inspector
        // is kept there, as it comes now. (A layout the user arranged is left as arranged.)
        let before = !pairs.iter().any(|(k, _)| *k == "dock_top");
        if before
            && layout.docks[0].is_empty()
            && layout.docks[1] == Panel::ALL
            && layout.floating.is_empty()
        {
            layout.top[1] = Some(Panel::Inspector);
            layout.low[1] = layout.active[1]
                .filter(|p| *p != Panel::Inspector)
                .or(Some(Panel::Layers));
        }
        layout.settle_kept();
        for side in [Side::Left, Side::Right] {
            layout.shut[side.index()] &= layout.kept(side).is_some();
        }
        *self = layout;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_move_between_docks_float_and_hide() {
        let mut l = Layout::default();
        assert!(l.is_shown(Panel::Inspector));
        assert!(!l.is_shown(Panel::Layers));
        // Docking on the left brings it to the front there; the right keeps its front tab.
        l.move_to(Panel::Layers, Place::Dock(Side::Left), None);
        assert_eq!(l.dock(Side::Left), [Panel::Layers]);
        assert!(l.is_shown(Panel::Layers) && l.is_shown(Panel::Inspector));
        // Moving the front tab out shows its neighbour.
        l.move_to(Panel::Inspector, Place::Float, None);
        assert_eq!(l.active[1], Some(Panel::Parameters));
        assert!(l.is_shown(Panel::Inspector));
        // Hidden panels come back where they were.
        l.toggle(Panel::Inspector);
        assert_eq!(l.place(Panel::Inspector), Place::Hidden);
        l.toggle(Panel::Inspector);
        assert_eq!(l.place(Panel::Inspector), Place::Float);
        // A docked tab behind another is shown, not hidden, by toggling.
        l.toggle(Panel::Sheets);
        assert_eq!(l.active[1], Some(Panel::Sheets));
        // A collapsed dock opens to show the panel.
        l.collapsed[1] = true;
        assert!(!l.is_shown(Panel::Sheets));
        l.show(Panel::Sheets);
        assert!(!l.collapsed[1]);
        // The last tab out leaves an empty dock with no front tab.
        l.move_to(Panel::Layers, Place::Dock(Side::Right), Some(0));
        assert!(l.dock(Side::Left).is_empty() && l.active[0].is_none());
        assert_eq!(l.dock(Side::Right)[0], Panel::Layers);
    }

    #[test]
    fn a_floating_panel_goes_home_when_closed() {
        let mut l = Layout::default();
        l.move_to(Panel::Layers, Place::Dock(Side::Left), None);
        l.move_to(Panel::Layers, Place::Float, None);
        l.move_to(Panel::Blocks, Place::Float, None);
        l.redock(Panel::Layers);
        l.redock(Panel::Blocks);
        assert_eq!(l.place(Panel::Layers), Place::Dock(Side::Left));
        assert_eq!(l.place(Panel::Blocks), Place::Dock(Side::Right));
        // Back in front, so the click that closed the window shows where it went.
        assert!(l.is_shown(Panel::Layers) && l.is_shown(Panel::Blocks));
    }

    #[test]
    fn tabs_reorder_within_a_dock() {
        let mut l = Layout::default();
        // Inspector, Parameters, Layers, Sheets, Blocks: drop Inspector before Sheets.
        l.move_to(Panel::Inspector, Place::Dock(Side::Right), Some(3));
        assert_eq!(
            l.dock(Side::Right),
            [
                Panel::Parameters,
                Panel::Layers,
                Panel::Inspector,
                Panel::Sheets,
                Panel::Blocks
            ]
        );
        l.move_to(Panel::Blocks, Place::Dock(Side::Right), Some(0));
        assert_eq!(l.dock(Side::Right)[0], Panel::Blocks);
    }

    #[test]
    fn floating_panels_stack_and_come_apart() {
        let mut l = Layout::default();
        l.move_to(Panel::Layers, Place::Float, None);
        // A docked tab stacked below a floating panel joins its window.
        l.stack(Panel::Blocks, Panel::Layers, true);
        assert_eq!(l.floating, [vec![Panel::Layers, Panel::Blocks]]);
        assert_eq!(l.place(Panel::Blocks), Place::Float);
        assert!(!l.dock(Side::Right).contains(&Panel::Blocks));
        // Another above the first.
        l.stack(Panel::Sheets, Panel::Layers, false);
        assert_eq!(
            l.stack_of(Panel::Blocks),
            Some([Panel::Sheets, Panel::Layers, Panel::Blocks].as_slice())
        );
        // Pulled out to float alone: its own window; the stack keeps the rest.
        l.move_to(Panel::Layers, Place::Float, None);
        assert_eq!(
            l.floating,
            [vec![Panel::Sheets, Panel::Blocks], vec![Panel::Layers]]
        );
        // Docked: out of its stack; an emptied stack is gone.
        l.move_to(Panel::Layers, Place::Dock(Side::Left), None);
        assert_eq!(l.floating.len(), 1);
        // Closing a stacked panel sends it home; it remembers where it came from.
        l.redock(Panel::Blocks);
        assert_eq!(l.place(Panel::Blocks), Place::Dock(Side::Right));
        // Stacking onto a docked panel, or onto itself, does nothing.
        l.stack(Panel::Sheets, Panel::Inspector, true);
        l.stack(Panel::Sheets, Panel::Sheets, true);
        assert_eq!(l.floating, [vec![Panel::Sheets]]);
    }

    #[test]
    fn layout_survives_a_round_trip() {
        let mut l = Layout::default();
        l.move_to(Panel::Layers, Place::Dock(Side::Left), None);
        l.move_to(Panel::Inspector, Place::Float, None);
        l.stack(Panel::Blocks, Panel::Inspector, true);
        l.move_to(Panel::Sheets, Place::Hidden, None);
        l.collapsed[0] = true;
        l.active[1] = Some(Panel::Parameters);
        l.weights.insert(Panel::Inspector, 1.25);
        l.weights.insert(Panel::Blocks, 0.75);
        l.spots.insert(Panel::Inspector, (812.0, 96.0));
        l.spots.insert(Panel::Layers, (40.0, 300.0));
        l.toggle_fold(Panel::Blocks);
        assert!(l.folded.contains(&Panel::Blocks));
        // The other one folds too (the window shrinks to the headers), and opens again.
        l.toggle_fold(Panel::Inspector);
        assert!(l.folded.contains(&Panel::Inspector));
        l.toggle_fold(Panel::Inspector);
        assert!(!l.folded.contains(&Panel::Inspector));
        let prefs = l.prefs();
        let pairs: Vec<(&str, &str)> = prefs.iter().filter_map(|s| s.split_once('=')).collect();
        let mut back = Layout::default();
        back.apply(&pairs);
        assert_eq!(back, l);
        // Floating panels saved before stacks: each on its own.
        let mut old = Layout::default();
        old.apply(&[("dock_right", "inspector"), ("dock_float", "layers,blocks")]);
        assert_eq!(old.floating, [vec![Panel::Layers], vec![Panel::Blocks]]);
        // Old preferences without dock keys leave the default alone.
        let mut d = Layout::default();
        d.apply(&[("grid", "1")]);
        assert_eq!(d, Layout::default());
    }

    #[test]
    fn a_dock_keeps_a_panel_over_its_tabs_where_it_has_the_height() {
        let mut l = Layout::default();
        assert_eq!(l.kept(Side::Right), Some(Panel::Inspector));
        assert_eq!(l.front_under(Side::Right), Some(Panel::Layers));
        // A short dock shows only tabs: the inspector in front, as it was.
        assert!(l.is_shown(Panel::Inspector) && !l.is_shown(Panel::Layers));
        l.show(Panel::Sheets);
        assert!(l.is_shown(Panel::Sheets) && !l.is_shown(Panel::Inspector));
        // A tall one shows the kept panel and the tab in front under it.
        l.stacked[1] = true;
        assert!(l.is_shown(Panel::Inspector) && l.is_shown(Panel::Sheets));
        assert!(!l.is_shown(Panel::Layers));
        l.show(Panel::Blocks);
        assert!(l.is_shown(Panel::Inspector) && l.is_shown(Panel::Blocks));
        // Asked for, the kept panel leaves the tab in front where it is.
        l.show(Panel::Inspector);
        assert_eq!(l.front_under(Side::Right), Some(Panel::Blocks));
        assert_eq!(
            l.tabs_under(Side::Right),
            [
                Panel::Parameters,
                Panel::Layers,
                Panel::Sheets,
                Panel::Blocks
            ]
        );
        // Another is kept in its place; none is, and the dock is tabs again.
        l.keep_above(Panel::Layers, true);
        assert_eq!(l.kept(Side::Right), Some(Panel::Layers));
        assert!(l.tabs_under(Side::Right).contains(&Panel::Inspector));
        l.keep_above(Panel::Layers, false);
        assert_eq!(l.kept(Side::Right), None);
        // The kept panel hidden and shown again is kept again; alone in a dock it isn't.
        let mut l = Layout::default();
        l.stacked[1] = true;
        l.toggle(Panel::Inspector);
        assert_eq!(l.kept(Side::Right), None);
        l.show(Panel::Inspector);
        assert_eq!(l.kept(Side::Right), Some(Panel::Inspector));
        for p in [
            Panel::Parameters,
            Panel::Layers,
            Panel::Sheets,
            Panel::Blocks,
        ] {
            l.move_to(p, Place::Dock(Side::Left), None);
        }
        assert_eq!(l.kept(Side::Right), None);
        assert!(l.is_shown(Panel::Inspector));
    }

    #[test]
    fn the_kept_panel_is_saved_and_an_untouched_old_layout_gets_one() {
        let mut l = Layout::default();
        l.keep_above(Panel::Sheets, true);
        l.show(Panel::Blocks);
        l.share[1] = 0.4;
        let prefs = l.prefs();
        let pairs: Vec<(&str, &str)> = prefs.iter().filter_map(|s| s.split_once('=')).collect();
        let mut back = Layout::default();
        back.apply(&pairs);
        assert_eq!(back, l);
        assert_eq!(back.kept(Side::Right), Some(Panel::Sheets));
        // Saved before docks kept a panel, as it came: the inspector is kept, the tab that
        // was in front stays in front under it.
        let mut old = Layout::default();
        old.apply(&[
            ("dock_left", ""),
            ("dock_right", "inspector,parameters,layers,sheets,blocks"),
            ("dock_front_right", "sheets"),
        ]);
        assert_eq!(old.kept(Side::Right), Some(Panel::Inspector));
        assert_eq!(old.front_under(Side::Right), Some(Panel::Sheets));
        // One the user had arranged is left as arranged.
        let mut own = Layout::default();
        own.apply(&[
            ("dock_left", "layers"),
            ("dock_right", "inspector,parameters,sheets,blocks"),
        ]);
        assert_eq!(own.kept(Side::Right), None);
    }

    #[test]
    fn the_first_default_share_saved_is_not_taken_for_a_dragged_one() {
        let read = |v: &str| {
            let mut l = Layout::default();
            l.apply(&[
                ("dock_right", "inspector,sheets"),
                ("dock_top", ",inspector"),
                ("dock_share", v),
            ]);
            l.share
        };
        assert_eq!(read("0.52,0.52"), [TOP_SHARE; 2]);
        assert_eq!(read("0.52,0.6"), [TOP_SHARE, 0.6]);
        assert_eq!(read("0.5,0.53"), [0.5, 0.53]);
    }

    #[test]
    fn a_kept_panel_folds_and_opens_when_asked_for() {
        let mut l = Layout::default();
        l.stacked[1] = true;
        l.toggle_kept(Side::Right);
        assert!(l.is_shut(Panel::Inspector) && !l.is_shown(Panel::Inspector));
        assert!(l.is_shown(Panel::Layers));
        // Saved, and read back.
        let prefs = l.prefs();
        let pairs: Vec<(&str, &str)> = prefs.iter().filter_map(|s| s.split_once('=')).collect();
        let mut back = Layout::default();
        back.stacked[1] = true;
        back.apply(&pairs);
        assert_eq!(back, l);
        // Brought forward it stays folded; asked for by name it opens, not hides.
        l.come_forward(Panel::Inspector);
        assert!(l.is_shut(Panel::Inspector));
        l.toggle(Panel::Inspector);
        assert!(l.is_shown(Panel::Inspector));
        // Another kept in its place, or itself floated and docked again, is open.
        l.toggle_kept(Side::Right);
        l.keep_above(Panel::Sheets, true);
        assert!(l.is_shown(Panel::Sheets));
        l.toggle_kept(Side::Right);
        l.move_to(Panel::Sheets, Place::Float, None);
        l.redock(Panel::Sheets);
        assert!(l.is_shown(Panel::Sheets) && !l.is_shut(Panel::Sheets));
        // A dock too short for both shows it as a tab, open.
        let mut short = Layout::default();
        short.toggle_kept(Side::Right);
        assert!(!short.is_shut(Panel::Inspector) && short.is_shown(Panel::Inspector));
    }
}
