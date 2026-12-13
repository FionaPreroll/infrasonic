// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's presets: the one on screen in the bar over the picture, and the Presets tab with the list that
//! plays, favorites, skipped presets, one's own lists, the song's preset and the scenes' settings. The library of
//! presets is kept in `visualizer/presets.json` in the data directory, as the Android app keeps it.

use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use infrasonic_core::settings::{self as shared, Afterglow, ScopeView};
use infrasonic_visualizer::library::{
    ALL, BUILTIN, CATEGORY, FAVORITES, LIST, PresetLibrary, preset_category, top_category,
};
use infrasonic_visualizer::{
    OSCILLOSCOPE, Scheme, Settings as VisSettings, Visualizer, WATERFALL, cover_colours,
    preset_name, scenes, scheme_colours,
};
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use super::Desktop;
use crate::ui::{Ask, Library, Player, PresetRow, PresetSource, Vis as VisUi};

/// The longest library file read.
const MAX_LIBRARY_FILE: u64 = 8 << 20;

/// The colours to choose for a scene, in the order the swatches show them.
const SCHEMES: [shared::Scheme; 9] = [
    shared::Scheme::Phosphor,
    shared::Scheme::Amber,
    shared::Scheme::Ice,
    shared::Scheme::Fire,
    shared::Scheme::Magma,
    shared::Scheme::Viridis,
    shared::Scheme::Rainbow,
    shared::Scheme::Gray,
    shared::Scheme::Cover,
];

/// The visualizer and what is kept of its presets.
pub struct Vis {
    visualizer: Arc<Visualizer>,
    library: PresetLibrary,
    path: PathBuf,
    /// Every preset, as the visualizer has them.
    all: Vec<String>,
    /// The lists to play from, by key, as the select shows them.
    sources: Vec<String>,
    /// The presets the list shows.
    rows: Rc<VecModel<PresetRow>>,
    query: String,
    /// The preset on screen and whether it is held, as last shown.
    now: (Option<String>, bool),
    /// The visualizer shows; the song it was told of.
    showing: bool,
    song: Option<String>,
    /// The preset skipped last, while the note offers to undo it; a new list takes this preset.
    skipped: Option<String>,
    adding: Option<String>,
    /// The cover the scenes take their colours from, by song.
    cover_of: Option<String>,
    cover: Option<([u8; 3], [u8; 3])>,
}

impl std::fmt::Debug for Vis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vis")
            .field("presets", &self.all.len())
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

/// The library in `path`; an empty one where there is none or it cannot be read.
fn load(path: &std::path::Path) -> PresetLibrary {
    let mut json = String::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(MAX_LIBRARY_FILE).read_to_string(&mut json);
    }
    PresetLibrary::from_json(&json)
}

fn scene(id: &str) -> i32 {
    match id {
        OSCILLOSCOPE => 1,
        WATERFALL => 2,
        _ => 0,
    }
}

/// A swatch of `scheme`: its colours from quiet to loud, left to right.
fn swatch(scheme: Scheme) -> Image {
    let colours = scheme_colours(scheme);
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(64, 1);
    for (i, px) in pixels.make_mut_slice().iter_mut().enumerate() {
        let at = i * 4 * 4;
        if let Some(c) = colours.get(at..at + 3) {
            *px = Rgba8Pixel::new(c[0], c[1], c[2], 255);
        }
    }
    Image::from_rgba8(pixels)
}

impl Desktop {
    /// Play `visualizer` with the presets kept and the settings of the scenes.
    pub fn attach_visualizer(&mut self, visualizer: Arc<Visualizer>) {
        let path = self.data_dir.join("visualizer").join("presets.json");
        self.vis = Some(Vis {
            all: visualizer.presets(),
            visualizer,
            library: load(&path),
            path,
            sources: Vec::new(),
            rows: Rc::default(),
            query: String::new(),
            now: (None, false),
            showing: false,
            song: None,
            skipped: None,
            adding: None,
            cover_of: None,
            cover: None,
        });
        if let (Some(app), Some(vis)) = (self.ui(), &self.vis) {
            app.global::<VisUi>().set_rows(ModelRc::from(
                Rc::clone(&vis.rows) as Rc<dyn slint::Model<Data = PresetRow>>
            ));
        }
        self.send_vis_settings();
        self.send_order();
        self.show_presets();
    }

