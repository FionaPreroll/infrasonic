// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's presets as the page keeps them: favourites, skipped presets, the user's own
//! lists and which list plays ([`PresetLibrary`]), their names and categories, and the colours of
//! a cover for the cover scheme.
//!
//! A preset is known by its id: its path in the collection, such as `Fractal/Name.milk`, so that
//! it stays the same across updates of the collection; the visualizer's own scenes are
//! `builtin:…` ([`OSCILLOSCOPE`], [`WATERFALL`]).

use std::collections::BTreeSet;

use infrasonic_visualizer::{OSCILLOSCOPE, Order, WATERFALL};
use serde::{Deserialize, Serialize};

/// The directory of the browser's storage (origin private file system) that holds the archives.
pub const STORE_DIR: &str = "visualizer";

/// Lists the visualizer can play from, by key: all presets, the favourites, the scenes, a
/// category of the collection (`category:Fractal`) or a list of the user's own (`list:<id>`);
/// the skipped presets only for the preset browser.
pub const ALL: &str = "all";
pub const FAVORITES: &str = "favorites";
pub const SKIPPED: &str = "skipped";
pub const BUILTIN: &str = "builtin";
pub const CATEGORY: &str = "category:";
pub const LIST: &str = "list:";

/// Lists of the user's own, presets in one, and presets marked as favourite or skipped, at most.
pub const MAX_LISTS: usize = 200;
pub const MAX_LIST_PRESETS: usize = 2_000;
pub const MAX_MARKED: usize = 50_000;
const MAX_NAME: usize = 100;

/// The name of a preset of the collections: its file name without `.milk`.
pub fn preset_name(id: &str) -> &str {
    let base = id.rsplit('/').next().unwrap_or(id);
    match base.len().checked_sub(5) {
        Some(n) if base.is_char_boundary(n) && base[n..].eq_ignore_ascii_case(".milk") => {
            &base[..n]
        }
        _ => base,
    }
}

/// The category of a preset: its folders, such as "Dancer › Lasers"; none for the scenes.
pub fn preset_category(id: &str) -> Option<String> {
    id.rsplit_once('/')
        .map(|(dirs, _)| dirs.replace('/', " › "))
}

/// The category a preset's automatic list goes by: its first folder.
pub fn top_category(id: &str) -> Option<&str> {
    id.split_once('/').map(|(c, _)| c).filter(|c| !c.is_empty())
}

/// A list of the user's own: presets in the order they were put.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetList {
    pub id: String,
    pub name: String,
    pub presets: Vec<String>,
}

/// Favourites, skipped presets and the user's preset lists, and which list plays. A favourite is
/// never skipped and a skipped preset never a favourite; skipped presets are left out of every
/// list, the user's own too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetLibrary {
    pub favorites: BTreeSet<String>,
    pub skipped: BTreeSet<String>,
    pub lists: Vec<PresetList>,
    pub playing: String,
    /// Lists (by key) played in their order; the others are shuffled.
    pub in_order: BTreeSet<String>,
}

impl Default for PresetLibrary {
    fn default() -> Self {
        Self {
            favorites: BTreeSet::new(),
            skipped: BTreeSet::new(),
            lists: Vec::new(),
            playing: ALL.into(),
            in_order: BTreeSet::new(),
        }
    }
}

fn name_of(name: &str) -> Option<String> {
    let n: String = name.trim().chars().take(MAX_NAME).collect();
    (!n.is_empty()).then_some(n)
}

