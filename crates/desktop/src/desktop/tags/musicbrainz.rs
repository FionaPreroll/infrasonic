// SPDX-License-Identifier: GPL-3.0-only
//! Looking the songs of the tag editor up on MusicBrainz (LOC-mb): releases by artist and album, what the one
//! chosen gives each song, and its cover. It fills the editor; the files are written only from there.

use infrasonic_core::local::musicbrainz::{Release, Tags as MbTags};
use infrasonic_library::Edit;
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use super::{COVER_SIDE, TagsMsg};
use crate::covers::small;
use crate::desktop::{Desktop, Msg, join};
use crate::ui::{MbLine, MbRelease, MbState, Tags};

impl Desktop {
    /// Show the lookup, searching for the album and artist in the editor.
    pub fn mb_open(&mut self) {
        let Some(e) = self.tags.as_ref() else { return };
        let artist = [1, 2]
            .into_iter()
            .map(|i| e.values[i].clone())
            .find(|a| !a.is_empty())
            .unwrap_or_default();
        let album = e.values[0].clone();
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        tags.set_mb(true);
        tags.set_mb_artist(artist.as_str().into());
        tags.set_mb_album(album.as_str().into());
        self.mb_search(&artist, &album);
    }

    pub fn mb_search(&mut self, artist: &str, album: &str) {
        let (artist, album) = (artist.to_string(), album.to_string());
        let mbz = self.musicbrainz.clone();
        let n = self.ask(
            async move { (mbz.search(&artist, &album).await).map_err(|e| e.to_string()) },
            |n, r| Msg::Tags(TagsMsg::MbFound(n, r)),
        );
        let Some(e) = self.tags.as_mut() else { return };
        e.mb_asked = n;
        e.releases.clear();
        e.release = None;
        if let Some(app) = self.ui() {
            let tags = app.global::<Tags>();
            tags.set_mb_state(MbState::Searching);
            tags.set_mb_releases(ModelRc::default());
            tags.set_mb_chosen(-1);
            tags.set_mb_lines(ModelRc::default());
        }
    }

    /// The releases found; the best is chosen.
    pub fn mb_found(&mut self, n: u64, r: Result<Vec<Release>, String>) {
        let Some(app) = self.ui() else { return };
        let Some(e) = self.tags.as_mut().filter(|e| e.mb_asked == n) else {
            return;
        };
        let tags = app.global::<Tags>();
        match r {
            Ok(found) if found.is_empty() => tags.set_mb_state(MbState::Nothing),
            Ok(found) => {
                let rows: Vec<MbRelease> = found
                    .iter()
                    .map(|r| MbRelease {
                        title: r.title.as_str().into(),
                        artist: r.artist.as_str().into(),
                        meta: join(&[
                            r.date.clone().unwrap_or_default(),
                            r.country.clone().unwrap_or_default(),
                            r.format.clone().unwrap_or_default(),
                        ])
                        .into(),
                        tracks: r.tracks as i32,
                    })
                    .collect();
                tags.set_mb_releases(ModelRc::new(VecModel::from(rows)));
                e.releases = found;
                self.mb_choose(0);
            }
            Err(reason) => {
                tracing::warn!("cannot search MusicBrainz: {reason}");
                tags.set_mb_state(MbState::Failed);
                tags.set_mb_reason(reason.into());
            }
        }
    }

    /// Choose the `i`th release found: what it gives the songs, and its cover.
    pub fn mb_choose(&mut self, i: usize) {
        let Some(release) = self.tags.as_ref().and_then(|e| e.releases.get(i).cloned()) else {
            return;
        };
        let ids = self.tags.as_ref().map(|e| e.ids()).unwrap_or_default();
        let (mbz, library) = (self.musicbrainz.clone(), self.library.clone());
        let n = self.ask(
            async move {
                let tags = mbz.tags(&library, &release.id, &ids).await;
                let tags = tags.map_err(|e| e.to_string())?;
                // A release without a cover is no reason to give up on its tags.
                let cover = mbz.cover(&release.id).await.ok().flatten();
                Ok((tags, cover))
            },
            |n, r| Msg::Tags(TagsMsg::MbRelease(n, r)),
        );
        let Some(app) = self.ui() else { return };
        let Some(e) = self.tags.as_mut() else { return };
        e.mb_asked = n;
        e.release = None;
        let tags = app.global::<Tags>();
        tags.set_mb_chosen(i as i32);
        tags.set_mb_state(MbState::Release);
        let r = &e.releases[i];
        tags.set_mb_title(r.title.as_str().into());
        tags.set_mb_meta(join(&[r.artist.clone(), r.date.clone().unwrap_or_default()]).into());
        tags.set_mb_cover(Image::default());
        tags.set_mb_lines(ModelRc::default());
    }

