// SPDX-License-Identifier: GPL-3.0-only
//! The servers: the one chosen connecting and what it has besides music, the list of servers and the form that adds
//! or changes one, the server's scan, and About and Troubleshooting (the log, the error report, updates). The server
//! chosen itself stays with [`Desktop`], as every area asks it. Its state is its own: nothing outside this module
//! reaches its fields.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Weak;
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::diagnostics::{self, format_time, now_ms};
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Desktop, Listing, Msg, with};
use crate::about;
use crate::server::{Checked, Field, Form};
use crate::ui::{
    AlbumList, App, Library, LogLine, Podcasts, Queue, Radio, ServerRow, Settings, Shares, Songs,
    Update,
};

/// How often a scan on the server is asked about while it runs.
const SCAN_POLL: Duration = Duration::from_secs(2);

/// What the server has besides music.
#[derive(Debug, Clone, Copy)]
pub struct Can {
    podcasts: bool,
    radio: bool,
    shares: bool,
}

/// The server form's last check, the server's scan, and the numbers of the latest questions.
#[derive(Debug, Default)]
pub struct Servers {
    /// The address the server form checked last and the certificate it saw there: saving trusts that one.
    form_seen: Option<(String, String)>,
    /// Whether the server scans its music folders.
    scanning: bool,
    /// The numbers of the latest questions: connecting, the scan, the form, desktop-latest.
    connect: u64,
    scan: u64,
    form: u64,
    release: u64,
}

/// What comes back to the servers.
#[derive(Debug)]
pub enum ServersMsg {
    /// The server answered on connecting.
    Connected(u64, Result<ss::ServerInfo, String>),
    /// How far the server's scan is.
    Scan(u64, Result<ss::ScanStatus, String>),
    /// The server of the form answered; keep it where `true`.
    Checked(u64, bool, Box<Result<Checked, (Field, String)>>),
    /// The build of desktop-latest.
    Release(u64, Result<about::Release, String>),
    /// What the server `name` has besides music.
    Can(String, Can),
}

impl Servers {
    /// Another server is chosen: no scan of it is known.
    pub(super) fn forget_scan(&mut self) {
        self.scanning = false;
    }
}

/// The callbacks of the servers, the server form, About and Troubleshooting.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let settings = app.global::<Settings>();
    let w = on();
    settings.on_choose_server(move |i| with(&w, move |d| d.choose_server(i)));
    let w = on();
    settings.on_add_server(move || with(&w, |d| d.open_form(None)));
    let w = on();
    settings.on_edit_server(move |i| with(&w, move |d| d.open_form(Some(i))));
    let w = on();
    settings.on_remove_server(move |i| with(&w, move |d| d.remove_server(i)));
    let w = on();
    settings.on_check_server(move || with(&w, |d| d.check_form(false)));
    let w = on();
    settings.on_save_server(move || with(&w, |d| d.check_form(true)));
    let w = on();
    settings.on_rescan_server(move || with(&w, |d| d.rescan_server()));
    let w = on();
    settings.on_show_log(move || with(&w, |d| d.show_log()));
    let w = on();
    settings.on_save_report(move || with(&w, |d| d.save_report()));
    let w = on();
    settings.on_check_updates(move || with(&w, |d| d.check_updates()));
    settings.on_open_report_folder(|path| {
        if let Some(dir) = Path::new(path.as_str()).parent() {
            about::open(dir);
        }
    });
    settings.on_download_update(|| about::open(about::RELEASE_PAGE));
}

impl Desktop {
    pub(super) fn servers_msg(&mut self, msg: ServersMsg) {
        match msg {
            ServersMsg::Connected(n, r) if n == self.servers.connect => self.connected(r),
            ServersMsg::Scan(n, r) if n == self.servers.scan => self.server_scanned(r),
            ServersMsg::Checked(n, keep, r) if n == self.servers.form => self.checked(keep, *r),
            ServersMsg::Release(n, r) if n == self.servers.release => self.show_release(r),
            ServersMsg::Can(server, can) => self.can(&server, can),
            // An answer to a question asked again since.
            ServersMsg::Connected(..)
            | ServersMsg::Scan(..)
            | ServersMsg::Checked(..)
            | ServersMsg::Release(..) => {}
        }
    }

