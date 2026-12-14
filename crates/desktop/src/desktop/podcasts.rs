// SPDX-License-Identifier: GPL-3.0-only
//! The server's podcasts (LIB-podcasts): the newest episodes and the podcasts subscribed to, a podcast's page, and
//! what the server does with them (add, delete, look for new episodes, fetch an episode from the provider). An
//! episode plays as a song; where it was left the session keeps, as for every long track.

use std::rc::Rc;

use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Image, Model as _, ModelRc, VecModel};

use super::{Desktop, Msg, clock, comfort};
use crate::ui::{
    Ask, EpisodeLine, EpisodeState, Library, PodcastCard, PodcastHead, PodcastRow, Podcasts, View,
};

/// The newest episodes over the podcasts.
const NEWEST: u32 = 5;
/// The most characters of a podcast's description shown.
const DESCRIPTION: usize = 400;
/// An episode out for less than this many days and not begun is new.
const FRESH_DAYS: i32 = 7;

/// What the podcast pages show, as the server sent it.
#[derive(Default)]
pub struct Casts {
    channels: Vec<ss::PodcastChannel>,
    newest: Vec<ss::PodcastEpisode>,
    channel: Option<ss::PodcastChannel>,
    rows: Vec<Rc<VecModel<PodcastCard>>>,
    newest_lines: Rc<VecModel<EpisodeLine>>,
    lines: Rc<VecModel<EpisodeLine>>,
}

/// What was asked of the server about podcasts, to show anew when it is done.
#[derive(Debug, Clone, Copy)]
pub enum Done {
    Added,
    Deleted,
    Changed,
}

impl Desktop {
    /// Ask whether the server has podcasts: the section shows only then.
    pub(super) fn probe_podcasts(&mut self) {
        let (Some(c), Some(server)) = (self.client(), self.server.as_ref()) else {
            return;
        };
        let name = server.name.clone();
        self.ask(
            async move { c.get_podcasts(false, None).await.is_ok() },
            move |_, can| Msg::PodcastsCan(name, can),
        );
    }

    pub(super) fn podcasts_can(&mut self, server: &str, can: bool) {
        if self.server.as_ref().is_some_and(|s| s.name == server)
            && let Some(app) = self.ui()
        {
            app.global::<Podcasts>().set_can(can);
        }
    }

