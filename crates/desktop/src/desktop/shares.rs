// SPDX-License-Identifier: GPL-3.0-only
//! The server's shares (LIB-shares): Share in the menus makes a public link of an album, a playlist or the songs
//! picked and copies it; the section lists the links, to copy, change (description, expiry) or delete. Its state is
//! its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_core::diagnostics::now_ms;
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Image, Model as _, ModelRc, VecModel};

use super::{Desktop, Msg, comfort, with};
use crate::ui::{App, Library, ShareLine, Shares, Songs, View};

const DAY_MS: u64 = 86_400_000;

/// What comes back to the shares.
#[derive(Debug)]
pub enum SharesMsg {
    /// The server's shares.
    List(u64, Result<Vec<ss::Share>, String>),
    /// The link the server made, to copy.
    Shared(Result<ss::Share, String>),
}

/// The shares as the server sent them, and their lines.
#[derive(Default)]
pub struct Links {
    list: Vec<ss::Share>,
    lines: Rc<VecModel<ShareLine>>,
}

/// The share section's callbacks and Share in the menus of songs, albums and playlists.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let shares = app.global::<Shares>();
    let w = on();
    shares.on_show(move || with(&w, |d| d.show_shares()));
    let w = on();
    shares.on_copy(move |id| with(&w, move |d| d.copy_share(&id)));
    let w = on();
    shares.on_edit(move |id| with(&w, move |d| d.edit_share(&id)));
    let w = on();
    shares.on_delete(move |id| with(&w, move |d| d.delete_share(&id)));
    let w = on();
    shares.on_save(move |text, expiry| {
        with(&w, move |d| d.save_share(&text, expiry.max(0) as usize))
    });
    let w = on();
    shares.on_wants_cover(move |id| with(&w, move |d| d.share_wants_cover(&id)));
    let songs = app.global::<Songs>();
    let w = on();
    songs.on_share(move || with(&w, |d| d.share_picked()));
    let w = on();
    songs.on_share_album(move || with(&w, |d| d.share_album()));
    let w = on();
    songs.on_share_playlist(move || with(&w, |d| d.share_playlist()));
}

impl Desktop {
    pub(super) fn shares_msg(&mut self, msg: SharesMsg) {
        match msg {
            SharesMsg::List(n, r) if n == self.asked.list => self.shares_came(r),
            SharesMsg::Shared(r) => self.shared(r),
            // An answer to a question asked again since.
            SharesMsg::List(..) => {}
        }
    }

