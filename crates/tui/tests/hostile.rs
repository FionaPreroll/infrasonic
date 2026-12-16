// SPDX-License-Identifier: GPL-3.0-only
//! The terminal player against the hostile server (`infrasonic_e2e::hostile`, red-team campaign
//! R1): payloads in every text field must reach the screen as text, never as escape sequences.
//! Runs only with `INFRASONIC_HOSTILE=1`: CI starts it by hand (`hostile.yml`).

mod common;

use common::Harness;
use crossterm::event::KeyCode;
use infrasonic_core::config::Playback;
use infrasonic_core::{Config, Profile, Session};
use infrasonic_e2e::hostile::{self, Scenario};
use infrasonic_e2e::null_output;

#[tokio::test]
async fn payloads_reach_the_screen_as_text() {
    if std::env::var("INFRASONIC_HOSTILE").is_err() {
        eprintln!("INFRASONIC_HOSTILE not set; skipping hostile server test");
        return;
    }
    let server = hostile::start().await.expect("hostile server");
    let profile = Profile {
        url: server.url(Scenario::Payloads),
        username: "alice".into(),
        password: Some("secret".into()),
        ..Default::default()
    };
    let playback = Playback {
        sync_queue: false,
        scrobble: false,
        ..Playback::default()
    };
    let session = Session::connect("hostile", &profile, playback.clone(), null_output(10.0))
        .await
        .expect("connect");
    let config = Config {
        playback,
        ..Config::default()
    };
    let mut h = Harness::new("hostile", session, config);
    h.settle().await;
    // The payloads show as text: the first one names itself.
    h.wait_for("clipboard").await;
    let mut screens = Vec::new();
    for key in ['1', '2', '3', '4', '5', '6', '7', '8', '9'] {
        h.key(KeyCode::Char(key));
        h.settle().await;
        screens.push((format!("view {key}"), h.screen()));
        h.key(KeyCode::Enter);
        h.settle().await;
        screens.push((format!("view {key}, opened"), h.screen()));
        h.key(KeyCode::Enter);
        h.settle().await;
        screens.push((format!("view {key}, played"), h.screen()));
        h.key(KeyCode::Esc);
        h.settle().await;
    }
    h.key(KeyCode::Char('w'));
    h.settle().await;
    screens.push(("queue".into(), h.screen()));
    for (name, screen) in screens {
        let bad: Vec<_> = screen
            .chars()
            .filter(|c| c.is_control() && *c != '\n')
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:?}\n{screen}");
    }
    assert!(server.elsewhere().is_empty(), "{:?}", server.elsewhere());
}

/// When the player gives up on a server, the server's error goes to the terminal outside the
/// screen (stderr), where ratatui filters nothing: it arrives as text.
#[tokio::test(flavor = "multi_thread")]
async fn a_servers_error_reaches_the_terminal_as_text() {
    if std::env::var("INFRASONIC_HOSTILE").is_err() {
        eprintln!("INFRASONIC_HOSTILE not set; skipping hostile server test");
        return;
    }
    let server = hostile::start().await.expect("hostile server");
    let dir = tempfile::tempdir().expect("dir");
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "default_profile = \"hostile\"\n\n[profiles.hostile]\nurl = \"{}\"\nusername = \"alice\"\n",
            server.url(Scenario::Error)
        ),
    )
    .expect("config");
    let home = dir.path().to_path_buf();
    let out = tokio::task::spawn_blocking(move || {
        std::process::Command::new(env!("CARGO_BIN_EXE_infrasonic-tui"))
            .arg("--config")
            .arg(&config)
            .env("INFRASONIC_PASSWORD", "secret")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_STATE_HOME", home.join("state"))
            .stdin(std::process::Stdio::null())
            .output()
    })
    .await
    .expect("join")
    .expect("the terminal player runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("infrasonic:"), "{stderr}");
    // The server's own message is there (its payloads name themselves), as text.
    assert!(stderr.contains("clipboard"), "{stderr}");
    assert!(
        !stderr.chars().any(|c| c.is_control() && c != '\n'),
        "{stderr:?}"
    );
}