    /// The podcasts subscribed to and the newest episodes, asked again; those known stay until the server answers.
    pub fn show_podcasts(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Podcasts);
        }
        self.asked.list = self.ask(
            async move {
                let channels = c.get_podcasts(true, None).await?;
                let newest = c.get_newest_podcasts(NEWEST).await?;
                Ok((channels, newest))
            },
            |n, r: Result<_, ss::Error>| Msg::Podcasts(n, r.map_err(|e| e.to_string())),
        );
    }

    pub(super) fn podcasts_came(
        &mut self,
        r: Result<(Vec<ss::PodcastChannel>, Vec<ss::PodcastEpisode>), String>,
    ) {
        let (channels, newest) = match r {
            Ok(r) => r,
            Err(e) => {
                self.answer::<()>(Err(e));
                return;
            }
        };
        self.casts.channels = channels;
        self.casts.newest.clone_from(&newest);
        let lines: Vec<EpisodeLine> = (newest.iter())
            .map(|e| self.episode_line(e, true))
            .collect();
        self.casts.newest_lines.set_vec(lines);
        self.lay_out_podcasts();
        let Some(app) = self.ui() else { return };
        let p = app.global::<Podcasts>();
        p.set_newest(ModelRc::from(Rc::clone(&self.casts.newest_lines)));
        p.set_count(self.casts.channels.len() as i32);
        p.set_loaded(true);
    }

    /// Cut the podcasts into lines as wide as the grid.
    pub(super) fn lay_out_podcasts(&mut self) {
        let cards: Vec<PodcastCard> = (self.casts.channels.iter())
            .map(|c| PodcastCard {
                id: c.id.as_str().into(),
                title: c.title.clone().unwrap_or_default().into(),
                episodes: c.episode.len() as i32,
                cover: (c.cover_art.as_deref())
                    .and_then(|id| self.covers.kept(id))
                    .unwrap_or_default(),
            })
            .collect();
        self.casts.rows = (cards.chunks(self.columns))
            .map(|line| Rc::new(VecModel::from(line.to_vec())))
            .collect();
        let rows: Vec<PodcastRow> = (self.casts.rows.iter())
            .map(|r| PodcastRow {
                cards: ModelRc::from(Rc::clone(r)),
            })
            .collect();
        if let Some(app) = self.ui() {
            app.global::<Podcasts>()
                .set_rows(ModelRc::new(VecModel::from(rows)));
        }
    }

    /// The podcast `id`: what is known of it at once, its episodes as the server tells them now.
    pub fn open_podcast(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        if let Some(known) = self.casts.channels.iter().find(|c| c.id == id).cloned() {
            self.show_podcast(known);
        }
        if let Some(app) = self.ui() {
            app.global::<Library>().set_view(View::Podcast);
        }
        let id = id.to_string();
        self.asked.list = self.ask(
            async move {
                let found = c.get_podcasts(true, Some(&id)).await;
                found.map_err(|e| e.to_string()).and_then(|mut c| {
                    (!c.is_empty())
                        .then(|| c.swap_remove(0))
                        .ok_or_else(|| "no such podcast".to_string())
                })
            },
            Msg::Podcast,
        );
    }

    pub(super) fn podcast_came(&mut self, r: Result<ss::PodcastChannel, String>) {
        match r {
            Ok(channel) => self.show_podcast(channel),
            Err(e) => tracing::warn!("cannot open the podcast: {e}"),
        }
    }

    fn show_podcast(&mut self, mut channel: ss::PodcastChannel) {
        // Newest first; dates as the server writes them, "YYYY-MM-DD…".
        channel
            .episode
            .sort_by(|a, b| b.publish_date.cmp(&a.publish_date));
        let lines: Vec<EpisodeLine> = (channel.episode.iter())
            .map(|e| self.episode_line(e, false))
            .collect();
        self.casts.lines.set_vec(lines);
        let Some(app) = self.ui() else { return };
        let p = app.global::<Podcasts>();
        p.set_head(PodcastHead {
            id: channel.id.as_str().into(),
            title: channel.title.clone().unwrap_or_default().into(),
            description: plain(channel.description.as_deref().unwrap_or_default()).into(),
            episodes: channel.episode.len() as i32,
            ready: channel.episode.iter().filter(|e| ready(e)).count() as i32,
            cover: (channel.cover_art.clone())
                .and_then(|c| self.covers.get(&c))
                .unwrap_or_default(),
        });
        p.set_episodes(ModelRc::from(Rc::clone(&self.casts.lines)));
        self.casts.channel = Some(channel);
    }

    fn episode_line(&mut self, e: &ss::PodcastEpisode, newest: bool) -> EpisodeLine {
        let channel =
            (e.channel_id.as_ref()).and_then(|id| self.casts.channels.iter().find(|c| c.id == *id));
        let podcast = channel.and_then(|c| c.title.clone()).unwrap_or_default();
        let cover = (e.cover_art.clone())
            .or_else(|| channel.and_then(|c| c.cover_art.clone()))
            .and_then(|c| self.covers.get(&c))
            .unwrap_or_default();
        let date = e.publish_date.as_deref().unwrap_or_default();
        let today = comfort::day_number(&comfort::now_date());
        let (days, day, month) = match (comfort::day_number(date), today) {
            (Some(d), Some(t)) => (
                (t - d).max(0) as i32,
                date.get(8..10).and_then(|d| d.parse().ok()).unwrap_or(0),
                date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1),
            ),
            _ => (-1, 0, 1),
        };
        let duration = e.duration.map(f64::from).unwrap_or(0.0);
        let left_at = (e.stream_id.as_ref()).and_then(|id| self.session.resume_position(id));
        let (left, progress) = match left_at {
            Some(at) if duration > 0.0 => (
                ((duration - at).max(0.0) / 60.0).ceil() as i32,
                (at / duration).clamp(0.0, 1.0) as f32,
            ),
            _ => (-1, 0.0),
        };
        EpisodeLine {
            id: e.id.as_str().into(),
            title: e.title.as_str().into(),
            podcast: if newest { podcast.into() } else { "".into() },
            podcast_id: e.channel_id.clone().unwrap_or_default().as_str().into(),
            days,
            day,
            month,
            time: e
                .duration
                .map(|d| clock(f64::from(d)))
                .unwrap_or_default()
                .into(),
            state: match e.status.as_deref() {
                _ if ready(e) => EpisodeState::Ready,
                Some("downloading") => EpisodeState::Loading,
                Some("error") => EpisodeState::Failed,
                _ => EpisodeState::Remote,
            },
            fresh: (0..FRESH_DAYS).contains(&days) && left < 0,
            left,
            progress,
            cover,
        }
    }

    /// Show the cover `id` on the podcast pages.
    pub(super) fn podcast_cover(&self, id: &str, image: &Image) {
        for row in &self.casts.rows {
            for (i, mut card) in row.iter().enumerate() {
                let channel = self
                    .casts
                    .channels
                    .iter()
                    .find(|c| c.id == card.id.as_str());
                if channel.and_then(|c| c.cover_art.as_deref()) == Some(id) {
                    card.cover = image.clone();
                    row.set_row_data(i, card);
                }
            }
        }
        let episodes = |list: &[ss::PodcastEpisode], lines: &VecModel<EpisodeLine>| {
            for (i, e) in list.iter().enumerate() {
                let channel = (e.channel_id.as_ref())
                    .and_then(|c| self.casts.channels.iter().find(|ch| ch.id == *c))
                    .or(self.casts.channel.as_ref());
                let cover = e
                    .cover_art
                    .as_deref()
                    .or(channel.and_then(|c| c.cover_art.as_deref()));
                if cover == Some(id)
                    && let Some(mut line) = lines.row_data(i)
                {
                    line.cover = image.clone();
                    lines.set_row_data(i, line);
                }
            }
        };
        episodes(&self.casts.newest, &self.casts.newest_lines);
        if let Some(channel) = &self.casts.channel {
            episodes(&channel.episode, &self.casts.lines);
            if channel.cover_art.as_deref() == Some(id)
                && let Some(app) = self.ui()
            {
                let p = app.global::<Podcasts>();
                let mut head = p.get_head();
                head.cover = image.clone();
                p.set_head(head);
            }
        }
    }

    pub fn podcast_wants_cover(&mut self, id: &str) {
        let cover = (self.casts.channels.iter())
            .find(|c| c.id == id)
            .and_then(|c| c.cover_art.clone());
        if let Some(c) = cover
            && let Some(image) = self.covers.get(&c)
        {
            self.set_cover(&c, &image);
        }
    }

    /// The episode `id`, as the pages know it.
    fn episode(&self, id: &str) -> Option<&ss::PodcastEpisode> {
        (self.casts.newest.iter())
            .chain(self.casts.channel.iter().flat_map(|c| &c.episode))
            .chain(self.casts.channels.iter().flat_map(|c| &c.episode))
            .find(|e| e.id == id)
    }

    pub fn play_episode(&mut self, id: &str, then: Then) {
        let Some(song) = self.episode(id).and_then(ss::PodcastEpisode::as_song) else {
            return;
        };
        match then {
            Then::Play => self.play(&[song], 0),
            Then::Next => self.enqueue(&[song], true),
            Then::Enqueue => self.enqueue(&[song], false),
        }
    }

    /// Continue the podcast `id` (the one open where empty): the newest episode begun, else the newest on the
    /// server.
    pub fn continue_podcast(&mut self, id: &str) {
        let channel = match id {
            "" => self.casts.channel.as_ref(),
            id => self.casts.channels.iter().find(|c| c.id == id),
        };
        let Some(channel) = channel else { return };
        let mut episodes: Vec<&ss::PodcastEpisode> =
            channel.episode.iter().filter(|e| ready(e)).collect();
        episodes.sort_by(|a, b| b.publish_date.cmp(&a.publish_date));
        let begun = episodes.iter().find(|e| {
            (e.stream_id.as_ref()).is_some_and(|s| self.session.resume_position(s).is_some())
        });
        if let Some(song) = begun.or(episodes.first()).and_then(|e| e.as_song()) {
            self.play(&[song], 0);
        }
    }

    /// Ask the server to fetch the episode `id` from the provider.
    pub fn fetch_episode(&mut self, id: &str) {
        for lines in [&self.casts.newest_lines, &self.casts.lines] {
            for (i, mut line) in lines.iter().enumerate() {
                if line.id == id {
                    line.state = EpisodeState::Loading;
                    lines.set_row_data(i, line);
                }
            }
        }
        let id = id.to_string();
        self.podcast_change(
            |c| async move { c.download_podcast_episode(&id).await },
            Done::Changed,
        );
    }

    pub fn refresh_podcasts(&mut self) {
        self.podcast_change(|c| async move { c.refresh_podcasts().await }, Done::Changed);
    }

    pub fn copy_feed(&mut self) {
        let Some(url) = self.casts.channel.as_ref().map(|c| c.url.clone()) else {
            return;
        };
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new()
                .inspect_err(|e| tracing::warn!("no clipboard: {e}"))
                .ok();
        }
        if let Some(clipboard) = &mut self.clipboard
            && let Err(e) = clipboard.set_text(url)
        {
            tracing::warn!("cannot copy the feed's address: {e}");
        }
    }

    /// Ask whether to delete the podcast open.
    pub fn ask_delete_podcast(&self) {
        let (Some(channel), Some(app)) = (&self.casts.channel, self.ui()) else {
            return;
        };
        let lib = app.global::<Library>();
        lib.set_ask_subject(channel.title.clone().unwrap_or_default().into());
        lib.set_ask(Ask::DeletePodcast);
    }

    pub(super) fn delete_podcast(&mut self) {
        let Some(id) = self.casts.channel.take().map(|c| c.id) else {
            return;
        };
        self.casts.channels.retain(|c| c.id != id);
        self.podcast_change(
            |c| async move { c.delete_podcast_channel(&id).await },
            Done::Deleted,
        );
        self.show_podcasts();
    }

    pub(super) fn add_podcast(&mut self, url: String) {
        if url.is_empty() {
            return;
        }
        if let Some(app) = self.ui() {
            app.global::<Podcasts>().set_not_added(false);
        }
        self.podcast_change(
            |c| async move { c.create_podcast_channel(&url).await },
            Done::Added,
        );
    }

    fn podcast_change<F>(&mut self, change: impl FnOnce(ss::Client) -> F, done: Done)
    where
        F: Future<Output = Result<(), ss::Error>> + Send + 'static,
    {
        let Some(c) = self.client() else { return };
        self.ask(change(c), move |_, r| {
            Msg::PodcastDone(r.map_err(|e| e.to_string()), done)
        });
    }

    /// The server did what was asked: show the page anew.
    pub(super) fn podcast_done(&mut self, r: Result<(), String>, done: Done) {
        let Some(app) = self.ui() else { return };
        if let Err(e) = r {
            tracing::warn!("the server did not do it: {e}");
            if matches!(done, Done::Added) {
                app.global::<Podcasts>().set_not_added(true);
            }
        }
        match app.global::<Library>().get_view() {
            View::Podcasts => self.show_podcasts(),
            View::Podcast => {
                let id = app.global::<Podcasts>().get_head().id;
                self.open_podcast(&id);
            }
            _ => {}
        }
    }
}

/// What to do with an episode.
#[derive(Debug, Clone, Copy)]
pub enum Then {
    Play,
    Next,
    Enqueue,
}

/// The episode is on the server, to play.
fn ready(e: &ss::PodcastEpisode) -> bool {
    e.status.as_deref() == Some("completed") && e.stream_id.is_some()
}

/// A description as plain text: without tags, with the common entities, in one line, cut to [`DESCRIPTION`].
fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                text.push(' ');
            }
            _ if !tag => text.push(c),
            _ => {}
        }
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let words: Vec<&str> = text.split_whitespace().collect();
    let text = words.join(" ");
    match text.char_indices().nth(DESCRIPTION) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_come_as_plain_text() {
        assert_eq!(
            plain("<p>Rooms &amp; halls,<br/>how\n they   sound.</p>"),
            "Rooms & halls, how they sound."
        );
        let long = "a".repeat(DESCRIPTION + 10);
        assert_eq!(plain(&long).chars().count(), DESCRIPTION + 1);
    }
}
