// SPDX-License-Identifier: GPL-3.0-only
//! The tag editor of the local library (LOC-tags): the songs of an album, a folder or those picked, what they share
//! and each one's number, title and artist, tags read from the file names, saving into the files and undoing it;
//! and looking them up on MusicBrainz ([`musicbrainz`]). The editor's state is its own: nothing outside this module
//! reaches its fields.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Weak;

use infrasonic_core::local::edit::{Song, WriteReport};
use infrasonic_core::local::musicbrainz::{Release, Tags as MbTags};
use infrasonic_library::Edit;
use infrasonic_library::edit::MAX_COVER_BYTES;
use slint::{ComponentHandle, Image, Model as _, ModelRc, VecModel};

use super::{Desktop, Msg, with};
use crate::covers::{Pixels, small};
use crate::ui::{App, Folders, Library, TagLine, TagProblem, TagValue, Tags, View};

mod musicbrainz;

/// The most songs edited at once: their tags are read from the files before the editor shows them.
const MAX_SONGS: usize = 1000;
/// The fields all songs share: album, album artist, artist, genre, year, disc, discs.
const SHARED: usize = 7;
const ARTIST: usize = 2;
/// The side of the cover shown, in pixels.
const COVER_SIDE: u32 = 336;

/// What comes back to the tag editor.
#[derive(Debug)]
pub enum TagsMsg {
    /// The tags of the songs to edit, and the cover of the first that has one.
    Read(u64, Result<(Vec<Song>, Option<Pixels>), String>),
    /// The picture chosen as their cover.
    Cover(Option<PathBuf>),
    /// The tags were written, or put back where `true`.
    Saved(Result<WriteReport, String>, bool),
    /// The releases MusicBrainz found.
    MbFound(u64, Result<Vec<Release>, String>),
    /// What the release chosen gives the songs, and its cover.
    MbRelease(u64, Result<(MbTags, Option<Vec<u8>>), String>),
}

/// The tag editor's callbacks, MusicBrainz's among them, and the ways to it from an album's page and a folder.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let tags = app.global::<Tags>();
    let w = on();
    tags.on_set(move |i, t| with(&w, move |d| d.set_shared_tag(i as usize, &t)));
    let w = on();
    tags.on_set_line(move |j, k, t| with(&w, move |d| d.set_song_tag(j as usize, k as usize, &t)));
    let w = on();
    tags.on_set_compilation(move |on| with(&w, move |d| d.set_compilation(on)));
    let w = on();
    tags.on_choose_cover(move || with(&w, |d| d.choose_cover()));
    let w = on();
    tags.on_remove_cover(move || with(&w, |d| d.remove_cover()));
    let w = on();
    tags.on_name(move || with(&w, |d| d.name_songs()));
    let w = on();
    tags.on_set_pattern(move |p| with(&w, move |d| d.set_pattern(&p)));
    let w = on();
    tags.on_fill_in(move || with(&w, |d| d.fill_in()));
    let w = on();
    tags.on_save(move || with(&w, |d| d.save_tags()));
    let w = on();
    tags.on_cancel(move || with(&w, |d| d.close_tags()));
    let w = on();
    tags.on_undo(move || with(&w, |d| d.undo_tags()));
    let w = on();
    tags.on_mb_open(move || with(&w, |d| d.mb_open()));
    let w = on();
    tags.on_mb_search(move |artist, album| with(&w, move |d| d.mb_search(&artist, &album)));
    let w = on();
    tags.on_mb_choose(move |i| with(&w, move |d| d.mb_choose(i as usize)));
    let w = on();
    tags.on_mb_apply(move || with(&w, |d| d.mb_apply()));
    let w = on();
    app.global::<Library>()
        .on_edit_album_tags(move || with(&w, |d| d.edit_album_tags()));
    let w = on();
    app.global::<Folders>()
        .on_edit_tags(move |id| with(&w, move |d| d.edit_folder_tags(&id)));
}

