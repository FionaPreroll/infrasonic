// SPDX-License-Identifier: GPL-3.0-only
//! The server's internet radio (LIB-radio): its stations, to play, add, change and remove. A station plays as a track
//! of its own ([`infrasonic_core::RADIO_PREFIX`]), streamed straight from where it broadcasts. Its state is its own:
//! nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_subsonic as ss;
use slint::{ComponentHandle, ModelRc, VecModel};

use infrasonic_core::engine::Command;

use super::{Desktop, Msg, with};
use crate::ui::{App, Library, Player, Radio, StationLine, View};

/// What comes back to the radio page.
#[derive(Debug)]
pub enum RadioMsg {
    /// The server's stations.
    Stations(u64, Result<Vec<ss::InternetRadioStation>, String>),
    /// A station was added, changed or removed.
    Changed(Result<(), String>),
}

/// The stations as the server sent them, and their lines.
#[derive(Default)]
pub struct Stations {
    list: Vec<ss::InternetRadioStation>,
    lines: Rc<VecModel<StationLine>>,
}

/// The radio page's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let radio = app.global::<Radio>();
    let w = on();
    radio.on_show(move || with(&w, |d| d.show_radio()));
    let w = on();
    radio.on_play(move |id| with(&w, move |d| d.play_station(&id)));
    let w = on();
    radio.on_add(move || with(&w, |d| d.add_station()));
    let w = on();
    radio.on_edit(move |id| with(&w, move |d| d.edit_station(&id)));
    let w = on();
    radio.on_remove(move |id| with(&w, move |d| d.remove_station(&id)));
    let w = on();
    radio.on_open_home(move |id| with(&w, move |d| d.open_station_home(&id)));
    let w = on();
    radio.on_save(move |name, stream| with(&w, move |d| d.save_station(&name, &stream)));
}

impl Desktop {
    pub(super) fn radio_msg(&mut self, msg: RadioMsg) {
        match msg {
            RadioMsg::Stations(n, r) if n == self.asked.list => self.stations_came(r),
            RadioMsg::Changed(r) => self.stations_changed(r),
            // An answer to a question asked again since.
            RadioMsg::Stations(..) => {}
        }
    }