    /// Connect to the server chosen: its name and version, then its scan and what it has besides music.
    pub(super) fn ask_connect(&mut self, c: ss::Client) {
        self.servers.connect = self.ask(
            async move { c.connect().await.map_err(|e| e.to_string()) },
            |n, r| Msg::Servers(ServersMsg::Connected(n, r)),
        );
    }

    /// Ask what the server has besides music, as some servers have no podcasts or stations: their sections show
    /// only where it has them.
    fn probe(&mut self) {
        let (Some(c), Some(server)) = (self.client(), self.server.as_ref()) else {
            return;
        };
        let name = server.name.clone();
        self.ask(
            async move {
                Can {
                    podcasts: c.get_podcasts(false, None).await.is_ok(),
                    radio: c.get_internet_radio_stations().await.is_ok(),
                    shares: c.get_shares().await.is_ok(),
                }
            },
            move |_, can| Msg::Servers(ServersMsg::Can(name, can)),
        );
    }

    fn can(&mut self, server: &str, can: Can) {
        if self.server.as_ref().is_some_and(|s| s.name == server)
            && let Some(app) = self.ui()
        {
            app.global::<Podcasts>().set_can(can.podcasts);
            app.global::<Radio>().set_can(can.radio);
            app.global::<Shares>().set_can(can.shares);
            app.global::<Songs>().set_can_share(can.shares);
            self.show_nav();
        }
    }

    fn connected(&mut self, r: Result<ss::ServerInfo, String>) {
        let (Some(server), Some(app)) = (self.server.as_mut(), self.app.upgrade()) else {
            return;
        };
        match r {
            Ok(info) => {
                server.kind = [info.server_type, info.server_version]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let client = server.client.clone();
                if self.config.playback.sync_queue
                    && !self.opening.opened()
                    && self.session.snapshot().queue.is_empty()
                {
                    let session = Arc::clone(&self.session);
                    tokio::spawn(async move {
                        if let Err(e) = session.load_play_queue().await {
                            tracing::warn!("cannot load the queue from the server: {e}");
                        }
                    });
                }
                self.servers.scan = self.ask(
                    async move { client.get_scan_status().await.map_err(|e| e.to_string()) },
                    |n, r| Msg::Servers(ServersMsg::Scan(n, r)),
                );
                self.probe();
            }
            Err(e) => {
                tracing::warn!("the server does not answer: {e}");
                app.global::<Library>().set_problem(true);
            }
        }
        self.show_servers(&app);
    }

    pub(super) fn show_servers(&self, app: &App) {
        let s = app.global::<Settings>();
        let current = self.server.as_ref().map(|s| s.name.as_str());
        s.set_servers(ModelRc::new(VecModel::from(
            self.config
                .profiles
                .iter()
                .map(|(name, p)| ServerRow {
                    name: name.as_str().into(),
                    address: crate::server::address(p).into(),
                    current: current == Some(name.as_str()),
                })
                .collect::<Vec<_>>(),
        )));
        s.set_server_kind(
            self.server
                .as_ref()
                .map(|s| s.kind.as_str())
                .unwrap_or_default()
                .into(),
        );
        s.set_server_scanning(self.servers.scanning);
        s.set_sync_queue(self.config.playback.sync_queue);
        s.set_scrobble(self.config.playback.scrobble);
        s.set_anonymize(self.config.troubleshooting.anonymize_file_names);
        let lib = app.global::<Library>();
        lib.set_empty(
            self.server.is_none()
                && self.config.local.folders.is_empty()
                && self.library.is_empty(),
        );
        lib.set_server(self.server.is_some());
        app.global::<Queue>().set_can_save(self.server.is_some());
        app.global::<Songs>().set_server(self.server.is_some());
        s.set_with_server(self.server.is_some());
        lib.set_server_name(current.unwrap_or_default().into());
    }