/// The songs in the editor: their tags as read, and as edited.
#[derive(Debug, Default)]
pub struct Editor {
    /// The question the tags answer, so that a late answer for an editor closed since goes.
    asked: u64,
    songs: Vec<Song>,
    /// What the songs share as read, `None` where they differ; and as edited.
    shared: [Option<String>; SHARED],
    values: [String; SHARED],
    /// Number, title and artist of each song, as edited.
    lines: Vec<[String; 3]>,
    compilation: bool,
    compilation_now: bool,
    /// The new cover; empty removes it.
    cover: Option<Vec<u8>>,
    pattern: String,
    /// What MusicBrainz gave each song that the editor does not show: disc, discs, tracks, compilation.
    pending: Vec<Edit>,
    /// The question MusicBrainz answers now, the releases it found, and what the one chosen gives.
    mb_asked: u64,
    releases: Vec<Release>,
    release: Option<(MbTags, Option<Vec<u8>>)>,
}

fn shared_text(song: &Song, i: usize) -> String {
    let f = &song.fields;
    let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
    match i {
        0 => f.album.clone().unwrap_or_default(),
        1 => f.album_artist.clone().unwrap_or_default(),
        2 => f.artist.clone().unwrap_or_default(),
        3 => f.genre.clone().unwrap_or_default(),
        4 => f.year.map(|y| y.to_string()).unwrap_or_default(),
        5 => number(f.disc),
        _ => number(f.disc_total),
    }
}

fn line_of(song: &Song) -> [String; 3] {
    let f = &song.fields;
    [
        f.track.map(|n| n.to_string()).unwrap_or_default(),
        f.title.clone().unwrap_or_default(),
        f.artist.clone().unwrap_or_default(),
    ]
}

/// How many fields `edit` sets that the editor does not show.
fn fields_set(edit: &Edit) -> usize {
    [
        edit.disc.is_some(),
        edit.disc_total.is_some(),
        edit.track_total.is_some(),
        edit.compilation.is_some(),
    ]
    .into_iter()
    .filter(|set| *set)
    .count()
}

/// A number typed: none for an empty field, which removes the tag.
fn number<T: std::str::FromStr + Default>(text: &str) -> Result<T, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(T::default());
    }
    text.parse().map_err(|_| ())
}

impl Editor {
    fn new(asked: u64, songs: Vec<Song>) -> Self {
        let shared: [Option<String>; SHARED] = std::array::from_fn(|i| {
            let first = songs.first().map(|s| shared_text(s, i)).unwrap_or_default();
            songs
                .iter()
                .all(|s| shared_text(s, i) == first)
                .then_some(first)
        });
        let compilation = !songs.is_empty() && songs.iter().all(|s| s.fields.compilation);
        Self {
            asked,
            values: std::array::from_fn(|i| shared[i].clone().unwrap_or_default()),
            shared,
            lines: songs.iter().map(line_of).collect(),
            compilation,
            compilation_now: compilation,
            pending: vec![Edit::default(); songs.len()],
            songs,
            cover: None,
            pattern: String::new(),
            mb_asked: 0,
            releases: Vec::new(),
            release: None,
        }
    }

    pub(super) fn ids(&self) -> Vec<String> {
        self.songs.iter().map(|s| s.id.clone()).collect()
    }

    /// Whether the shared field `i` was edited; the artist is edited on each song.
    fn shared_changed(&self, i: usize) -> bool {
        i != ARTIST && self.values[i] != self.shared[i].clone().unwrap_or_default()
    }

    fn line_changed(&self, j: usize, k: usize) -> bool {
        self.lines[j][k] != line_of(&self.songs[j])[k]
    }

    fn changes(&self) -> usize {
        let shared = (0..SHARED).filter(|&i| self.shared_changed(i)).count();
        let lines = (0..self.lines.len())
            .flat_map(|j| (0..3).map(move |k| (j, k)))
            .filter(|&(j, k)| self.line_changed(j, k))
            .count();
        let pending: usize = self.pending.iter().map(fields_set).sum();
        shared
            + lines
            + pending
            + usize::from(self.compilation_now != self.compilation)
            + usize::from(self.cover.is_some())
    }