    /// The server's shares, asked again; those known stay until it answers.
    pub fn show_shares(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Shares);
        }
        self.asked.list = self.ask(
            async move { c.get_shares().await.map_err(|e| e.to_string()) },
            |n, r| Msg::Shares(SharesMsg::List(n, r)),
        );
    }

    fn shares_came(&mut self, r: Result<Vec<ss::Share>, String>) {
        let mut list = self.answer(r);
        list.sort_by(|a, b| b.created.cmp(&a.created));
        self.links.list = list;
        let today = comfort::day_number(&comfort::now_date());
        let lines: Vec<ShareLine> = (self.links.list.clone().iter())
            .map(|s| self.share_line(s, today))
            .collect();
        self.links.lines.set_vec(lines);
        if let Some(app) = self.ui() {
            let shares = app.global::<Shares>();
            shares.set_lines(ModelRc::from(Rc::clone(&self.links.lines)));
            shares.set_loaded(true);
        }
    }

    fn share_line(&mut self, s: &ss::Share, today: Option<i64>) -> ShareLine {
        let first = s.entry.first();
        let album = first
            .and_then(|f| f.album.clone())
            .filter(|a| s.entry.iter().all(|e| e.album.as_ref() == Some(a)))
            .unwrap_or_default();
        let title = (s.description.clone())
            .filter(|d| !d.trim().is_empty())
            .or_else(|| (!album.is_empty()).then(|| album.clone()))
            .or_else(|| first.map(|f| f.title.clone()))
            .unwrap_or_default();
        let created = s.created.as_deref().unwrap_or_default();
        let (days, day, month) = match (comfort::day_number(created), today) {
            (Some(d), Some(t)) => (
                (t - d).max(0) as i32,
                created.get(8..10).and_then(|d| d.parse().ok()).unwrap_or(0),
                created.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1),
            ),
            _ => (-1, 0, 1),
        };
        let expires = match (s.expires.as_deref().and_then(comfort::day_number), today) {
            (Some(e), Some(t)) if e < t => -2,
            (Some(e), Some(t)) => (e - t) as i32,
            _ => -1,
        };
        ShareLine {
            id: s.id.as_str().into(),
            title: title.into(),
            album: album.into(),
            songs: s.entry.len() as i32,
            days,
            day,
            month,
            expires,
            visits: s.visit_count.min(i32::MAX as u64) as i32,
            cover: (first.and_then(|f| f.cover_art.clone()))
                .and_then(|c| self.covers.kept(&c))
                .unwrap_or_default(),
        }
    }

    pub fn share_wants_cover(&mut self, id: &str) {
        let cover = (self.links.list.iter())
            .find(|s| s.id == id)
            .and_then(|s| s.entry.first())
            .and_then(|f| f.cover_art.clone());
        if let Some(c) = cover
            && let Some(image) = self.covers.get(&c)
        {
            self.set_cover(&c, &image);
        }
    }

    pub(super) fn share_cover(&self, id: &str, image: &Image) {
        for (i, s) in self.links.list.iter().enumerate() {
            if s.entry.first().and_then(|f| f.cover_art.as_deref()) == Some(id)
                && let Some(mut line) = self.links.lines.row_data(i)
            {
                line.cover = image.clone();
                self.links.lines.set_row_data(i, line);
            }
        }
    }

    /// Share the songs picked.
    pub fn share_picked(&mut self) {
        let catalogue = self.catalogue();
        let ids = (self.picked_songs().into_iter())
            .map(|s| s.id)
            .filter(|id| catalogue.can(id).list)
            .collect();
        self.share(ids);
    }

    /// Share the album open.
    pub fn share_album(&mut self) {
        if let Some(a) = self.album.open() {
            self.share(vec![a.id.to_string()]);
        }
    }

    /// Share the playlist open.
    pub fn share_playlist(&mut self) {
        if let Some(p) = self.playlists.open() {
            self.share(vec![p.id.to_string()]);
        }
    }

    /// Have the server make a link to `ids`; it comes as [`SharesMsg::Shared`], to copy.
    fn share(&mut self, ids: Vec<String>) {
        let Some(c) = self.client() else { return };
        if ids.is_empty() {
            return;
        }
        self.ask(
            async move {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                c.create_share(&ids, None, None)
                    .await
                    .map_err(|e| e.to_string())
            },
            |_, r| Msg::Shares(SharesMsg::Shared(r)),
        );
    }

    fn shared(&mut self, r: Result<ss::Share, String>) {
        let Some(app) = self.ui() else { return };
        let shares = app.global::<Shares>();
        match r {
            Ok(share) => {
                self.copy_text(&share.url);
                shares.set_copied(share.url.as_str().into());
                if app.global::<Library>().get_view() == View::Shares {
                    self.show_shares();
                }
            }
            Err(e) => {
                tracing::warn!("the server did not share: {e}");
                shares.set_failed(true);
            }
        }
    }

    pub fn copy_share(&mut self, id: &str) {
        if let Some(url) = self
            .links
            .list
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.url.clone())
        {
            self.copy_text(&url);
            if let Some(app) = self.ui() {
                app.global::<Shares>().set_copied(url.into());
            }
        }
    }

    /// Open the dialog that changes the share `id`.
    pub fn edit_share(&self, id: &str) {
        let (Some(s), Some(app)) = (self.links.list.iter().find(|s| s.id == id), self.ui()) else {
            return;
        };
        let shares = app.global::<Shares>();
        shares.set_edit_description(s.description.clone().unwrap_or_default().into());
        shares.set_editing(id.into());
    }

    /// Change the share being edited: its description, and its expiry as chosen (0 as it is, 1 never, 2 in a day,
    /// 3 a week, 4 a month).
    pub fn save_share(&mut self, description: &str, expiry: usize) {
        let (Some(c), Some(app)) = (self.client(), self.ui()) else {
            return;
        };
        let shares = app.global::<Shares>();
        let id = shares.get_editing().to_string();
        shares.set_editing("".into());
        let expires = match expiry {
            0 => None,
            1 => Some(0),
            n => Some(now_ms() + [DAY_MS, 7 * DAY_MS, 30 * DAY_MS][(n - 2).min(2)]),
        };
        let description = description.trim().to_string();
        self.asked.list = self.ask(
            async move {
                c.update_share(&id, &description, expires).await?;
                c.get_shares().await
            },
            |n, r| Msg::Shares(SharesMsg::List(n, r.map_err(|e| e.to_string()))),
        );
    }

    pub fn delete_share(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        if let Some(i) = self.links.list.iter().position(|s| s.id == id) {
            self.links.list.remove(i);
            self.links.lines.remove(i);
        }
        let id = id.to_string();
        self.asked.list = self.ask(
            async move {
                c.delete_share(&id).await?;
                c.get_shares().await
            },
            |n, r| Msg::Shares(SharesMsg::List(n, r.map_err(|e| e.to_string()))),
        );
    }

    /// Put `text` on the clipboard.
    pub(super) fn copy_text(&mut self, text: &str) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new()
                .inspect_err(|e| tracing::warn!("no clipboard: {e}"))
                .ok();
        }
        if let Some(clipboard) = &mut self.clipboard
            && let Err(e) = clipboard.set_text(text)
        {
            tracing::warn!("cannot copy: {e}");
        }
    }
}