    /// The server's stations, asked again; those known stay until it answers.
    pub fn show_radio(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Radio);
        }
        self.asked.list = self.ask(
            async move {
                c.get_internet_radio_stations()
                    .await
                    .map_err(|e| e.to_string())
            },
            |n, r| Msg::Radio(RadioMsg::Stations(n, r)),
        );
    }

    fn stations_came(&mut self, r: Result<Vec<ss::InternetRadioStation>, String>) {
        self.stations.list = self.answer(r);
        self.show_stations();
        if let Some(app) = self.ui() {
            let radio = app.global::<Radio>();
            radio.set_stations(ModelRc::from(Rc::clone(&self.stations.lines)));
            radio.set_loaded(true);
        }
    }

    /// The stations' lines, the one playing marked.
    pub(super) fn show_stations(&self) {
        let playing = self.bar.now_id().unwrap_or_default();
        let lines: Vec<StationLine> = (self.stations.list.iter())
            .map(|s| StationLine {
                id: s.id.as_str().into(),
                name: s.name.as_str().into(),
                home: (s.home_page_url.as_deref())
                    .and_then(web_link)
                    .map(|u| {
                        let shown = u
                            .as_str()
                            .split_once("://")
                            .map_or(u.as_str(), |(_, rest)| rest);
                        shown.trim_end_matches('/').to_string()
                    })
                    .unwrap_or_default()
                    .into(),
                playing: infrasonic_core::radio_url(playing) == Some(s.stream_url.as_str()),
            })
            .collect();
        self.stations.lines.set_vec(lines);
    }

    fn station(&self, id: &str) -> Option<&ss::InternetRadioStation> {
        self.stations.list.iter().find(|s| s.id == id)
    }

    /// Play the station `id` instead of the queue.
    pub fn play_station(&mut self, id: &str) {
        let Some(s) = self.station(id) else { return };
        let song = ss::Child {
            id: format!("{}{}", infrasonic_core::RADIO_PREFIX, s.stream_url),
            title: s.name.clone(),
            ..ss::Child::default()
        };
        self.play(&[song], 0);
    }

    /// Open the form for a new station.
    pub fn add_station(&self) {
        self.open_station_form("", "", "");
    }

    /// Open the form for the station `id`.
    pub fn edit_station(&self, id: &str) {
        if let Some(s) = self.station(id) {
            self.open_station_form(id, &s.name, &s.stream_url);
        }
    }

    fn open_station_form(&self, id: &str, name: &str, stream: &str) {
        let Some(app) = self.ui() else { return };
        let radio = app.global::<Radio>();
        radio.set_editing(id.into());
        radio.set_form_name(name.into());
        radio.set_form_stream(stream.into());
        radio.set_refused(false);
        radio.set_form(true);
    }

    /// Keep the station of the form on the server: a new one, or the one being changed.
    pub fn save_station(&mut self, name: &str, stream: &str) {
        let (name, stream) = (name.trim().to_string(), stream.trim().to_string());
        let (Some(c), Some(app)) = (self.client(), self.ui()) else {
            return;
        };
        let radio = app.global::<Radio>();
        if name.is_empty() || web_link(&stream).is_none() {
            radio.set_refused(true);
            return;
        }
        let editing = radio.get_editing().to_string();
        let home = self.station(&editing).and_then(|s| s.home_page_url.clone());
        self.ask(
            async move {
                match editing.as_str() {
                    "" => c.create_internet_radio_station(&name, &stream, None).await,
                    id => {
                        c.update_internet_radio_station(id, &name, &stream, home.as_deref())
                            .await
                    }
                }
                .map_err(|e| e.to_string())
            },
            |_, r| Msg::Radio(RadioMsg::Changed(r)),
        );
    }

    pub fn remove_station(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        self.stations.list.retain(|s| s.id != id);
        self.show_stations();
        let id = id.to_string();
        self.ask(
            async move {
                c.delete_internet_radio_station(&id)
                    .await
                    .map_err(|e| e.to_string())
            },
            |_, r| Msg::Radio(RadioMsg::Changed(r)),
        );
    }

    fn stations_changed(&mut self, r: Result<(), String>) {
        let Some(app) = self.ui() else { return };
        let radio = app.global::<Radio>();
        match r {
            Ok(()) => radio.set_form(false),
            Err(e) => {
                tracing::warn!("the server did not change the stations: {e}");
                radio.set_refused(true);
            }
        }
        if app.global::<Library>().get_view() == View::Radio {
            self.show_radio();
        }
    }

    /// Open the home page of the station `id` in the browser.
    pub fn open_station_home(&self, id: &str) {
        if let Some(url) = (self.station(id))
            .and_then(|s| s.home_page_url.as_deref())
            .and_then(web_link)
        {
            crate::about::open(url.as_str());
        }
    }

    /// Whether a station plays: the player then has no previous, next or seeking.
    pub(super) fn live(&self) -> bool {
        self.bar
            .now_id()
            .is_some_and(|id| infrasonic_core::radio_url(id).is_some())
    }

    /// Previous or next, unless a station plays: it has neither.
    pub(super) fn unless_live(&self, command: Command) {
        if !self.live() {
            self.send(command);
        }
    }

    pub(super) fn show_live(&self, id: &str) {
        if let Some(app) = self.ui() {
            app.global::<Player>()
                .set_live(infrasonic_core::radio_url(id).is_some());
        }
    }
}

/// An address from the server that may be opened or streamed: http or https only.
fn web_link(text: &str) -> Option<url::Url> {
    url::Url::parse(text)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_opened_or_streamed() {
        assert!(web_link("https://radio.example.org/live").is_some());
        assert!(web_link("javascript:alert(1)").is_none());
        assert!(web_link("file:///etc/passwd").is_none());
        assert!(web_link("radio.example.org").is_none());
    }
}