impl PresetLibrary {
    /// The library saved as `json`, within the limits; an empty one if it cannot be read.
    pub fn from_json(json: &str) -> Self {
        let mut l: Self = serde_json::from_str(json).unwrap_or_default();
        let trim = |s: &mut BTreeSet<String>, max: usize| {
            while s.len() > max {
                s.pop_last();
            }
        };
        trim(&mut l.favorites, MAX_MARKED);
        trim(&mut l.skipped, MAX_MARKED);
        trim(&mut l.in_order, MAX_LISTS + 64);
        l.lists.truncate(MAX_LISTS);
        for list in &mut l.lists {
            list.name = list.name.chars().take(MAX_NAME).collect();
            list.presets.truncate(MAX_LIST_PRESETS);
        }
        l
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn favorite(&mut self, id: &str, on: bool) {
        if !on {
            self.favorites.remove(id);
        } else if self.favorites.len() < MAX_MARKED {
            self.favorites.insert(id.to_owned());
            self.skipped.remove(id);
        }
    }

    pub fn skip(&mut self, id: &str, on: bool) {
        if !on {
            self.skipped.remove(id);
        } else if self.skipped.len() < MAX_MARKED {
            self.skipped.insert(id.to_owned());
            self.favorites.remove(id);
        }
    }

    pub fn list(&self, key: &str) -> Option<&PresetList> {
        let id = key.strip_prefix(LIST)?;
        self.lists.iter().find(|l| l.id == id)
    }

    fn list_mut(&mut self, key: &str) -> Option<&mut PresetList> {
        let id = key.strip_prefix(LIST)?;
        self.lists.iter_mut().find(|l| l.id == id)
    }

    /// A new, empty list named `name` with id `id`; its key, or none if there are too many or
    /// the name is empty.
    pub fn new_list(&mut self, name: &str, id: &str) -> Option<String> {
        let name = name_of(name)?;
        if self.lists.len() >= MAX_LISTS || self.lists.iter().any(|l| l.id == id) {
            return None;
        }
        self.lists.push(PresetList {
            id: id.to_owned(),
            name,
            presets: Vec::new(),
        });
        Some(format!("{LIST}{id}"))
    }

    pub fn rename(&mut self, key: &str, name: &str) {
        if let (Some(name), Some(l)) = (name_of(name), self.list_mut(key)) {
            l.name = name;
        }
    }

    pub fn delete(&mut self, key: &str) {
        self.lists.retain(|l| format!("{LIST}{}", l.id) != key);
        if self.playing == key {
            self.playing = ALL.into();
        }
        self.in_order.remove(key);
    }

    /// Add `ids` at the end of the list, those it does not hold yet.
    pub fn add(&mut self, key: &str, ids: &[String]) {
        if let Some(l) = self.list_mut(key) {
            for id in ids {
                if l.presets.len() >= MAX_LIST_PRESETS {
                    break;
                }
                if !l.presets.contains(id) {
                    l.presets.push(id.clone());
                }
            }
        }
    }

    pub fn remove(&mut self, key: &str, id: &str) {
        if let Some(l) = self.list_mut(key) {
            l.presets.retain(|p| p != id);
        }
    }

    /// Move the preset at `from` in the list to `to`.
    pub fn move_preset(&mut self, key: &str, from: usize, to: usize) {
        if let Some(l) = self.list_mut(key)
            && from < l.presets.len()
            && to < l.presets.len()
        {
            let p = l.presets.remove(from);
            l.presets.insert(to, p);
        }
    }

    pub fn play(&mut self, key: &str) {
        self.playing = key.to_owned();
    }

    pub fn shuffled(&self, key: &str) -> bool {
        !self.in_order.contains(key)
    }

    pub fn shuffle(&mut self, key: &str, on: bool) {
        if on {
            self.in_order.remove(key);
        } else {
            self.in_order.insert(key.to_owned());
        }
    }

    /// The presets of the list `key`, in its order, from `all` (every preset id, as the
    /// visualizer has them).
    pub fn presets(&self, key: &str, all: &[String]) -> Vec<String> {
        match key {
            ALL => all.to_vec(),
            FAVORITES => all
                .iter()
                .filter(|id| self.favorites.contains(*id))
                .cloned()
                .collect(),
            SKIPPED => all
                .iter()
                .filter(|id| self.skipped.contains(*id))
                .cloned()
                .collect(),
            BUILTIN => vec![OSCILLOSCOPE.into(), WATERFALL.into()],
            _ => match key.strip_prefix(CATEGORY) {
                Some(c) => all
                    .iter()
                    .filter(|id| top_category(id) == Some(c))
                    .cloned()
                    .collect(),
                None => self
                    .list(key)
                    .map(|l| l.presets.clone())
                    .unwrap_or_default(),
            },
        }
    }

    /// The presets the list `key` plays: those of `all` that are not skipped, in "All" the scenes
    /// only if `scenes_in_all`.
    pub fn playable(&self, key: &str, all: &[String], scenes_in_all: bool) -> Vec<String> {
        let known: BTreeSet<&str> = all.iter().map(String::as_str).collect();
        self.presets(key, all)
            .into_iter()
            .filter(|id| {
                known.contains(id.as_str())
                    && !self.skipped.contains(id)
                    && (scenes_in_all || key != ALL || (id != OSCILLOSCOPE && id != WATERFALL))
            })
            .collect()
    }

    /// What the visualizer plays: the list that plays (all if it is gone), in its order or
    /// shuffled.
    pub fn order(&self, all: &[String], scenes_in_all: bool) -> Order {
        let key = if self.playing.starts_with(LIST) && self.list(&self.playing).is_none() {
            ALL
        } else {
            self.playing.as_str()
        };
        Order {
            list: (key != ALL).then(|| self.presets(key, all)),
            shuffle: self.shuffled(key),
            skipped: self.skipped.iter().cloned().collect(),
            scenes_in_all,
        }
    }
}

/// Two colours of a cover from its RGBA `pixels`: a dark one from the darker half and a bright
/// one from the most colourful quarter of the lighter half, each brought to a fixed brightness so
/// that the scheme runs from dark to bright on any cover.
pub fn cover_colours(pixels: &[u8]) -> ([u8; 3], [u8; 3]) {
    let mut px: Vec<[u8; 3]> = pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
    let lum = |c: &[u8; 3]| 30 * u32::from(c[0]) + 59 * u32::from(c[1]) + 11 * u32::from(c[2]);
    let chroma = |c: &[u8; 3]| c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0);
    px.sort_by_key(lum);
    let half = px.len() / 2;
    let mut light = px[half..].to_vec();
    light.sort_by_key(|c| std::cmp::Reverse(chroma(c)));
    (
        mean(&px[..half.max(1).min(px.len())], 90),
        mean(&light[..(light.len() / 4).max(1).min(light.len())], 255),
    )
}

