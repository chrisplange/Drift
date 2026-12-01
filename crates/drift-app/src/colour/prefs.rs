//! What the picker keeps for the user between pickers and between runs: the colour model
//! and tab last used, the group shown, the recent picks and the user's own groups. Saved
//! with Drift's other settings (`drift.colours`), not in drawings.

use std::cell::RefCell;

use super::models::Model;

const KEY: &str = "drift.colours";
/// The group a first "+" makes, when the user has none.
pub(crate) const FIRST_GROUP: &str = "My colors";

/// Which group the picker shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum GroupKey {
    /// The open drawing's colours.
    #[default]
    Drawing,
    Recent,
    /// A built-in group, by name.
    Builtin(String),
    /// One of the user's groups, by name.
    User(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UserGroup {
    pub name: String,
    pub colours: Vec<[u8; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Prefs {
    pub model: Model,
    /// The Swatches tab (a tall grid, no sliders), not the Sliders one.
    pub swatches_tab: bool,
    pub group: GroupKey,
    pub recent: Vec<[u8; 3]>,
    pub user: Vec<UserGroup>,
}

thread_local! {
    static PREFS: RefCell<Prefs> = RefCell::new(Prefs::default());
}

/// Read or change the picker's settings.
pub(crate) fn with<R>(f: impl FnOnce(&mut Prefs) -> R) -> R {
    PREFS.with(|p| f(&mut p.borrow_mut()))
}

pub(crate) fn load(storage: &dyn eframe::Storage) {
    if let Some(text) = storage.get_string(KEY) {
        with(|p| *p = Prefs::from_text(&text));
    }
}

pub(crate) fn save(storage: &mut dyn eframe::Storage) {
    storage.set_string(KEY, with(|p| p.to_text()));
}

fn hexes(colours: &[[u8; 3]]) -> String {
    colours
        .iter()
        .map(|c| super::hex(drift_core::Rgb(*c)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_hexes(text: &str) -> Vec<[u8; 3]> {
    text.split_whitespace()
        .filter_map(|h| super::parse_hex(h).map(|c| c.0))
        .collect()
}

/// A group's name as kept: one line, no tabs.
pub(crate) fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Prefs {
    /// One setting a line: `model hsl`, `group builtin Tailwind`, `recent #AABBCC …`,
    /// `user <name>\t#AABBCC …`.
    pub(crate) fn to_text(&self) -> String {
        let mut out = format!("model {}\n", self.model.key());
        out += &format!(
            "tab {}\n",
            if self.swatches_tab {
                "swatches"
            } else {
                "sliders"
            }
        );
        out += &match &self.group {
            GroupKey::Drawing => "group drawing\n".to_owned(),
            GroupKey::Recent => "group recent\n".to_owned(),
            GroupKey::Builtin(n) => format!("group builtin {n}\n"),
            GroupKey::User(n) => format!("group user {n}\n"),
        };
        out += &format!("recent {}\n", hexes(&self.recent));
        for g in &self.user {
            out += &format!("user {}\t{}\n", clean_name(&g.name), hexes(&g.colours));
        }
        out
    }

    /// What [`Prefs::to_text`] wrote; anything it doesn't know is passed over.
    pub(crate) fn from_text(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "model" => p.model = Model::parse(rest.trim()).unwrap_or_default(),
                "tab" => p.swatches_tab = rest.trim() == "swatches",
                "group" => {
                    let (kind, name) = rest.split_once(' ').unwrap_or((rest, ""));
                    p.group = match kind {
                        "recent" => GroupKey::Recent,
                        "builtin" => GroupKey::Builtin(name.to_owned()),
                        "user" => GroupKey::User(name.to_owned()),
                        _ => GroupKey::Drawing,
                    };
                }
                "recent" => p.recent = parse_hexes(rest),
                "user" => {
                    let (name, colours) = rest.split_once('\t').unwrap_or((rest, ""));
                    let name = clean_name(name);
                    if !name.is_empty() && p.user.iter().all(|g| g.name != name) {
                        p.user.push(UserGroup {
                            name,
                            colours: parse_hexes(colours),
                        });
                    }
                }
                _ => {}
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved() {
        let p = Prefs {
            model: Model::Oklch,
            swatches_tab: true,
            group: GroupKey::User("Brand blues".into()),
            recent: vec![[1, 2, 3], [0xff, 0, 0x80]],
            user: vec![
                UserGroup {
                    name: "Brand blues".into(),
                    colours: vec![[0, 0x40, 0xff]],
                },
                UserGroup {
                    name: "Empty".into(),
                    colours: vec![],
                },
            ],
        };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        assert_eq!(Prefs::from_text(""), Prefs::default());
        assert_eq!(
            Prefs::from_text("model cmyk\nnonsense\ngroup builtin Tailwind").group,
            GroupKey::Builtin("Tailwind".into())
        );
        assert_eq!(clean_name(" a\tb\nc "), "a b c");
    }
}