    /// The artist field shows the songs' artists: the one they share, else none.
    pub(super) fn share_artist(&mut self) {
        let first = self.lines.first().map(|l| l[2].clone()).unwrap_or_default();
        let all = self.lines.iter().all(|l| l[2] == first);
        self.values[ARTIST] = if all { first } else { String::new() };
        if all != self.shared[ARTIST].is_some() {
            // Keep "(mixed)" honest: the field now says what the songs have.
            self.shared[ARTIST] = all.then(|| self.values[ARTIST].clone());
        }
    }

    /// The changes to write, by song; `Err` names a field that wants a number.
    fn edits(&self) -> Result<Vec<(String, Edit)>, ()> {
        let text = |i: usize| {
            self.shared_changed(i)
                .then(|| self.values[i].trim().to_string())
        };
        let num = |i: usize| -> Result<Option<u32>, ()> {
            self.shared_changed(i)
                .then(|| number(&self.values[i]))
                .transpose()
        };
        let year = self
            .shared_changed(4)
            .then(|| number::<i32>(&self.values[4]))
            .transpose()?;
        let (disc, disc_total) = (num(5)?, num(6)?);
        let mut out = Vec::new();
        for (j, song) in self.songs.iter().enumerate() {
            let line = &self.lines[j];
            let track = self
                .line_changed(j, 0)
                .then(|| number(&line[0]))
                .transpose()?;
            let pending = &self.pending[j];
            let edit = Edit {
                album: text(0),
                album_artist: text(1),
                genre: text(3),
                year,
                disc: disc.or(pending.disc),
                disc_total: disc_total.or(pending.disc_total),
                track_total: pending.track_total,
                track,
                title: self.line_changed(j, 1).then(|| line[1].trim().to_string()),
                artist: self.line_changed(j, 2).then(|| line[2].trim().to_string()),
                compilation: (self.compilation_now != self.compilation)
                    .then_some(self.compilation_now)
                    .or(pending.compilation),
                cover: self.cover.clone(),
                ..Edit::default()
            };
            if !edit.is_empty() {
                out.push((song.id.clone(), edit));
            }
        }
        Ok(out)
    }
}

impl Desktop {
    pub(super) fn tags_msg(&mut self, msg: TagsMsg) {
        match msg {
            TagsMsg::Read(n, r) => self.tags_read(n, r),
            TagsMsg::Cover(file) => self.cover_chosen(file),
            TagsMsg::Saved(r, undo) => self.tags_saved(r, undo),
            TagsMsg::MbFound(n, r) => self.mb_found(n, r),
            TagsMsg::MbRelease(n, r) => self.mb_release(n, r),
        }
    }