    /// The visualizer's settings: how long a preset stays and blends, the delay, the scenes.
    fn send_vis_settings(&self) {
        let Some(vis) = &self.vis else { return };
        let v = &self.config.visualizer;
        let (oscilloscope, waterfall) = scenes(v, vis.cover);
        vis.visualizer.set_settings(VisSettings {
            preset_seconds: v.seconds as f32,
            transition_seconds: v.blend as f32 / 10.0,
            delay_ms: v.delay_ms,
            oscilloscope,
            waterfall,
            ..VisSettings::default()
        });
    }

    /// Let the visualizer play the list that plays now.
    fn send_order(&self) {
        let Some(vis) = &self.vis else { return };
        let order = vis
            .library
            .order(&vis.all, self.config.visualizer.scenes_in_all);
        vis.visualizer.set_order(order);
    }

    /// Change the library, keep it and let the visualizer and the tab follow.
    fn edit_presets(&mut self, change: impl FnOnce(&mut PresetLibrary)) {
        let Some(vis) = &mut self.vis else { return };
        change(&mut vis.library);
        let written = vis
            .path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let part = vis.path.with_extension("part");
                std::fs::write(&part, vis.library.to_json())
                    .and_then(|()| std::fs::rename(&part, &vis.path))
            });
        if let Err(e) = written {
            tracing::warn!("cannot keep the presets in {}: {e}", vis.path.display());
        }
        self.send_order();
        self.show_presets();
    }

    fn preset_row(&self, id: &str) -> PresetRow {
        let Some(vis) = &self.vis else {
            return PresetRow::default();
        };
        PresetRow {
            id: id.into(),
            name: preset_name(id).into(),
            category: preset_category(id).unwrap_or_default().into(),
            scene: scene(id),
            favorite: vis.library.favorites.contains(id),
            skipped: vis.library.skipped.contains(id),
        }
    }

    /// The song playing, if there is one.
    fn song_playing_id(&self) -> Option<String> {
        self.now
            .as_ref()
            .map(|(id, _)| id.clone())
            .filter(|id| !id.is_empty())
    }

    /// Show the presets: the one on screen, the lists to play from, the presets of the one that plays.
    pub fn show_presets(&mut self) {
        let Some(app) = self.ui() else { return };
        let Some(vis) = &mut self.vis else { return };
        let ui = app.global::<VisUi>();
        let l = &vis.library;
        let categories: std::collections::BTreeSet<&str> =
            vis.all.iter().filter_map(|id| top_category(id)).collect();
        let mut sources = vec![
            (ALL.to_owned(), String::new(), 1, true),
            (FAVORITES.to_owned(), String::new(), 2, false),
            (BUILTIN.to_owned(), String::new(), 3, false),
        ];
        sources.extend(
            categories
                .iter()
                .enumerate()
                .map(|(i, c)| (format!("{CATEGORY}{c}"), (*c).to_owned(), 0, i == 0)),
        );
        let own: Vec<(String, String, i32, bool)> = l
            .lists
            .iter()
            .enumerate()
            .map(|(i, list)| (format!("{LIST}{}", list.id), list.name.clone(), 0, i == 0))
            .collect();
        sources.extend(own.iter().cloned());
        let playing = if l.playing.is_empty() || !sources.iter().any(|s| s.0 == l.playing) {
            ALL
        } else {
            l.playing.as_str()
        };
        let source = sources.iter().position(|s| s.0 == playing).unwrap_or(0);
        let entry = |(key, name, kind, first): (String, String, i32, bool)| PresetSource {
            key: key.into(),
            name: name.into(),
            kind,
            first,
        };
        ui.set_lists(ModelRc::new(VecModel::from(
            own.into_iter().map(entry).collect::<Vec<_>>(),
        )));
        vis.sources = sources.iter().map(|s| s.0.clone()).collect();
        ui.set_sources(ModelRc::new(VecModel::from(
            sources.into_iter().map(entry).collect::<Vec<_>>(),
        )));
        ui.set_source(source as i32);
        ui.set_shuffled(l.shuffled(playing));
        ui.set_own(playing.starts_with(LIST));
        let scenes_in_all = self.config.visualizer.scenes_in_all;
        let ids: Vec<String> = l
            .presets(playing, &vis.all)
            .into_iter()
            .filter(|id| scenes_in_all || playing != ALL || scene(id) == 0)
            .collect();
        ui.set_total(ids.len() as i32);
        ui.set_skipped(ids.iter().filter(|id| l.skipped.contains(*id)).count() as i32);
        let query = vis.query.to_lowercase();
        let shown: Vec<String> = ids
            .into_iter()
            .filter(|id| query.is_empty() || id.to_lowercase().contains(&query))
            .collect();
        let rows: Vec<PresetRow> = shown.iter().map(|id| self.preset_row(id)).collect();
        if let Some(vis) = &self.vis {
            vis.rows.set_vec(rows);
        }
        self.show_now();
        self.show_scenes();
    }

    /// The preset on screen, whether it is held and whether it is the song's.
    fn show_now(&mut self) {
        let Some(app) = self.ui() else { return };
        let song = self.song_playing_id();
        let Some(vis) = &mut self.vis else { return };
        let current = vis.visualizer.current_preset();
        let held = vis.visualizer.held();
        vis.now = (current.clone(), held);
        let for_song = song
            .as_ref()
            .zip(current.as_ref())
            .is_some_and(|(s, p)| vis.library.songs.get(s) == Some(p));
        let ui = app.global::<VisUi>();
        ui.set_now(
            current
                .as_deref()
                .map(|id| self.preset_row(id))
                .unwrap_or_default(),
        );
        ui.set_held(held);
        ui.set_for_song(for_song);
    }

    /// The scenes' settings and their colours.
    fn show_scenes(&self) {
        let (Some(app), Some(vis)) = (self.ui(), &self.vis) else {
            return;
        };
        let ui = app.global::<VisUi>();
        let v = &self.config.visualizer;
        let index = |s: shared::Scheme| SCHEMES.iter().position(|x| *x == s).unwrap_or(0) as i32;
        ui.set_scope_view(match v.scope_view {
            ScopeView::Wave => 0,
            ScopeView::Stereo => 1,
            ScopeView::Xy => 2,
        });
        ui.set_afterglow(match v.afterglow {
            Afterglow::Off => 0,
            Afterglow::Short => 1,
            Afterglow::Long => 2,
        });
        ui.set_grid(v.grid);
        ui.set_bold(v.bold);
        ui.set_scope_scheme(index(v.scope_scheme));
        ui.set_fall_seconds(v.fall_seconds as i32);
        ui.set_fall_scheme(index(v.fall_scheme));
        let swatches: Vec<Image> = SCHEMES
            .iter()
            .map(|s| {
                let v = shared::Visualizer {
                    scope_scheme: *s,
                    ..shared::Visualizer::default()
                };
                swatch(scenes(&v, vis.cover).0.scheme)
            })
            .collect();
        ui.set_schemes(ModelRc::new(VecModel::from(swatches)));
    }

    /// Follow the visualizer: the preset on screen, a song it has just come up for, the cover's colours.
    pub fn follow_visualizer(&mut self) {
        let Some(app) = self.ui() else { return };
        let showing = app.global::<Player>().get_visualizer();
        let song = self.song_playing_id();
        let cover = app.global::<Player>().get_now().cover;
        let Some(vis) = &mut self.vis else { return };
        if showing && !vis.showing {
            vis.all = vis.visualizer.presets();
            vis.visualizer
                .song_playing(song.as_deref(), &vis.library, false);
            vis.song.clone_from(&song);
        }
        vis.showing = showing;
        // The scenes' cover colours, once the cover is there.
        let covered = song.clone().filter(|_| cover.size().width > 0);
        if covered != vis.cover_of {
            vis.cover_of = covered;
            vis.cover = cover
                .to_rgba8()
                .filter(|_| vis.cover_of.is_some())
                .map(|p| cover_colours(p.as_bytes()));
            self.send_vis_settings();
            self.show_scenes();
        }
        let Some(vis) = &self.vis else { return };
        if (vis.visualizer.current_preset(), vis.visualizer.held()) != vis.now {
            let scene_before = vis.now.0.as_deref().map_or(0, scene);
            self.show_now();
            // The scene's settings come and go with it.
            let scene_now = self
                .vis
                .as_ref()
                .and_then(|v| v.now.0.as_deref())
                .map_or(0, scene);
            if scene_now != scene_before {
                self.show_scenes();
            }
        }
    }

    /// A new song plays: its preset, or the next one where a new one comes with every song.
    pub fn visualizer_song(&mut self) {
        let song = self.song_playing_id();
        let next = self.config.visualizer.new_on_song;
        let Some(vis) = &mut self.vis else { return };
        if vis.song == song {
            return;
        }
        vis.song.clone_from(&song);
        vis.visualizer
            .song_playing(song.as_deref(), &vis.library, next);
        self.show_presets();
    }

    pub fn previous_preset(&self) {
        if let Some(vis) = &self.vis {
            vis.visualizer.previous();
        }
    }

    pub fn next_preset(&self) {
        if let Some(vis) = &self.vis {
            vis.visualizer.next();
        }
    }

    pub fn show_preset(&mut self, id: &str) {
        let Some(vis) = &self.vis else { return };
        vis.visualizer.show(id);
        vis.visualizer.held_by_hand();
        self.show_presets();
    }

    pub fn hold_preset(&mut self, on: bool) {
        let Some(vis) = &self.vis else { return };
        vis.visualizer.hold(on);
        vis.visualizer.held_by_hand();
        self.show_presets();
    }

    pub fn favorite_preset(&mut self, id: &str, on: bool) {
        self.edit_presets(|l| l.favorite(id, on));
    }

    /// Skip `id` from now on, or no longer; a skipped preset on screen gives way to the next, with a note that
    /// offers to undo it.
    pub fn skip_preset(&mut self, id: &str, on: bool) {
        if id.is_empty() {
            return;
        }
        self.edit_presets(|l| l.skip(id, on));
        let row = self.preset_row(id);
        let (Some(app), Some(vis)) = (self.ui(), &mut self.vis) else {
            return;
        };
        if on {
            vis.skipped = Some(id.to_owned());
            let ui = app.global::<VisUi>();
            ui.set_noted(row);
            ui.set_note(true);
            if vis.visualizer.current_preset().as_deref() == Some(id) {
                vis.visualizer.next();
            }
        }
    }

    pub fn undo_skip(&mut self) {
        let Some(id) = self.vis.as_mut().and_then(|v| v.skipped.take()) else {
            return;
        };
        if let Some(app) = self.ui() {
            app.global::<VisUi>().set_note(false);
        }
        self.edit_presets(|l| l.skip(&id, false));
        self.show_preset(&id);
    }

    /// Give the song playing the preset `id` (shown and held while it plays), or none.
    pub fn set_song_preset(&mut self, id: &str, on: bool) {
        let Some(song) = self.song_playing_id() else {
            return;
        };
        self.edit_presets(|l| l.for_song(&song, on.then_some(id)));
        if let Some(vis) = &self.vis {
            vis.visualizer
                .song_playing(Some(&song), &vis.library, false);
        }
        self.show_presets();
    }

    pub fn play_presets_from(&mut self, i: usize) {
        let Some(key) = self.vis.as_ref().and_then(|v| v.sources.get(i).cloned()) else {
            return;
        };
        self.edit_presets(|l| l.play(&key));
        self.next_preset();
    }

    pub fn shuffle_presets(&mut self, on: bool) {
        self.edit_presets(|l| {
            let key = l.playing.clone();
            l.shuffle(if key.is_empty() { ALL } else { &key }, on);
        });
    }

    pub fn search_presets(&mut self, query: &str) {
        if let Some(vis) = &mut self.vis {
            query.trim().clone_into(&mut vis.query);
        }
        self.show_presets();
    }

    /// Ask for a list's name, or whether to delete it; a new list gets the preset `id`, if any.
    pub fn ask_list(&mut self, ask: Ask, id: &str) {
        let Some(app) = self.ui() else { return };
        let Some(vis) = &mut self.vis else { return };
        vis.adding = (!id.is_empty()).then(|| id.to_owned());
        let name = vis
            .library
            .list(&vis.library.playing)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        let lib = app.global::<Library>();
        lib.set_ask_text(if ask == Ask::RenameList {
            name.as_str().into()
        } else {
            SharedString::new()
        });
        lib.set_ask_subject(name.into());
        lib.set_ask(ask);
    }

    pub(super) fn answer_list(&mut self, ask: Ask, name: &str) {
        let Some(vis) = &mut self.vis else { return };
        let adding = vis.adding.take();
        let key = vis.library.playing.clone();
        match ask {
            Ask::NewList => {
                let id = format!("{:x}", infrasonic_core::diagnostics::now_ms());
                self.edit_presets(|l| {
                    // A new list of its own plays; one made for a preset is added to only.
                    match (l.new_list(name, &id), adding) {
                        (Some(key), Some(preset)) => l.add(&key, &[preset]),
                        (Some(key), None) => l.play(&key),
                        (None, _) => {}
                    }
                });
            }
            Ask::RenameList => self.edit_presets(|l| l.rename(&key, name)),
            Ask::DeleteList => self.edit_presets(|l| l.delete(&key)),
            _ => {}
        }
    }

    pub fn add_to_list(&mut self, key: &str, id: &str) {
        self.edit_presets(|l| l.add(key, &[id.to_owned()]));
    }

    pub fn remove_from_list(&mut self, id: &str) {
        self.edit_presets(|l| {
            let key = l.playing.clone();
            l.remove(&key, id);
        });
    }

    /// Change the scenes' settings and keep them.
    pub fn set_scene(&mut self, change: impl FnOnce(&mut shared::Visualizer, bool)) {
        let oscilloscope = self
            .vis
            .as_ref()
            .is_none_or(|v| v.now.0.as_deref() != Some(WATERFALL));
        change(&mut self.config.visualizer, oscilloscope);
        self.config.visualizer = self.config.visualizer.clone().fixed();
        self.save();
        self.send_vis_settings();
        self.show_scenes();
    }
}

