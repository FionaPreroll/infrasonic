// SPDX-License-Identifier: GPL-3.0-only
//! The keyboard shortcuts (UI-keys): each action's keys by default, those changed in Settings › Keyboard, kept in
//! `[keys]` as `"desktop.<action>"` next to the terminal player's, and the key the window gets found as an action.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Weak;

use infrasonic_core::config::KeyList;
use slint::platform::Key;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Desktop, with};
use crate::ui::{App, KeyAction, KeyRow, Keys};

/// The context of the desktop player's entries in `[keys]`.
pub const CONTEXT: &str = "desktop";

/// Every action, in the order of `KeyAction` after `none`, by its name in `[keys]`, and its keys by default.
const ACTIONS: [(KeyAction, &str, &[&str]); 20] = [
    (KeyAction::TogglePause, "toggle_pause", &["Space"]),
    (KeyAction::SeekBack, "seek_back", &["Left"]),
    (KeyAction::SeekForward, "seek_forward", &["Right"]),
    (KeyAction::Previous, "previous", &["Shift-Left"]),
    (KeyAction::Next, "next", &["Shift-Right"]),
    (KeyAction::VolumeUp, "volume_up", &["+", "="]),
    (KeyAction::VolumeDown, "volume_down", &["-"]),
    (KeyAction::Star, "star", &["l"]),
    (KeyAction::Repeat, "repeat", &["r"]),
    (KeyAction::Queue, "queue", &["q"]),
    (KeyAction::Lyrics, "lyrics", &["y"]),
    (KeyAction::Equalizer, "equalizer", &["e"]),
    (KeyAction::Visualizer, "visualizer", &["v"]),
    (KeyAction::PreviousPreset, "previous_preset", &[","]),
    (KeyAction::NextPreset, "next_preset", &["."]),
    (KeyAction::HoldPreset, "hold_preset", &["h"]),
    (KeyAction::FullScreen, "full_screen", &["f"]),
    (KeyAction::Bookmark, "bookmark", &["b"]),
    (KeyAction::Search, "search", &["/"]),
    (KeyAction::Help, "help", &["?"]),
];

/// The keys with names, as `[keys]` writes them and the window sends them; the arrows show as arrows.
const NAMED: [(&str, Key, &str); 17] = [
    ("Space", Key::Space, ""),
    ("Left", Key::LeftArrow, "←"),
    ("Right", Key::RightArrow, "→"),
    ("Up", Key::UpArrow, "↑"),
    ("Down", Key::DownArrow, "↓"),
    ("Enter", Key::Return, "↵"),
    ("Tab", Key::Tab, "Tab"),
    ("Backspace", Key::Backspace, "⌫"),
    ("Del", Key::Delete, "Del"),
    ("Ins", Key::Insert, "Ins"),
    ("Home", Key::Home, "Home"),
    ("End", Key::End, "End"),
    ("PgUp", Key::PageUp, "PgUp"),
    ("PgDn", Key::PageDown, "PgDn"),
    ("F1", Key::F1, "F1"),
    ("F2", Key::F2, "F2"),
    ("F3", Key::F3, "F3"),
];

/// The function keys after F3, which follow one another in Slint's keys.
const MORE_F: std::ops::RangeInclusive<u32> = 4..=12;

/// A key: one with a name (with Shift or without), or a character as typed, where Shift is in the character (`L`,
/// `?`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    key: String,
    shift: bool,
}

impl Combo {
    /// A key as `[keys]` writes it: `"Space"`, `"Shift-Left"`, `"l"`, `"?"`; names in any case.
    pub fn parse(s: &str) -> Option<Self> {
        let (shift, rest) = match s.get(..6) {
            Some(p) if p.eq_ignore_ascii_case("shift-") && s.len() > 6 => (true, &s[6..]),
            _ => (false, s),
        };
        if let Some(name) = named(rest) {
            return Some(Self { key: name, shift });
        }
        let mut chars = rest.chars();
        let c = chars.next()?;
        if chars.next().is_some() || c.is_control() {
            return None;
        }
        // Shift with a character types another one; only letters are known to become capitals.
        let c = if shift { c.to_uppercase().next()? } else { c };
        Some(Self {
            key: c.to_string(),
            shift: false,
        })
    }