    /// The `i`th profile, or none.
    fn profile_name(&self, i: i32) -> Option<String> {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.config.profiles.keys().nth(i).cloned())
    }

    pub fn choose_server(&mut self, i: i32) {
        let name = self.profile_name(i);
        self.choose(name);
    }

    /// Ask the server to read its music folders again.
    pub fn rescan_server(&mut self) {
        let Some(c) = self.client() else { return };
        self.servers.scan = self.ask(
            async move { c.start_scan().await.map_err(|e| e.to_string()) },
            |n, r| Msg::Servers(ServersMsg::Scan(n, r)),
        );
    }

    fn server_scanned(&mut self, r: Result<ss::ScanStatus, String>) {
        let was = self.servers.scanning;
        let status = match r {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("no scan status: {e}");
                ss::ScanStatus::default()
            }
        };
        self.servers.scanning = status.scanning;
        if let Some(app) = self.ui() {
            let s = app.global::<Settings>();
            s.set_server_scanning(status.scanning);
            s.set_server_songs(status.count.map_or(-1, |n| n.min(i32::MAX as u64) as i32));
        }
        if status.scanning {
            if let Some(c) = self.client() {
                self.servers.scan = self.ask(
                    async move {
                        tokio::time::sleep(SCAN_POLL).await;
                        c.get_scan_status().await.map_err(|e| e.to_string())
                    },
                    |n, r| Msg::Servers(ServersMsg::Scan(n, r)),
                );
            }
        } else if was {
            // The library changed: show it anew.
            self.lists.forget_left();
            match *self.lists.listing() {
                Listing::Albums(list) => self.show_list(list),
                Listing::Decade(_) => self.show_list(AlbumList::Years),
                _ => {}
            }
        }
    }

    /// The recent lines of the log, newest first.
    pub fn show_log(&self) {
        let Some(app) = self.ui() else { return };
        let lines = self.journal.lines().into_iter().rev().map(|l| LogLine {
            time: format_time(l.time)[11..19].into(),
            level: match l.level {
                tracing::Level::ERROR => 3,
                tracing::Level::WARN => 2,
                tracing::Level::INFO => 1,
                _ => 0,
            },
            text: l.message.into(),
        });
        app.global::<Settings>()
            .set_log(ModelRc::new(VecModel::from(lines.collect::<Vec<_>>())));
    }

    /// Write the error report for the developer beside the log file: the build, the system, the server, the
    /// playback settings and the log, of earlier runs too; without paths if the settings say so.
    pub fn save_report(&mut self) {
        let dir = self
            .journal
            .file()
            .and_then(|f| f.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.data_dir.clone());
        let stamp = format_time(now_ms()).replace([' ', ':'], "-");
        let path = dir.join(format!("infrasonic-report-{}.txt", &stamp[..19]));
        let text = diagnostics::report(
            &self.about(),
            &[("Log", &self.journal.text())],
            self.config.troubleshooting.anonymize_file_names,
        );
        let saved = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text));
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        match saved {
            Ok(()) => {
                s.set_report(path.to_string_lossy().as_ref().into());
                s.set_report_problem("".into());
            }
            Err(e) => {
                s.set_report("".into());
                s.set_report_problem(e.to_string().into());
            }
        }
    }

    /// What the error report is about.
    fn about(&self) -> String {
        let p = &self.config.playback;
        let streaming = match p.max_bit_rate {
            0 => "original files".into(),
            k => format!("{k} kbit/s {}", p.format),
        };
        let server = self
            .server
            .as_ref()
            .map_or("none (the music on the computer)", |s| {
                if s.kind.is_empty() {
                    "not answered"
                } else {
                    &s.kind
                }
            });
        format!(
            "App: infrasonic {} (desktop player), build {}, commit {}, {}\nSystem: {} {}\nServer: {server}\n\
             Local music: {} songs in {} folders\nStreaming: {streaming}\nOutput: {}\n",
            about::VERSION,
            about::BUILD.unwrap_or("–"),
            about::COMMIT.unwrap_or("–"),
            about::DATE.unwrap_or("–"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.library.len(),
            self.config.local.folders.len(),
            p.device.as_deref().unwrap_or("default"),
        )
    }

    /// Ask desktop-latest for its build.
    pub fn check_updates(&mut self) {
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_update(Update::Checking);
        }
        self.servers.release = self.ask(about::latest(), |n, r| {
            Msg::Servers(ServersMsg::Release(n, r))
        });
    }

    fn show_release(&mut self, r: Result<about::Release, String>) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        match r {
            Ok(r) if about::build().is_some_and(|b| r.build > b) => {
                s.set_update_build(r.build.to_string().into());
                s.set_update(Update::Newer);
            }
            Ok(_) => s.set_update(Update::Current),
            Err(e) => {
                tracing::warn!("cannot look for an update: {e}");
                s.set_update_problem(e.into());
                s.set_update(Update::Failed);
            }
        }
    }

    /// Open the form for a new server, or for the `i`th.
    pub fn open_form(&mut self, i: Option<i32>) {
        let form = i
            .and_then(|i| self.profile_name(i))
            .and_then(|n| self.config.profiles.get(&n).map(|p| Form::of(&n, p)))
            .unwrap_or_default();
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        s.set_form_new(form.editing.is_none());
        s.set_form_editing(form.editing.unwrap_or_default().into());
        s.set_form_name(form.name.into());
        s.set_form_url(form.url.into());
        s.set_form_api_key(form.api_key);
        s.set_form_user(form.user.into());
        s.set_form_password(SharedString::new());
        s.set_form_key(form.key.into());
        s.set_form_self_signed(form.self_signed);
        s.set_form_plain(form.plain);
        s.set_form_problem(0);
        s.set_form_server(SharedString::new());
        s.set_form_certificate(SharedString::new());
        s.set_form_busy(false);
        s.set_form_open(true);
        self.servers.form = 0;
        self.servers.form_seen = None;
    }

    /// Check the form's server; keep it if it answers, where `keep`.
    pub fn check_form(&mut self, keep: bool) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        let editing = s.get_form_editing().to_string();
        let form = Form {
            editing: (!s.get_form_new()).then_some(editing),
            name: s.get_form_name().into(),
            url: s.get_form_url().into(),
            api_key: s.get_form_api_key(),
            user: s.get_form_user().into(),
            password: s.get_form_password().into(),
            key: s.get_form_key().into(),
            self_signed: s.get_form_self_signed(),
            plain: s.get_form_plain(),
            seen: (self.servers.form_seen.as_ref())
                .filter(|(url, _)| url == s.get_form_url().trim().trim_end_matches('/'))
                .map(|(_, certificate)| certificate.clone()),
        };
        let kept = form
            .editing
            .as_ref()
            .and_then(|n| self.config.profiles.get(n).cloned());
        s.set_form_busy(true);
        self.servers.form = self.ask(form.check(kept), move |n, r| {
            Msg::Servers(ServersMsg::Checked(n, keep, Box::new(r)))
        });
    }

    fn checked(&mut self, keep: bool, r: Result<Checked, (Field, String)>) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        s.set_form_busy(false);
        let c = match r {
            Ok(c) => c,
            Err((field, e)) => {
                tracing::info!("the server does not take the form: {e}");
                s.set_form_server(SharedString::new());
                s.set_form_certificate(SharedString::new());
                s.set_form_problem(match field {
                    Field::Address => 1,
                    Field::Login => 2,
                    Field::Certificate => 3,
                    Field::Other => 4,
                });
                return;
            }
        };
        s.set_form_problem(0);
        s.set_form_server(c.server.as_str().into());
        // On first use the certificate seen is the one trusted from then on: shown, so that it can be
        // compared with the server's before saving (someone in the middle would show their own).
        let grouped = (c.profile.certificate.as_deref())
            .map(crate::server::grouped_fingerprint)
            .unwrap_or_default();
        s.set_form_certificate(grouped.into());
        if let Some(certificate) = &c.profile.certificate {
            self.servers.form_seen = Some((c.profile.url.clone(), certificate.clone()));
        }
        // A certificate trusted on first use is shown before it is saved; saving again pins it.
        if !keep || c.first_use {
            return;
        }
        let Checked {
            name,
            mut profile,
            password,
            ..
        } = c;
        if let Some(pw) = password.filter(|_| profile.password_command.is_none()) {
            let stored = if self.keyring {
                infrasonic_core::config::store_password(&profile, &pw)
                    .inspect_err(|e| {
                        tracing::warn!("no keyring, the password goes into the file: {e}")
                    })
                    .is_ok()
            } else {
                false
            };
            if !stored {
                profile.password = Some(pw);
            }
        }
        if !s.get_form_new() {
            let old = s.get_form_editing().to_string();
            self.config.profiles.remove(&old);
        }
        self.config.profiles.insert(name.clone(), profile);
        s.set_form_open(false);
        self.choose(Some(name));
    }

    /// Forget the `i`th server; the library comes from the folders alone if it was the one chosen.
    pub fn remove_server(&mut self, i: i32) {
        let Some(name) = self.profile_name(i) else {
            return;
        };
        self.config.profiles.remove(&name);
        if self.config.default_profile.as_ref() == Some(&name) {
            self.config.default_profile = None;
        }
        self.save();
        if self.server.as_ref().is_some_and(|s| s.name == name) {
            self.choose(None);
        } else if let Some(app) = self.ui() {
            self.show_servers(&app);
        }
    }
}