/// The scheme of swatch `i`.
pub fn scheme_at(i: i32) -> shared::Scheme {
    SCHEMES
        .get(usize::try_from(i).unwrap_or(0))
        .copied()
        .unwrap_or(shared::Scheme::Phosphor)
}

/// The views and afterglows as the segments show them.
pub fn scope_view_at(i: i32) -> ScopeView {
    [ScopeView::Wave, ScopeView::Stereo, ScopeView::Xy]
        .get(usize::try_from(i).unwrap_or(0))
        .copied()
        .unwrap_or(ScopeView::Wave)
}

pub fn afterglow_at(i: i32) -> Afterglow {
    [Afterglow::Off, Afterglow::Short, Afterglow::Long]
        .get(usize::try_from(i).unwrap_or(0))
        .copied()
        .unwrap_or(Afterglow::Short)
}

/// Let the presets' controls ask the player.
pub(super) fn connect(weak: &std::rc::Weak<std::cell::RefCell<Desktop>>, app: &crate::ui::App) {
    use super::with;
    let vis = app.global::<VisUi>();
    let on = || weak.clone();
    let w = on();
    vis.on_previous(move || with(&w, |d| d.previous_preset()));
    let w = on();
    vis.on_next(move || with(&w, |d| d.next_preset()));
    let w = on();
    vis.on_show(move |id| with(&w, move |d| d.show_preset(&id)));
    let w = on();
    vis.on_favorite(move |id, on| with(&w, move |d| d.favorite_preset(&id, on)));
    let w = on();
    vis.on_skip(move |id, on| with(&w, move |d| d.skip_preset(&id, on)));
    let w = on();
    vis.on_undo_skip(move || with(&w, |d| d.undo_skip()));
    let w = on();
    vis.on_hold(move |on| with(&w, move |d| d.hold_preset(on)));
    let w = on();
    vis.on_set_for_song(move |id, on| with(&w, move |d| d.set_song_preset(&id, on)));
    let w = on();
    vis.on_play_from(move |i| with(&w, move |d| d.play_presets_from(i.max(0) as usize)));
    let w = on();
    vis.on_shuffle(move |on| with(&w, move |d| d.shuffle_presets(on)));
    let w = on();
    vis.on_search(move |q| with(&w, move |d| d.search_presets(&q)));
    let w = on();
    vis.on_new_list(move |id| with(&w, move |d| d.ask_list(Ask::NewList, &id)));
    let w = on();
    vis.on_rename_list(move || with(&w, |d| d.ask_list(Ask::RenameList, "")));
    let w = on();
    vis.on_delete_list(move || with(&w, |d| d.ask_list(Ask::DeleteList, "")));
    let w = on();
    vis.on_add_to(move |key, id| with(&w, move |d| d.add_to_list(&key, &id)));
    let w = on();
    vis.on_remove_from_list(move |id| with(&w, move |d| d.remove_from_list(&id)));
    let w = on();
    vis.on_set_scope_view(move |i| {
        with(&w, move |d| {
            d.set_scene(|v, _| v.scope_view = scope_view_at(i))
        });
    });
    let w = on();
    vis.on_set_afterglow(move |i| {
        with(&w, move |d| {
            d.set_scene(|v, _| v.afterglow = afterglow_at(i))
        });
    });
    let w = on();
    vis.on_set_grid(move |on| with(&w, move |d| d.set_scene(|v, _| v.grid = on)));
    let w = on();
    vis.on_set_bold(move |on| with(&w, move |d| d.set_scene(|v, _| v.bold = on)));
    let w = on();
    vis.on_set_scheme(move |i| {
        with(&w, move |d| {
            d.set_scene(|v, oscilloscope| {
                if oscilloscope {
                    v.scope_scheme = scheme_at(i);
                } else {
                    v.fall_scheme = scheme_at(i);
                }
            });
        });
    });
    let w = on();
    vis.on_step_fall_seconds(move |by| {
        with(&w, move |d| {
            d.set_scene(|v, _| v.fall_seconds = v.fall_seconds.saturating_add_signed(by));
        });
    });
}