    /// The key the window got, by the text of its event and whether Shift is held; `None` for keys that cannot be
    /// given (Esc, Shift and the other modifiers alone, keys without a name).
    pub fn of_event(text: &str, shift: bool) -> Option<Self> {
        let mut chars = text.chars();
        let c = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        if let Some((name, _, _)) = NAMED.iter().find(|(_, k, _)| char::from(*k) == c) {
            return Some(Self {
                key: (*name).to_string(),
                shift,
            });
        }
        if let Some(n) = MORE_F.clone().find(|n| f_key(*n) == Some(c)) {
            return Some(Self {
                key: format!("F{n}"),
                shift,
            });
        }
        if c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c) {
            return None;
        }
        Some(Self {
            key: c.to_string(),
            shift: false,
        })
    }

    /// As `[keys]` writes it.
    pub fn write(&self) -> String {
        if self.shift {
            format!("Shift-{}", self.key)
        } else {
            self.key.clone()
        }
    }

    /// As it shows, with the words for Space and Shift in the language chosen.
    fn label(&self, space: &str, shift: &str) -> String {
        let key = match NAMED.iter().find(|(name, _, _)| *name == self.key) {
            Some(("Space", _, _)) => space.to_string(),
            Some((_, _, shown)) => (*shown).to_string(),
            None => self.key.clone(),
        };
        if self.shift {
            format!("{shift} {key}")
        } else {
            key
        }
    }
}

/// The name of a named key, as `[keys]` writes it, in any case.
fn named(s: &str) -> Option<String> {
    if let Some((name, _, _)) = NAMED
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(s))
    {
        return Some((*name).to_string());
    }
    let alias = match s.to_ascii_lowercase().as_str() {
        "return" => "Enter",
        "delete" => "Del",
        "insert" => "Ins",
        "pageup" => "PgUp",
        "pagedown" => "PgDn",
        _ => "",
    };
    if !alias.is_empty() {
        return Some(alias.to_string());
    }
    let n: u32 = s.strip_prefix(['F', 'f'])?.parse().ok()?;
    MORE_F.contains(&n).then(|| format!("F{n}"))
}

/// Slint's character of function key `n`, from F4 on.
fn f_key(n: u32) -> Option<char> {
    char::from_u32(u32::from(char::from(Key::F4)) + n - 4)
}

/// Each action's keys: the defaults, with the `"desktop.<action>"` entries of `[keys]` instead. An entry that
/// cannot be read keeps the defaults and is logged.
pub fn keymap(keys: &BTreeMap<String, KeyList>) -> Vec<Vec<Combo>> {
    ACTIONS
        .iter()
        .map(|(_, name, defaults)| {
            let Some(list) = keys.get(&format!("{CONTEXT}.{name}")) else {
                return defaults.iter().filter_map(|k| Combo::parse(k)).collect();
            };
            let combos: Option<Vec<Combo>> = list.keys().iter().map(|k| Combo::parse(k)).collect();
            combos.unwrap_or_else(|| {
                tracing::warn!(
                    "[keys] {CONTEXT}.{name}: a key that does not exist; the default keys stay"
                );
                defaults.iter().filter_map(|k| Combo::parse(k)).collect()
            })
        })
        .collect()
}

/// The entries of `[keys]` not for the desktop player, and the desktop player's that differ from the defaults.
fn written(keys: &BTreeMap<String, KeyList>, map: &[Vec<Combo>]) -> BTreeMap<String, KeyList> {
    let mut out: BTreeMap<String, KeyList> = keys
        .iter()
        .filter(|(k, _)| !k.starts_with(&format!("{CONTEXT}.")))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for ((_, name, defaults), combos) in ACTIONS.iter().zip(map) {
        let default: Vec<Combo> = defaults.iter().filter_map(|k| Combo::parse(k)).collect();
        if *combos != default {
            let mut ks: Vec<String> = combos.iter().map(Combo::write).collect();
            let list = if ks.len() == 1 {
                KeyList::One(ks.remove(0))
            } else {
                KeyList::Many(ks)
            };
            out.insert(format!("{CONTEXT}.{name}"), list);
        }
    }
    out
}

fn index(action: KeyAction) -> Option<usize> {
    ACTIONS.iter().position(|(a, _, _)| *a == action)
}

/// The window's keys found as actions, and Settings › Keyboard's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let keys = app.global::<Keys>();
    let w = on();
    keys.on_find(move |text, shift| {
        w.upgrade()
            .and_then(|d| d.try_borrow().ok().map(|d| d.key_action(&text, shift)))
            .unwrap_or(KeyAction::None)
    });
    let w = on();
    keys.on_bind(move |action, text, shift| {
        w.upgrade()
            .and_then(|d| {
                d.try_borrow_mut()
                    .ok()
                    .map(|mut d| d.bind_key(action, &text, shift))
            })
            .unwrap_or(false)
    });
    let w = on();
    keys.on_reset(move |action| with(&w, move |d| d.reset_key(action)));
    let w = on();
    keys.on_reset_all(move || with(&w, |d| d.reset_keys()));
}

impl Desktop {
    /// The action of a key the window got.
    pub fn key_action(&self, text: &str, shift: bool) -> KeyAction {
        let Some(combo) = Combo::of_event(text, shift) else {
            return KeyAction::None;
        };
        self.keymap
            .iter()
            .position(|combos| combos.contains(&combo))
            .map_or(KeyAction::None, |i| ACTIONS[i].0)
    }

