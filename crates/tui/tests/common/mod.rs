// SPDX-License-Identifier: GPL-3.0-only
//! Drives the TUI headless (ratatui `TestBackend`).

// Each test binary uses part of it.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use infrasonic_core::config::LocalFolders;
use infrasonic_core::diagnostics::Journal;
use infrasonic_core::local::LocalLibrary;
use infrasonic_core::{Config, Session, SessionEvent};
use infrasonic_tui::app::{App, Msg};
use infrasonic_tui::cover::Cover;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tokio::sync::mpsc::UnboundedReceiver;

pub struct Harness {
    pub app: App,
    msgs: UnboundedReceiver<Msg>,
    events: UnboundedReceiver<SessionEvent>,
    term: Terminal<TestBackend>,
    pub name: String,
    /// Holds the log file, the error report, the local library and the settings file.
    pub dir: tempfile::TempDir,
}

/// The local library of `testdata/local`.
pub fn local_folders() -> LocalFolders {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local");
    LocalFolders {
        folders: vec![root.canonicalize().expect("testdata/local")],
        excluded: Vec::new(),
        without_server: false,
    }
}

impl Harness {
    pub fn new(
        name: &str,
        (session, events): (Session, UnboundedReceiver<SessionEvent>),
        config: Config,
    ) -> Self {
        let dir = tempfile::tempdir().expect("dir");
        let local_dir = dir.path().join("local");
        std::fs::create_dir(&local_dir).expect("dir");
        let local = Arc::new(LocalLibrary::new(local_dir));
        let (mut app, msgs) = App::new(
            Arc::new(session),
            config,
            Arc::new(Journal::with_file(dir.path().join("infrasonic.log"))),
            Cover::disabled(),
            Some(local),
        );
        app.config_path = Some(dir.path().join("config.toml"));
        infrasonic_tui::i18n::set_language(infrasonic_tui::i18n::Lang::En);
        app.start();
        let term = Terminal::new(TestBackend::new(130, 40)).expect("terminal");
        Self {
            app,
            msgs,
            events,
            term,
            name: name.to_string(),
            dir,
        }
    }

    /// Process messages and ticks until nothing happens for a while.
    pub async fn settle(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut quiet_since = Instant::now();
        while Instant::now() < deadline {
            tokio::select! {
                Some(m) = self.msgs.recv() => { self.app.on_msg(m); quiet_since = Instant::now(); }
                Some(e) = self.events.recv() => self.app.on_session(e),
                _ = tokio::time::sleep(Duration::from_millis(50)) => self.app.on_tick(),
            }
            if self.app.busy() == 0 && quiet_since.elapsed() > Duration::from_millis(400) {
                return;
            }
        }
        panic!(
            "{}: app did not settle; busy={}",
            self.name,
            self.app.busy()
        );
    }

    /// Process events until the screen contains `text`.
    pub async fn wait_for(&mut self, text: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let s = self.screen();
            if s.contains(text) {
                return s;
            }
            assert!(
                Instant::now() < deadline,
                "{}: `{text}` not on screen:\n{s}",
                self.name
            );
            tokio::select! {
                Some(m) = self.msgs.recv() => self.app.on_msg(m),
                Some(e) = self.events.recv() => self.app.on_session(e),
                _ = tokio::time::sleep(Duration::from_millis(50)) => self.app.on_tick(),
            }
        }
    }

    /// Process messages, events and ticks for `time`, as the terminal does meanwhile.
    pub async fn run_for(&mut self, time: Duration) {
        let until = tokio::time::Instant::now() + time;
        loop {
            tokio::select! {
                Some(m) = self.msgs.recv() => self.app.on_msg(m),
                Some(e) = self.events.recv() => self.app.on_session(e),
                _ = tokio::time::sleep(Duration::from_millis(50)) => self.app.on_tick(),
                _ = tokio::time::sleep_until(until) => return,
            }
        }
    }

    pub fn key(&mut self, code: KeyCode) {
        self.app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    pub fn chars(&mut self, s: &str) {
        for c in s.chars() {
            self.key(KeyCode::Char(c));
        }
    }

    pub fn screen(&mut self) -> String {
        let app = &mut self.app;
        self.term
            .draw(|f| infrasonic_tui::ui::draw(app, f))
            .expect("draw");
        let buf = self.term.backend().buffer();
        let w = buf.area.width as usize;
        buf.content
            .chunks(w)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
}