/// The mean colour of `pixels`, scaled so that its strongest channel is `top`; gray if there are
/// none or all are black.
fn mean(pixels: &[[u8; 3]], top: u8) -> [u8; 3] {
    let mut sums = [0u64; 3];
    for c in pixels {
        for (s, v) in sums.iter_mut().zip(c) {
            *s += u64::from(*v);
        }
    }
    let strongest = sums.iter().copied().max().unwrap_or(0);
    if strongest == 0 {
        return [top; 3];
    }
    sums.map(|s| (s as f64 / strongest as f64 * f64::from(top)).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn names_and_categories() {
        assert_eq!(preset_name("Dancer/Lasers/A - b.milk"), "A - b");
        assert_eq!(preset_name("loose.MILK"), "loose");
        assert_eq!(preset_name(OSCILLOSCOPE), OSCILLOSCOPE);
        assert_eq!(
            preset_category("Dancer/Lasers/x.milk").as_deref(),
            Some("Dancer › Lasers")
        );
        assert_eq!(preset_category("x.milk"), None);
        assert_eq!(top_category("Dancer/Lasers/x.milk"), Some("Dancer"));
        assert_eq!(top_category(WATERFALL), None);
    }

    #[test]
    fn a_favourite_is_never_skipped_and_skipped_presets_play_nowhere() {
        let all = ids(&["A/1.milk", "A/2.milk", "B/3.milk", OSCILLOSCOPE, WATERFALL]);
        let mut l = PresetLibrary::default();
        l.favorite("A/1.milk", true);
        l.skip("A/1.milk", true);
        assert!(l.favorites.is_empty() && l.skipped.contains("A/1.milk"));
        l.favorite("A/2.milk", true);
        assert_eq!(l.presets(FAVORITES, &all), ids(&["A/2.milk"]));
        assert_eq!(l.playable("category:A", &all, true), ids(&["A/2.milk"]));
        assert_eq!(l.playable(ALL, &all, false), ids(&["A/2.milk", "B/3.milk"]));
        assert_eq!(l.presets(SKIPPED, &all), ids(&["A/1.milk"]));
        let o = l.order(&all, true);
        assert_eq!(
            (o.list, o.shuffle, o.skipped),
            (None, true, ids(&["A/1.milk"]))
        );
    }

    #[test]
    fn own_lists_keep_their_order_and_survive_a_reload() {
        let all = ids(&["A/1.milk", "A/2.milk", "B/3.milk"]);
        let mut l = PresetLibrary::default();
        assert_eq!(l.new_list("  ", "x"), None);
        let key = l.new_list(" Mine ", "x").expect("list");
        l.add(
            &key,
            &ids(&["B/3.milk", "A/1.milk", "B/3.milk", "gone.milk"]),
        );
        l.move_preset(&key, 0, 1);
        assert_eq!(
            l.presets(&key, &all),
            ids(&["A/1.milk", "B/3.milk", "gone.milk"])
        );
        assert_eq!(l.playable(&key, &all, true), ids(&["A/1.milk", "B/3.milk"]));
        l.play(&key);
        l.shuffle(&key, false);
        let o = l.order(&all, true);
        assert_eq!(
            o.list.as_deref(),
            Some(&ids(&["A/1.milk", "B/3.milk", "gone.milk"])[..])
        );
        assert!(!o.shuffle);
        l.rename(&key, "Ours");
        let back = PresetLibrary::from_json(&l.to_json());
        assert_eq!(back, l);
        assert_eq!(back.lists[0].name, "Ours");
        l.delete(&key);
        assert_eq!((l.playing.as_str(), l.lists.len()), (ALL, 0));
        assert_eq!(
            PresetLibrary::from_json("not json"),
            PresetLibrary::default()
        );
    }

    #[test]
    fn cover_colours_come_from_its_shadows_and_its_brightest_colours() {
        // half black-blue, half bright red and some white
        let mut px = Vec::new();
        for _ in 0..50 {
            px.extend([0, 0, 40, 255]);
        }
        for i in 0..50 {
            px.extend(if i < 20 {
                [250, 10, 10, 255]
            } else {
                [240, 240, 240, 255]
            });
        }
        let (dark, bright) = cover_colours(&px);
        assert_eq!(dark, [0, 0, 90]);
        assert_eq!(bright, [255, 10, 10]);
        assert_eq!(cover_colours(&[]), ([90; 3], [255; 3]));
        assert_eq!(cover_colours(&[0, 0, 0, 255]), ([90; 3], [255; 3]));
    }
}