    /// Edit the tags of the open album's songs.
    pub fn edit_album_tags(&mut self) {
        let ids = self
            .album
            .open()
            .map(|a| a.song.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        self.edit_tags(ids);
    }

    /// Edit the tags of the songs in the folder `id` and below.
    pub fn edit_folder_tags(&mut self, id: &str) {
        let ids = self.songs_below(id).into_iter().map(|s| s.id).collect();
        self.edit_tags(ids);
    }

    /// Edit the tags of the songs picked.
    pub fn edit_picked_tags(&mut self) {
        let ids = self.picked_songs().into_iter().map(|s| s.id).collect();
        self.edit_tags(ids);
    }

    /// Open the editor on the local songs `ids`: their tags are read from the files first.
    fn edit_tags(&mut self, ids: Vec<String>) {
        let catalogue = self.catalogue();
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| catalogue.can(id).edit)
            .collect();
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        tags.set_open(true);
        tags.set_mb(false);
        tags.set_naming(false);
        tags.set_count(ids.len() as i32);
        tags.set_lines(ModelRc::default());
        tags.set_saving(false);
        tags.set_changes(0);
        if ids.len() > MAX_SONGS {
            tags.set_reading(false);
            tags.set_problem(TagProblem::TooMany);
            tags.set_problem_count(MAX_SONGS as i32);
            self.tags = None;
            return;
        }
        tags.set_reading(true);
        tags.set_problem(TagProblem::None);
        let library = self.library.clone();
        let asked = self.ask(
            async move {
                tokio::task::spawn_blocking(move || {
                    let songs = library.tags(&ids).map_err(|e| e.to_string())?;
                    // The cover of the first song's album.
                    let cover = (ids.first())
                        .and_then(|id| library.song(id).ok()?.album_id)
                        .and_then(|album| library.cover(&album).ok())
                        .and_then(|bytes| small(&bytes, COVER_SIDE));
                    Ok((songs, cover))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            |n, r| Msg::Tags(TagsMsg::Read(n, r)),
        );
        self.tags = Some(Editor {
            asked,
            ..Editor::default()
        });
    }

    /// The tags of the songs came.
    pub fn tags_read(
        &mut self,
        n: u64,
        r: Result<(Vec<Song>, Option<crate::covers::Pixels>), String>,
    ) {
        if self.tags.as_ref().is_none_or(|e| e.asked != n) {
            return;
        }
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        tags.set_reading(false);
        match r {
            Ok((songs, cover)) => {
                tags.set_cover(cover.map(Image::from_rgba8).unwrap_or_default());
                tags.set_cover_changed(false);
                self.tags = Some(Editor::new(n, songs));
                self.show_tags();
            }
            Err(e) => {
                tracing::warn!("cannot read the tags: {e}");
                tags.set_problem(TagProblem::Unreadable);
                tags.set_problem_reason(e.into());
                self.tags = None;
            }
        }
    }

    /// Show the editor's fields as they are now.
    pub(super) fn show_tags(&self) {
        let (Some(app), Some(e)) = (self.ui(), self.tags.as_ref()) else {
            return;
        };
        let tags = app.global::<Tags>();
        let common: Vec<TagValue> = (0..SHARED)
            .map(|i| TagValue {
                text: e.values[i].as_str().into(),
                mixed: e.shared[i].is_none(),
                changed: e.shared_changed(i),
            })
            .collect();
        tags.set_common(ModelRc::new(VecModel::from(common)));
        let lines: Vec<TagLine> = e
            .lines
            .iter()
            .enumerate()
            .map(|(j, l)| TagLine {
                track: l[0].as_str().into(),
                title: l[1].as_str().into(),
                artist: l[2].as_str().into(),
                file: e.songs[j].name.as_str().into(),
                track_changed: e.line_changed(j, 0),
                title_changed: e.line_changed(j, 1),
                artist_changed: e.line_changed(j, 2),
            })
            .collect();
        tags.set_lines(ModelRc::new(VecModel::from(lines)));
        tags.set_compilation(e.compilation_now);
        tags.set_compilation_changed(e.compilation_now != e.compilation);
        tags.set_count(e.songs.len() as i32);
        tags.set_changes(e.changes() as i32);
    }

    /// A shared field was edited; the artist goes to every song.
    pub fn set_shared_tag(&mut self, i: usize, text: &str) {
        let Some(e) = self.tags.as_mut().filter(|_| i < SHARED) else {
            return;
        };
        e.values[i] = text.to_string();
        if i == ARTIST {
            for line in &mut e.lines {
                line[2] = text.to_string();
            }
            self.show_tags();
        } else {
            self.show_changes();
        }
    }

    /// The field `k` of the song `j` was edited.
    pub fn set_song_tag(&mut self, j: usize, k: usize, text: &str) {
        let Some(e) = self.tags.as_mut().filter(|e| j < e.lines.len() && k < 3) else {
            return;
        };
        e.lines[j][k] = text.to_string();
        if k == 2 {
            e.share_artist();
        }
        self.show_changes();
    }

    /// Mark what changed without making the fields anew, which would move the cursor of the field typed in.
    fn show_changes(&self) {
        let (Some(app), Some(e)) = (self.ui(), self.tags.as_ref()) else {
            return;
        };
        let tags = app.global::<Tags>();
        let common = tags.get_common();
        for i in 0..SHARED.min(common.row_count()) {
            let value = TagValue {
                text: e.values[i].as_str().into(),
                mixed: e.shared[i].is_none(),
                changed: e.shared_changed(i),
            };
            if common.row_data(i).as_ref() != Some(&value) {
                common.set_row_data(i, value);
            }
        }
        let lines = tags.get_lines();
        for j in 0..e.lines.len().min(lines.row_count()) {
            let Some(line) = lines.row_data(j) else {
                continue;
            };
            let [track, title, artist] = &e.lines[j];
            let now = TagLine {
                track: track.as_str().into(),
                title: title.as_str().into(),
                artist: artist.as_str().into(),
                file: line.file.clone(),
                track_changed: e.line_changed(j, 0),
                title_changed: e.line_changed(j, 1),
                artist_changed: e.line_changed(j, 2),
            };
            if line != now {
                lines.set_row_data(j, now);
            }
        }
        tags.set_compilation_changed(e.compilation_now != e.compilation);
        tags.set_changes(e.changes() as i32);
        tags.set_problem(TagProblem::None);
    }

    pub fn set_compilation(&mut self, on: bool) {
        if let Some(e) = self.tags.as_mut() {
            e.compilation_now = on;
            self.show_changes();
        }
    }

    /// Ask for a picture to be the cover, in the system's dialog.
    pub fn choose_cover(&self) {
        let to = self.to.clone();
        let picked = std::thread::Builder::new()
            .name("cover".into())
            .spawn(move || {
                let file = rfd::FileDialog::new()
                    .add_filter("JPEG, PNG", &["jpg", "jpeg", "png"])
                    .pick_file();
                let _ = to.send(Msg::Tags(TagsMsg::Cover(file)));
            });
        if let Err(e) = picked {
            tracing::warn!("no file dialog: {e}");
        }
    }

    /// The picture chosen as the cover, if it is a JPEG or PNG picture.
    pub fn cover_chosen(&mut self, file: Option<PathBuf>) {
        let Some(file) = file else { return };
        let bytes = match std::fs::metadata(&file) {
            Ok(m) if m.len() > MAX_COVER_BYTES as u64 => None,
            _ => std::fs::read(&file).ok(),
        };
        let shown = bytes.and_then(|b| {
            let fits = matches!(
                image::guess_format(&b),
                Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png)
            );
            let pixels = small(&b, COVER_SIDE).filter(|_| fits)?;
            Some((b, pixels))
        });
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        match shown {
            Some((bytes, pixels)) => {
                if let Some(e) = self.tags.as_mut() {
                    e.cover = Some(bytes);
                }
                tags.set_cover(Image::from_rgba8(pixels));
                tags.set_cover_changed(true);
                self.show_changes();
            }
            None => tags.set_problem(TagProblem::NotPicture),
        }
    }

    pub fn remove_cover(&mut self) {
        let Some(e) = self.tags.as_mut() else { return };
        e.cover = Some(Vec::new());
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        tags.set_cover(Image::default());
        tags.set_cover_changed(true);
        self.show_changes();
    }

    /// Show the pattern that fits the file names, the first time they are asked for.
    pub fn name_songs(&mut self) {
        let Some(e) = self.tags.as_mut() else { return };
        if e.pattern.is_empty() {
            e.pattern = self.library.name_pattern(&e.ids()).to_string();
        }
        let pattern = e.pattern.clone();
        self.set_pattern(&pattern);
    }

    pub fn set_pattern(&mut self, pattern: &str) {
        let Some(e) = self.tags.as_mut() else { return };
        e.pattern = pattern.to_string();
        let fitting = self.library.from_names(pattern, &e.ids()).len();
        if let Some(app) = self.ui() {
            let tags = app.global::<Tags>();
            tags.set_pattern(pattern.into());
            tags.set_fitting(fitting as i32);
        }
    }

    /// Fill the fields in from the file names: each song's number, title and artist; album, disc and year where
    /// all the songs fit and agree.
    pub fn fill_in(&mut self) {
        let Some(e) = self.tags.as_mut() else { return };
        let found = self.library.from_names(&e.pattern, &e.ids());
        for (id, edit) in &found {
            let Some(j) = e.songs.iter().position(|s| &s.id == id) else {
                continue;
            };
            let line = &mut e.lines[j];
            if let Some(n) = edit.track {
                line[0] = n.to_string();
            }
            if let Some(t) = &edit.title {
                line[1] = t.clone();
            }
            if let Some(a) = &edit.artist {
                line[2] = a.clone();
            }
        }
        if found.len() == e.songs.len() {
            let agreed = |value: &dyn Fn(&Edit) -> Option<String>| {
                let first = found.first().and_then(|(_, e)| value(e))?;
                found
                    .iter()
                    .all(|(_, e)| value(e).as_ref() == Some(&first))
                    .then_some(first)
            };
            let filled = [
                (0, agreed(&|e| e.album.clone())),
                (4, agreed(&|e| e.year.map(|y| y.to_string()))),
                (5, agreed(&|e| e.disc.map(|d| d.to_string()))),
            ];
            for (i, value) in filled {
                if let Some(v) = value {
                    e.values[i] = v;
                }
            }
        }
        e.share_artist();
        if let Some(app) = self.ui() {
            app.global::<Tags>().set_naming(false);
        }
        self.show_tags();
    }

    /// Write the changes into the files.
    pub fn save_tags(&mut self) {
        let Some(e) = self.tags.as_ref() else { return };
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        let Ok(edits) = e.edits() else {
            tags.set_problem(TagProblem::Numbers);
            return;
        };
        if edits.is_empty() {
            self.close_tags();
            return;
        }
        tags.set_saving(true);
        self.write_tags(move |library| library.write_tags(edits), false);
    }

    /// Undo the last save.
    pub fn undo_tags(&mut self) {
        if let Some(app) = self.ui() {
            app.global::<Tags>().set_saved(0);
        }
        self.write_tags(|library| library.undo(), true);
    }

    fn write_tags(
        &mut self,
        write: impl FnOnce(
            &infrasonic_core::local::LocalLibrary,
        ) -> infrasonic_core::local::Result<WriteReport>
        + Send
        + 'static,
        undo: bool,
    ) {
        let library = self.library.clone();
        self.ask(
            async move {
                tokio::task::spawn_blocking(move || write(&library).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())?
            },
            move |_, r| Msg::Tags(TagsMsg::Saved(r, undo)),
        );
    }

    /// The files were written, or put back: the pages show the songs anew. Songs that could not be written stay
    /// in the editor, which says why.
    pub fn tags_saved(&mut self, r: Result<WriteReport, String>, undo: bool) {
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        tags.set_saving(false);
        let report = match r {
            Ok(report) => report,
            Err(e) => {
                tracing::warn!("cannot write the tags: {e}");
                tags.set_problem(TagProblem::Unwritten);
                tags.set_problem_reason(e.into());
                return;
            }
        };
        self.covers.forget_local();
        let first = self
            .tags
            .as_ref()
            .and_then(|e| e.songs.first())
            .map(|s| s.id.clone());
        if !undo && report.written > 0 {
            tags.set_saved(report.written as i32);
        }
        match report.failed.first() {
            Some(f) if !undo => {
                let ids = self.tags.as_ref().map(Editor::ids).unwrap_or_default();
                self.edit_tags(ids);
                tags.set_problem(TagProblem::NotWritten);
                tags.set_problem_count(report.failed.len() as i32);
                tags.set_problem_name(f.name.as_str().into());
                tags.set_problem_reason(f.reason.as_str().into());
            }
            _ => self.close_tags(),
        }
        self.show_local_anew(first.as_deref());
    }

    pub fn close_tags(&mut self) {
        self.tags = None;
        if let Some(app) = self.ui() {
            app.global::<Tags>().set_open(false);
        }
    }

    /// The pages of the local library after its tags changed: the open album, which may have another name now
    /// (then the album of `song`), or the list.
    fn show_local_anew(&mut self, song: Option<&str>) {
        let Some(app) = self.ui() else { return };
        let album = self.album.open().map(|a| a.id.clone());
        if app.global::<Library>().get_view() == View::Album
            && let Some(id) = album.filter(|id| self.in_library(id))
        {
            let id = match self.library.album(&id) {
                Ok(_) => id,
                Err(_) => song
                    .and_then(|s| self.library.song(s).ok())
                    .and_then(|s| s.album_id)
                    .unwrap_or(id),
            };
            self.open(&id);
        } else if self.server.is_none() || self.lists.listing().local() {
            self.open_listing(self.lists.listing().clone());
        }
    }
}