    /// Give `action` the key the window got instead of its keys; another action that had it loses it. False where
    /// the key cannot be given.
    pub fn bind_key(&mut self, action: KeyAction, text: &str, shift: bool) -> bool {
        let (Some(i), Some(combo)) = (index(action), Combo::of_event(text, shift)) else {
            return false;
        };
        for combos in &mut self.keymap {
            combos.retain(|c| *c != combo);
        }
        self.keymap[i] = vec![combo];
        self.keys_changed();
        true
    }

    /// The default keys of `action` again; another action that had one of them loses it.
    pub fn reset_key(&mut self, action: KeyAction) {
        let Some(i) = index(action) else { return };
        let defaults: Vec<Combo> = ACTIONS[i]
            .2
            .iter()
            .filter_map(|k| Combo::parse(k))
            .collect();
        for combos in &mut self.keymap {
            combos.retain(|c| !defaults.contains(c));
        }
        self.keymap[i] = defaults;
        self.keys_changed();
    }

    pub fn reset_keys(&mut self) {
        self.keymap = keymap(&BTreeMap::new());
        self.keys_changed();
    }

    fn keys_changed(&mut self) {
        self.config.keys = written(&self.config.keys, &self.keymap);
        self.save();
        self.show_keys();
    }

    /// Every action and its keys, as Settings and the help show them.
    pub(super) fn show_keys(&self) {
        let Some(app) = self.ui() else { return };
        let keys = app.global::<Keys>();
        let (space, shift) = (keys.get_space_word(), keys.get_shift_word());
        let rows: Vec<KeyRow> = ACTIONS
            .iter()
            .zip(&self.keymap)
            .map(|((action, _, defaults), combos)| {
                let default: Vec<Combo> = defaults.iter().filter_map(|k| Combo::parse(k)).collect();
                KeyRow {
                    action: *action,
                    keys: SharedString::from(
                        combos
                            .iter()
                            .map(|c| c.label(&space, &shift))
                            .collect::<Vec<_>>()
                            .join(" / "),
                    ),
                    changed: *combos != default,
                }
            })
            .collect();
        keys.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key) -> String {
        char::from(k).to_string()
    }

    #[test]
    fn keys_are_read_written_and_found_alike() {
        for s in ["Space", "Shift-Left", "l", "?", "F5", "F12", "PgDn", "+"] {
            assert_eq!(Combo::parse(s).map(|c| c.write()).as_deref(), Some(s));
        }
        assert_eq!(Combo::parse("shift-left"), Combo::parse("Shift-Left"));
        assert_eq!(
            Combo::parse("Shift-l").map(|c| c.write()).as_deref(),
            Some("L")
        );
        assert_eq!(Combo::parse("pagedown"), Combo::parse("PgDn"));
        for bad in ["", "Ctrl-x", "Esc", "F13", "ab", "\u{1b}"] {
            assert_eq!(Combo::parse(bad), None, "{bad}");
        }
        // As the window sends them.
        assert_eq!(Combo::of_event(" ", false), Combo::parse("Space"));
        assert_eq!(
            Combo::of_event(&key(Key::LeftArrow), true),
            Combo::parse("Shift-Left")
        );
        assert_eq!(Combo::of_event(&key(Key::F5), false), Combo::parse("F5"));
        assert_eq!(Combo::of_event("?", true), Combo::parse("?"));
        assert_eq!(Combo::of_event("L", true), Combo::parse("L"));
        for none in [
            Key::Escape,
            Key::Shift,
            Key::Control,
            Key::Meta,
            Key::CapsLock,
        ] {
            assert_eq!(Combo::of_event(&key(none), false), None);
        }
        assert_eq!(
            Combo::parse("Shift-Left")
                .map(|c| c.label("Space", "Shift"))
                .as_deref(),
            Some("Shift ←")
        );
    }

    #[test]
    fn the_desktop_keys_in_the_shared_table() {
        let mut keys = BTreeMap::new();
        keys.insert("queue.remove".to_string(), KeyList::One("x".into()));
        keys.insert(
            "desktop.star".to_string(),
            KeyList::Many(vec!["s".into(), "F2".into()]),
        );
        keys.insert("desktop.lyrics".to_string(), KeyList::One("Ctrl-y".into()));
        let map = keymap(&keys);
        let at = |a| index(a).expect("an action");
        assert_eq!(
            map[at(KeyAction::Star)],
            [Combo::parse("s").unwrap(), Combo::parse("F2").unwrap()]
        );
        assert_eq!(
            map[at(KeyAction::Lyrics)],
            [Combo::parse("y").unwrap()],
            "unreadable: the default"
        );
        let out = written(&keys, &map);
        assert_eq!(
            out.keys().collect::<Vec<_>>(),
            ["desktop.star", "queue.remove"],
            "the terminal's kept, defaults left out"
        );
    }
}