    /// What the release chosen gives the songs came: show what changes.
    pub fn mb_release(&mut self, n: u64, r: Result<(MbTags, Option<Vec<u8>>), String>) {
        let Some(app) = self.ui() else { return };
        let library = self.library.clone();
        let Some(e) = self.tags.as_mut().filter(|e| e.mb_asked == n) else {
            return;
        };
        let tags = app.global::<Tags>();
        let (found, cover) = match r {
            Ok(r) => r,
            Err(reason) => {
                tracing::warn!("cannot read the release from MusicBrainz: {reason}");
                tags.set_mb_state(MbState::Failed);
                tags.set_mb_reason(reason.into());
                return;
            }
        };
        let edit_of = |id: &str| found.changes.iter().find(|(c, _)| c == id).map(|(_, e)| e);
        let mut changed = 0;
        let lines: Vec<MbLine> = e
            .songs
            .iter()
            .zip(&e.lines)
            .map(|(song, line)| {
                let edit = edit_of(&song.id);
                let title = edit
                    .and_then(|e| e.title.clone())
                    .unwrap_or(line[1].clone());
                let changes = title != line[1];
                changed += usize::from(changes);
                let seconds = library.song(&song.id).ok().and_then(|s| s.duration);
                MbLine {
                    track: edit
                        .and_then(|e| e.track)
                        .map_or(line[0].clone(), |n| n.to_string())
                        .into(),
                    title: title.into(),
                    was: line[1].as_str().into(),
                    changes,
                    length: seconds
                        .map(|s| format!("{}:{:02}", s / 60, s % 60))
                        .unwrap_or_default()
                        .into(),
                }
            })
            .collect();
        if let Some((_, first)) = found.changes.first() {
            tags.set_mb_meta(
                join(&[
                    first
                        .album_artist
                        .clone()
                        .or(first.artist.clone())
                        .unwrap_or_default(),
                    first.year.map(|y| y.to_string()).unwrap_or_default(),
                    first.genre.clone().unwrap_or_default(),
                ])
                .into(),
            );
        }
        tags.set_mb_lines(ModelRc::new(VecModel::from(lines)));
        tags.set_mb_matched(found.changes.len() as i32);
        tags.set_mb_changed(changed as i32);
        tags.set_mb_state(if found.changes.is_empty() {
            MbState::NoMatch
        } else {
            MbState::Idle
        });
        let image = cover.as_deref().and_then(|b| small(b, COVER_SIDE));
        tags.set_mb_cover(image.map(Image::from_rgba8).unwrap_or_default());
        tags.set_mb_take_cover(true);
        e.release = Some((found, cover));
    }

    /// Fill the editor in with what the release gives the songs.
    pub fn mb_apply(&mut self) {
        let Some(app) = self.ui() else { return };
        let tags = app.global::<Tags>();
        let take_cover = tags.get_mb_take_cover() && tags.get_mb_cover().size().width > 0;
        let Some(e) = self.tags.as_mut() else { return };
        let Some((found, cover)) = e.release.take() else {
            return;
        };
        for (id, edit) in &found.changes {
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
            // What the editor does not show, where it changes.
            let f = &e.songs[j].fields;
            let differs = |new: Option<u32>, old: Option<u32>| new.filter(|n| Some(*n) != old);
            e.pending[j] = Edit {
                disc: differs(edit.disc, f.disc),
                disc_total: differs(edit.disc_total, f.disc_total),
                track_total: differs(edit.track_total, f.track_total),
                compilation: edit.compilation.filter(|c| *c != f.compilation),
                ..Edit::default()
            };
        }
        if let Some((_, first)) = found.changes.first() {
            let shared = [
                (0, first.album.clone()),
                (1, first.album_artist.clone()),
                (3, first.genre.clone()),
                (4, first.year.map(|y| y.to_string())),
            ];
            for (i, value) in shared {
                if let Some(v) = value {
                    e.values[i] = v;
                }
            }
        }
        if let Some(bytes) = cover.filter(|_| take_cover) {
            e.cover = Some(bytes);
            tags.set_cover(tags.get_mb_cover());
            tags.set_cover_changed(true);
        }
        e.share_artist();
        tags.set_mb(false);
        self.show_tags();
    }
}
