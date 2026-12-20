// SPDX-License-Identifier: GPL-3.0-only
//! The Kotlin interface against Navidrome and gonic (`scripts/e2e-servers.sh`). The calls are
//! the ones the app makes; without servers the tests return early.

use std::sync::Arc;
use std::time::{Duration, Instant};

use infrasonic_core::settings::ReplayGainSetting;
use infrasonic_e2e::{library, servers};
use infrasonic_ffi::*;
use parking_lot::Mutex;

mod common;
use common::block;

#[derive(Default)]
struct Recorder(Mutex<Vec<PlayerEvent>>);

impl PlayerListener for Recorder {
    fn on_event(&self, event: PlayerEvent) {
        self.0.lock().push(event);
    }
}

impl Recorder {
    fn wait(&self, what: &str, timeout: Duration, f: impl Fn(&[PlayerEvent]) -> bool) {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if f(&self.0.lock()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out waiting for {what}: {:?}", self.0.lock().last());
    }
}

fn profile(url: &str, auth: ServerAuth) -> ServerProfile {
    ServerProfile {
        id: "test".into(),
        name: "test".into(),
        url: url.into(),
        auth,
        allow_self_signed: false,
        pinned_certificate: None,
    }
}

fn app(dir: &tempfile::TempDir, speed: f64) -> Arc<Infrasonic> {
    Infrasonic::with_null_output(
        dir.path().join("data").to_string_lossy().into(),
        dir.path().join("cache").to_string_lossy().into(),
        speed,
    )
    .expect("app")
}

/// Poll a future once, then drop it, as a coroutine cancelled at once.
fn poll_once<T>(f: impl Future<Output = T>) {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let _ = std::pin::pin!(f).as_mut().poll(&mut cx);
}

#[test]
fn errors_without_server() {
    let dir = tempfile::tempdir().expect("tmp");
    let a = app(&dir, 1.0);
    assert_eq!(block(a.artists()), Err(FfiError::NotConnected));
    assert!(a.state().is_none());
    let e = block(a.test_connection(profile(
        "http://127.0.0.1:9",
        token_auth("u".into(), "p".into()),
    )))
    .expect_err("no server");
    assert!(matches!(e, FfiError::Network { .. }), "{e:?}");
}

#[test]
fn profiles_and_settings_are_saved() {
    let dir = tempfile::tempdir().expect("tmp");
    let a = app(&dir, 1.0);
    assert!(a.profiles().is_empty() && a.active_profile_id().is_none());
    let p = profile(
        "https://music.example.org",
        token_auth("me".into(), "pw".into()),
    );
    let k = ServerProfile {
        id: "k".into(),
        auth: ServerAuth::ApiKey { key: "abc".into() },
        allow_self_signed: true,
        pinned_certificate: Some("ab".repeat(32)),
        ..p.clone()
    };
    a.save_profiles(vec![p.clone(), k.clone()], Some("k".into()))
        .expect("save");
    let mut st = a.settings();
    st.playback.replay_gain = ReplayGainSetting::Album;
    st.playback.format = "opus".into();
    st.offline.download_bit_rate = Some(192);
    st.visualizer.seconds = 60;
    a.set_settings(st.clone());
    drop(a);

    let b = app(&dir, 1.0);
    assert_eq!(b.profiles(), vec![p, k]);
    assert_eq!(b.active_profile_id().as_deref(), Some("k"));
    assert_eq!(b.settings(), st);
    let text = std::fs::read_to_string(dir.path().join("data/profiles.json")).expect("file");
    assert!(!text.contains("\"pw\""), "password stored: {text}");
}

#[test]
fn library_and_playback() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let a = app(&dir, 20.0);
        let rec = Arc::new(Recorder::default());
        a.set_listener(Some(rec.clone()));

        let bad =
            block(a.test_connection(profile(&s.url, token_auth("admin".into(), "wrong".into()))))
                .expect_err("wrong password");
        assert!(matches!(bad, FfiError::Auth { .. }), "{}: {bad:?}", s.name);

        let p = profile(&s.url, token_auth("admin".into(), "admin".into()));
        let status = block(a.connect(p.clone())).expect("connect");
        assert!(status.online && !status.version.is_empty(), "{status:?}");
        assert_eq!(a.connected_profile().as_deref(), Some("test"));

        let groups = block(a.artists()).expect("artists");
        let names: Vec<_> = groups
            .iter()
            .flat_map(|g| &g.artists)
            .map(|a| a.name.clone())
            .collect();
        for n in library::ARTISTS {
            assert!(names.iter().any(|x| x == n), "{}: {names:?}", s.name);
        }
        let albums = block(a.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let sine = albums
            .iter()
            .find(|x| x.name == library::SINE_ALBUM)
            .expect("sine album");
        let album = block(a.album(sine.id.clone())).expect("album");
        assert!(album.songs.len() >= 2, "{}: {album:?}", s.name);

        let found = block(a.search("song".into(), 20, 0)).expect("search");
        assert!(!found.songs.is_empty(), "{}", s.name);
        // Songs lists them all, page by page.
        let first = block(a.all_songs(2, 0)).expect("songs");
        let next = block(a.all_songs(500, 2)).expect("more songs");
        assert_eq!(first.len(), 2, "{}", s.name);
        let all: Vec<_> = first.iter().chain(&next).map(|x| &x.id).collect();
        assert!(all.contains(&&album.songs[0].id), "{}: {all:?}", s.name);
        assert!(
            !next.iter().any(|x| first.iter().any(|f| f.id == x.id)),
            "{}",
            s.name
        );
        let folder = block(a.folder(None)).expect("folders");
        assert!(!folder.folders.is_empty(), "{}", s.name);
        let sub = block(a.folder(Some(folder.folders[0].id.clone()))).expect("folder");
        assert!(
            !sub.folders.is_empty() || !sub.songs.is_empty(),
            "{}",
            s.name
        );

        // Star a song and see it among the starred ones.
        let song = album.songs[0].clone();
        block(a.set_starred(ItemKind::Song, song.id.clone(), true)).expect("star");
        let starred = block(a.starred()).expect("starred");
        assert!(starred.songs.iter().any(|x| x.id == song.id), "{}", s.name);
        block(a.set_starred(ItemKind::Song, song.id.clone(), false)).expect("unstar");

        // Play the album to the end at 20× speed, with the spectrum listening.
        let loudest = Mutex::new((f32::MIN, 0));
        a.spectrum(64, SpectrumSpeed::Fast);
        a.play(album.songs.clone(), 0).expect("play");
        rec.wait("queue end", Duration::from_secs(60), |ev| {
            let spectrum = a.spectrum(64, SpectrumSpeed::Fast);
            let mut loudest = loudest.lock();
            for (band, &peak) in spectrum.peaks.iter().enumerate() {
                if peak > loudest.0 {
                    *loudest = (peak, band);
                }
            }
            ev.contains(&PlayerEvent::QueueEnded)
        });
        a.spectrum_stop();
        // The tones are 220 to 1320 Hz at -30 dBFS in mono.
        let (level, band) = *loudest.lock();
        let freq = 20.0 * 1000f32.powf((band as f32 + 0.5) / 64.0);
        assert!(
            level > -40.0 && (200.0..1500.0).contains(&freq),
            "{}: loudest {level} dB at {freq} Hz",
            s.name
        );
        let titles: Vec<String> = rec
            .0
            .lock()
            .iter()
            .filter_map(|e| match e {
                PlayerEvent::TrackChanged { item: Some(i) } => Some(i.song.title.clone()),
                _ => None,
            })
            .collect();
        let want: Vec<String> = album.songs.iter().map(|x| x.title.clone()).collect();
        assert_eq!(titles, want, "{}", s.name);
        let errors: Vec<_> = rec
            .0
            .lock()
            .iter()
            .filter(|e| matches!(e, PlayerEvent::Error { .. }))
            .cloned()
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", s.name);
        assert_eq!(a.queue().len(), album.songs.len());

        // Queue commands.
        a.command(PlayerCommand::PlayIndex { index: 1 })
            .expect("cmd");
        rec.wait("playing", Duration::from_secs(10), |_| {
            a.state()
                .is_some_and(|st| st.state == PlayState::Playing && st.index == Some(1))
        });
        a.command(PlayerCommand::Pause).expect("pause");
        rec.wait("paused", Duration::from_secs(10), |_| {
            a.state().is_some_and(|st| st.state == PlayState::Paused)
        });

        // Server play queue round trip.
        block(a.save_server_queue()).expect("save queue");
        a.command(PlayerCommand::Clear).expect("clear");
        // Else the old queue could pass for the restored one below, until the clear arrives.
        rec.wait("cleared queue", Duration::from_secs(10), |_| {
            a.queue().is_empty()
        });
        let n = block(a.load_server_queue()).expect("load queue");
        assert_eq!(n as usize, album.songs.len(), "{}", s.name);

        // Local queue for resuming playback.
        rec.wait("restored queue", Duration::from_secs(10), |_| {
            a.queue().len() == n as usize
        });
        a.save_local_queue().expect("save local queue");
        let q = a.local_queue().expect("local queue");
        assert_eq!(q.songs.len(), album.songs.len());
        assert_eq!(q.songs[0].id, album.songs[0].id);

        // Bookmarks.
        block(a.create_bookmark(song.id.clone(), 1500, Some("here".into()))).expect("bookmark");
        let marks = block(a.bookmarks()).expect("bookmarks");
        assert!(
            marks
                .iter()
                .any(|b| b.song.id == song.id && b.position_ms == 1500),
            "{}: {marks:?}",
            s.name
        );
        block(a.delete_bookmark(song.id.clone())).expect("delete bookmark");

        // Cover art comes through the client.
        if let Some(cover) = &album.songs[0].cover_art {
            let _ = block(a.cover_art(cover.clone(), Some(64)));
        }
        a.disconnect();
        assert!(a.state().is_none());
    }
}

#[test]
fn pinned_songs_play_offline() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let a = app(&dir, 20.0);
        let rec = Arc::new(Recorder::default());
        a.set_listener(Some(rec.clone()));
        let good = profile(&s.url, token_auth("admin".into(), "admin".into()));
        block(a.connect(good.clone())).expect("connect");
        let albums = block(a.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let sine = albums
            .iter()
            .find(|x| x.name == library::SINE_ALBUM)
            .expect("sine album");
        let songs = block(a.album(sine.id.clone())).expect("album").songs;

        // Queued twice, downloaded once. A run cancelled at once leaves its song queued, and
        // the next run downloads it.
        a.queue_downloads(songs.clone()).expect("queue");
        a.queue_downloads(songs.clone()).expect("queue");
        assert_eq!(a.download_queue().expect("queue").songs.len(), songs.len());
        poll_once(a.run_downloads(true));
        // The run goes on in the app's runtime until the abort reaches it, which lets go of its
        // song a moment after the call returned.
        until("the cancelled run to let go of its song", || {
            a.download_queue().expect("queue").current.is_none()
        });
        // A busy runner can hold this thread between starting the run and cancelling it, long
        // enough for the run to download a song or more. Those are done; the song it was on
        // when cancelled waits with the others, none failed.
        let q = a.download_queue().expect("queue");
        assert_eq!(
            (q.songs.len() + q.done as usize, q.failed),
            (songs.len(), 0),
            "{}",
            s.name
        );
        assert_eq!(
            block(a.run_downloads(true)),
            Ok(DownloadRun::Done),
            "{}",
            s.name
        );
        let q = a.download_queue().expect("queue");
        let n = songs.len() as u32;
        assert_eq!((q.songs.len(), q.done, q.failed), (0, n, 0), "{}", s.name);
        assert!(rec.0.lock().contains(&PlayerEvent::DownloadsChanged));
        assert_eq!(a.pinned().len(), songs.len());
        assert!(a.is_pinned(songs[0].id.clone()));
        let usage = a.cache_usage();
        assert_eq!(usage.pinned_files as usize, songs.len(), "{usage:?}");
        assert!(usage.pinned_bytes > 0);

        // A new app instance with a server that cannot be reached: pinned songs still play.
        a.disconnect();
        drop(a);
        let b = app(&dir, 20.0);
        let rec = Arc::new(Recorder::default());
        b.set_listener(Some(rec.clone()));
        let unreachable = ServerProfile {
            url: s.url.clone(),
            ..good.clone()
        };
        let status = b.connect_offline(unreachable).expect("offline");
        assert!(!status.online);
        let pinned = b.pinned();
        assert_eq!(pinned.len(), songs.len(), "{}", s.name);
        b.play(pinned, 0).expect("play");
        rec.wait("queue end", Duration::from_secs(60), |ev| {
            ev.contains(&PlayerEvent::QueueEnded)
        });
        b.unpin(vec![songs[0].id.clone()]).expect("unpin");
        assert_eq!(b.pinned().len(), songs.len() - 1);
    }
}

#[test]
fn transcoded_downloads_are_complete() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let a = app(&dir, 20.0);
        // A bit rate no other test asks for, so that the server transcodes while it sends.
        let mut st = a.settings();
        st.playback.format = "opus".into();
        st.offline.download_bit_rate = Some(72);
        a.set_settings(st);
        block(a.connect(profile(&s.url, token_auth("admin".into(), "admin".into()))))
            .expect("connect");
        let albums = block(a.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let mut songs = Vec::new();
        for album in &albums {
            songs.extend(block(a.album(album.id.clone())).expect("album").songs);
        }
        a.queue_downloads(songs.clone()).expect("queue");
        assert_eq!(
            block(a.run_downloads(true)),
            Ok(DownloadRun::Done),
            "{}",
            s.name
        );
        let q = a.download_queue().expect("queue");
        let n = songs.len() as u32;
        assert_eq!((q.done, q.failed), (n, 0), "{}", s.name);
        assert_eq!(a.cache_usage().pinned_files, n as u64, "{}", s.name);
    }
}

#[test]
fn converted_songs_stream_whole_and_seek() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let a = app(&dir, 2.0);
        let rec = Arc::new(Recorder::default());
        a.set_listener(Some(rec.clone()));
        block(a.connect(profile(&s.url, token_auth("admin".into(), "admin".into()))))
            .expect("connect");
        // A bit rate no other test asks for, so that the server converts while it sends: the
        // stream comes without its length, which Ogg needs to seek.
        let mut st = a.settings();
        st.playback.max_bit_rate = 88;
        st.playback.format = "opus".into();
        st.offline.cache_mb = 10;
        a.set_settings(st);
        let albums = block(a.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let formats = albums
            .iter()
            .find(|x| x.name == library::FORMATS_ALBUM)
            .expect("formats album");
        let songs = block(a.album(formats.id.clone())).expect("album").songs;
        a.play(songs[..2].to_vec(), 0).expect("play");
        rec.wait("playing", Duration::from_secs(20), |_| {
            a.state()
                .is_some_and(|st| st.state == PlayState::Playing && st.position > 0.2)
        });
        a.command(PlayerCommand::Seek { seconds: 3.0 })
            .expect("seek");
        rec.wait("seeked", Duration::from_secs(20), |_| {
            a.state().is_some_and(|st| {
                st.state == PlayState::Playing && st.index == Some(0) && st.position >= 3.0
            })
        });
        rec.wait("queue end", Duration::from_secs(30), |ev| {
            ev.contains(&PlayerEvent::QueueEnded)
        });
        let errors: Vec<_> = rec
            .0
            .lock()
            .iter()
            .filter(|e| matches!(e, PlayerEvent::Error { .. }))
            .cloned()
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", s.name);
        // Both songs go into the cache, as they came. The last one is stored just after the
        // player read its end, so it may still be on its way when the queue ends.
        until(&format!("{}: both songs cached", s.name), || {
            a.cache_usage().cached_files == 2
        });
    }
}

#[test]
fn podcasts_jukebox_and_settings() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let a = app(&dir, 20.0);
        block(a.connect(profile(&s.url, token_auth("admin".into(), "admin".into()))))
            .expect("connect");
        // gonic has podcasts (none in the test library), Navidrome answers 501.
        match block(a.podcasts(true)) {
            Ok(c) => assert!(c.is_empty(), "{}: {c:?}", s.name),
            Err(FfiError::NotSupported { reason }) => {
                assert!(!reason.contains("t="), "login data in {reason}")
            }
            Err(e) => panic!("{}: {e:?}", s.name),
        }
        // Jukebox needs an audio device on the server: an error is fine, a crash is not.
        let _ = block(a.jukebox(JukeboxCommand::Get));

        // On mobile data the mobile bit rate streams.
        a.set_metered(true);
        let mut st = a.settings();
        st.playback.max_bit_rate = 0;
        st.playback.mobile_bit_rate = Some(128);
        st.playback.format = "mp3".into();
        st.playback.replay_gain = ReplayGainSetting::Track;
        st.offline.cache_mb = 10;
        a.set_settings(st.clone());
        assert_eq!(a.settings(), st);

        let genres = block(a.genres()).expect("genres");
        if let Some(g) = genres.first() {
            block(a.songs_by_genre(g.name.clone(), 10, 0)).expect("genre songs");
        }
        let random = block(a.random_songs(3, None)).expect("random");
        assert_eq!(random.len(), 3, "{}", s.name);
        let lyrics = block(a.lyrics(random[0].clone()));
        assert!(lyrics.is_ok(), "{}: {lyrics:?}", s.name);
    }
}

#[test]
fn equalizer_settings() {
    let dir = tempfile::tempdir().expect("tmp");
    let a = app(&dir, 1.0);
    assert_eq!(equalizer_bands().len(), 10);
    assert_eq!(equalizer_max_gain_db(), 12.0);
    assert_eq!(a.equalizer(), None);
    let eq = EqualizerSettings {
        preamp_db: -2.0,
        gains_db: vec![6.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 30.0],
    };
    // Works before a connection: the next session starts with it.
    a.set_equalizer(Some(eq.clone()));
    assert_eq!(a.equalizer(), Some(eq.clone()));
    assert_eq!(equalizer_headroom_db(eq), -14.0, "16 kHz clamped to +12 dB");
    a.set_equalizer(None);
    assert_eq!(a.equalizer(), None);
}

#[test]
fn speed_crossfade_and_resume_settings() {
    let dir = tempfile::tempdir().expect("tmp");
    let a = app(&dir, 1.0);
    assert_eq!(a.speed(), 1.0);
    a.set_speed(1.75);
    assert_eq!(a.speed(), 1.75);
    a.set_speed(9.0);
    assert_eq!(a.speed(), 3.0, "clamped");
    assert_eq!(
        a.pause_after_current(true),
        Err(FfiError::NotConnected),
        "needs a session"
    );
    let mut st = a.settings();
    assert_eq!(
        (st.playback.crossfade_secs, st.playback.resume_after_minutes),
        (0.0, 15)
    );
    st.playback.crossfade_secs = 4.0;
    st.playback.resume_after_minutes = 0;
    // Out of range: brought into it.
    st.playback.speed_music = 9.0;
    a.set_settings(st);
    drop(a);
    let b = app(&dir, 1.0);
    let p = b.settings().playback;
    assert_eq!((p.crossfade_secs, p.resume_after_minutes), (4.0, 0));
    assert_eq!(p.speed_music, 3.0);
    assert_eq!(b.resume_position("x".into()), None);
}

#[derive(Default)]
struct TvRecorder(Mutex<Vec<TvEvent>>);

impl TvListener for TvRecorder {
    fn on_tv_event(&self, event: TvEvent) {
        self.0.lock().push(event);
    }
}

#[derive(Default)]
struct RemoteRecorder(Mutex<Vec<RemoteEvent>>);

impl RemoteListener for RemoteRecorder {
    fn on_remote_event(&self, event: RemoteEvent) {
        self.0.lock().push(event);
    }
}

impl RemoteRecorder {
    fn wait(&self, what: &str, f: impl Fn(&[RemoteEvent]) -> bool) {
        until(what, || f(&self.0.lock()));
    }
}

/// Wait until `f` holds; CI runners are slow.
fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

/// A TV receiving phones and a phone paired with it, both in this process.
fn tv_and_phone(
    dir: &tempfile::TempDir,
) -> (Arc<Infrasonic>, Arc<TvRecorder>, Arc<Infrasonic>, u16) {
    let tv = Infrasonic::with_null_output(
        dir.path().join("tv/data").to_string_lossy().into(),
        dir.path().join("tv/cache").to_string_lossy().into(),
        1.0,
    )
    .expect("tv");
    let events = Arc::new(TvRecorder::default());
    let port = block(tv.clone().tv_start("Living room".into(), 0, events.clone())).expect("start");
    let phone = app(dir, 1.0);
    let code = tv.tv_open_pairing().expect("code");
    // Until the app says the phone may talk to TVs where it is, nothing reaches the TV: its
    // pairing stays open for the same code.
    let refused =
        block(phone.remote_pair("127.0.0.1".into(), port, code.clone(), "Pixel".into(), None));
    assert!(
        matches!(&refused, Err(TvError::Invalid { reason }) if reason.contains("network")),
        "{refused:?}"
    );
    assert!(tv.tv_phones().is_empty());
    phone.remote_set_network_allowed(true);
    let paired = block(phone.remote_pair("127.0.0.1".into(), port, code, "Pixel".into(), None))
        .expect("pair");
    assert_eq!(paired.name, "Living room");
    assert_eq!(Some(paired.id), tv.tv_id());
    (tv, events, phone, port)
}

#[test]
fn pairing_with_the_tv() {
    let dir = tempfile::tempdir().expect("tmp");
    let (tv, events, phone, port) = tv_and_phone(&dir);
    assert_eq!(tv.tv_phones().len(), 1);
    assert_eq!(tv.tv_phones()[0].name, "Pixel");
    assert!(events.0.lock().contains(&TvEvent::PhonesChanged));
    assert_eq!(phone.remote_tvs().len(), 1);
    // The phone keeps the TV's token to itself: the app never sees it.
    let tvs = std::fs::read_to_string(dir.path().join("data/remote/tvs.json")).expect("tvs");
    assert!(tvs.contains("token"));

    // Pairing is closed again, and a wrong code is said as such.
    let e = block(phone.remote_pair(
        "127.0.0.1".into(),
        port,
        "123456".into(),
        "Pixel".into(),
        None,
    ))
    .expect_err("closed");
    assert_eq!(
        e,
        TvError::Refused {
            refusal: TvRefusal::PairingClosed
        }
    );
    let code = tv.tv_open_pairing().expect("code");
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let e = block(phone.remote_pair("127.0.0.1".into(), port, wrong.into(), "Pixel".into(), None))
        .expect_err("wrong");
    assert_eq!(
        e,
        TvError::Refused {
            refusal: TvRefusal::WrongCode
        }
    );

    // Without a server the TV still has a state for the phone, and says what it lacks.
    let id = phone.remote_tvs()[0].id.clone();
    let rec = Arc::new(RemoteRecorder::default());
    let remote = block(phone.remote_connect(id.clone(), "127.0.0.1".into(), port, rec.clone()))
        .expect("connect");
    assert_eq!(remote.tv_name(), "Living room");
    assert_eq!(remote.server(), None);
    assert!(remote.queue().is_empty());
    remote.command(PlayerCommand::Play).expect("send");
    rec.wait("a problem", |ev| {
        ev.iter()
            .any(|e| matches!(e, RemoteEvent::Problem { message } if message.contains("server")))
    });
    let plain = ServerProfile {
        id: "p".into(),
        name: "home".into(),
        url: "https://music.example".into(),
        auth: ServerAuth::Plain {
            username: "me".into(),
            password: "secret".into(),
        },
        allow_self_signed: false,
        pinned_certificate: None,
    };
    assert!(matches!(
        remote.use_server(plain),
        Err(TvError::Invalid { .. })
    ));

    // The phone puts the visualizer on the TV's screen; the app shows it.
    remote.show_visualizer(true).expect("send");
    until("the visualizer asked for", || {
        events
            .0
            .lock()
            .contains(&TvEvent::ShowVisualizer { on: true })
    });

    // The TV says who is connected.
    until("connected", || tv.tv_phones()[0].connected);

    // A forgotten phone is dropped and turned away.
    tv.tv_forget_phone(tv.tv_phones()[0].id.clone())
        .expect("forget");
    rec.wait("the end", |ev| {
        ev.iter().any(|e| matches!(e, RemoteEvent::Closed { .. }))
    });
    assert!(!remote.is_connected());
    let e = block(phone.remote_connect(id.clone(), "127.0.0.1".into(), port, rec.clone()))
        .expect_err("forgotten");
    assert_eq!(
        e,
        TvError::Refused {
            refusal: TvRefusal::UnknownPhone
        }
    );
    phone.remote_forget_tv(id).expect("forget the TV");
    assert!(phone.remote_tvs().is_empty());
    tv.tv_stop();
    assert_eq!(tv.tv_id(), None);
}

#[test]
fn the_tv_shows_a_pairing_link() {
    let dir = tempfile::tempdir().expect("tmp");
    let tv = Infrasonic::with_null_output(
        dir.path().join("tv/data").to_string_lossy().into(),
        dir.path().join("tv/cache").to_string_lossy().into(),
        1.0,
    )
    .expect("tv");
    let port = block(
        tv.clone()
            .tv_start("TV".into(), 0, Arc::new(TvRecorder::default())),
    )
    .expect("start");
    let code = tv.tv_open_pairing().expect("code");
    let link = tv
        .tv_pairing_link("127.0.0.1".into(), code.clone())
        .expect("link");
    let read = remote_parse_link(link.clone()).expect("a link");
    assert_eq!((read.port, read.code.clone()), (port, code));
    assert_eq!(Some(read.id.clone()), tv.tv_id());
    assert_eq!(remote_parse_link("https://example.com".into()), None);
    // Links lead only into a home network.
    assert!(
        tv.tv_pairing_link("203.0.113.7".into(), "000000".into())
            .is_err()
    );
    assert_eq!(
        remote_parse_link(link.replace("a=127.0.0.1", "a=203.0.113.7")),
        None
    );
    let qr = qr_code(link).expect("a QR code");
    assert_eq!(qr.modules.len(), (qr.size * qr.size) as usize);
    assert!(qr.modules.iter().any(|m| *m) && qr.modules.iter().any(|m| !*m));

    // The phone pairs from the link and with that TV only.
    let phone = app(&dir, 1.0);
    phone.remote_set_network_allowed(true);
    let paired = block(phone.remote_pair(
        read.address,
        read.port,
        read.code,
        "Pixel".into(),
        Some(read.id.clone()),
    ))
    .expect("pair");
    assert_eq!(paired.id, read.id);
}

#[test]
fn the_phone_plays_on_the_tv() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let (tv, events, phone, port) = tv_and_phone(&dir);
        let p = profile(&s.url, token_auth("admin".into(), "admin".into()));
        block(tv.connect(p.clone())).expect("tv connects");
        block(phone.connect(p.clone())).expect("phone connects");
        let albums = block(phone.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let sine = albums
            .iter()
            .find(|x| x.name == library::SINE_ALBUM)
            .expect("sine album");
        let songs = block(phone.album(sine.id.clone())).expect("album").songs;
        let mut ids: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();

        let id = phone.remote_tvs()[0].id.clone();
        let rec = Arc::new(RemoteRecorder::default());
        let remote = block(phone.remote_connect(id.clone(), "127.0.0.1".into(), port, rec.clone()))
            .expect("connect");
        assert_eq!(remote.server().as_deref(), Some("test"), "{}", s.name);

        // Song ids go over, the TV loads the songs from its server; one it cannot find is
        // left out and the phone hears about it.
        ids.insert(1, "no-such-song".into());
        remote.play(ids.clone(), 2).expect("play");
        until("the TV plays", || {
            tv.state().is_some_and(|st| {
                st.state == PlayState::Playing
                    && st.current.is_some_and(|c| c.song.id == songs[1].id)
            })
        });
        assert_eq!(tv.queue().len(), songs.len(), "{}", s.name);
        // The TV's app comes to the front for it.
        assert!(events.0.lock().contains(&TvEvent::PhonePlays), "{}", s.name);
        rec.wait("the missing song", |ev| {
            ev.iter().any(
                |e| matches!(e, RemoteEvent::Problem { message } if message.starts_with("1 of")),
            )
        });
        // The phone shows what the TV plays.
        until("the phone's mirror", || {
            remote
                .state()
                .current
                .is_some_and(|c| c.song.id == songs[1].id)
                && remote.queue().len() == songs.len()
        });
        assert_eq!(remote.queue()[0].song.title, songs[0].title);

        remote.command(PlayerCommand::Pause).expect("pause");
        until("paused", || {
            tv.state().is_some_and(|st| st.state == PlayState::Paused)
                && remote.state().state == PlayState::Paused
        });
        remote
            .command(PlayerCommand::SetVolume { volume: 30 })
            .expect("volume");
        rec.wait("the volume", |ev| {
            ev.contains(&RemoteEvent::Player {
                event: PlayerEvent::VolumeChanged { volume: 30 },
            })
        });
        remote.enqueue(vec![songs[0].id.clone()]).expect("enqueue");
        until("a longer queue", || {
            tv.queue().len() == songs.len() + 1 && remote.queue().len() == songs.len() + 1
        });

        // The TV is the one truth: what changed while the phone was away is there when it
        // comes back.
        remote.disconnect();
        tv.command(PlayerCommand::PlayIndex { index: 0 })
            .expect("play on the TV");
        until("the TV's own change", || {
            tv.state().is_some_and(|st| st.index == Some(0))
        });
        let remote = block(phone.remote_connect(id.clone(), "127.0.0.1".into(), port, rec.clone()))
            .expect("again");
        assert_eq!(remote.state().index, Some(0), "{}", s.name);
        assert_eq!(remote.state().volume, 30, "{}", s.name);
        assert_eq!(remote.queue().len(), songs.len() + 1, "{}", s.name);

        // The phone hands over its own queue: the TV takes it at the same song and second.
        let own: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
        remote.hand_over(own, 1, 1.0, false).expect("hand over");
        until("the handed queue", || {
            tv.queue().len() == songs.len()
                && tv.state().is_some_and(|st| {
                    st.index == Some(1)
                        && st.state != PlayState::Playing
                        && (st.position - 1.0).abs() < 0.5
                })
        });

        // The phone hands over its server without the password.
        remote.use_server(p.clone()).expect("use server");
        until("the server on the TV", || {
            events
                .0
                .lock()
                .iter()
                .any(|e| matches!(e, TvEvent::Server { .. }))
        });
        let handed = events
            .0
            .lock()
            .iter()
            .find_map(|e| match e {
                TvEvent::Server { profile, .. } => Some(profile.clone()),
                _ => None,
            })
            .expect("server");
        assert_eq!((handed.url, handed.auth), (p.url.clone(), p.auth.clone()));

        // The TV's session ends: the phone sees it.
        tv.disconnect();
        until("no server on the phone", || remote.server().is_none());
    }
}

#[test]
fn the_tv_plays_through_the_phones_relay() {
    for s in servers() {
        let dir = tempfile::tempdir().expect("tmp");
        let (tv, events, phone, port) = tv_and_phone(&dir);
        let p = profile(&s.url, token_auth("admin".into(), "admin".into()));
        block(phone.connect(p.clone())).expect("phone connects");
        block(phone.clone().relay_start(0)).expect("relay");
        assert!(phone.relay_running());
        // Switched on, but nothing listens before a TV of the phone's is reached.
        assert_eq!(phone.relay_port(), None);

        let id = phone.remote_tvs()[0].id.clone();
        let rec = Arc::new(RemoteRecorder::default());
        let remote = block(phone.remote_connect(id.clone(), "127.0.0.1".into(), port, rec.clone()))
            .expect("connect");
        phone
            .clone()
            .remote_use_relay(remote.clone())
            .expect("hand over the relay");
        let relay_port = phone.relay_port().expect("open for the TV");
        // Only on the phone's address of the TV's connection, not on every interface.
        assert!(std::net::TcpStream::connect(("127.0.0.2", relay_port)).is_err());
        until("the relay on the TV", || {
            events
                .0
                .lock()
                .iter()
                .any(|e| matches!(e, TvEvent::Server { .. }))
        });
        let handed = events
            .0
            .lock()
            .iter()
            .find_map(|e| match e {
                TvEvent::Server { profile, .. } => Some(profile.clone()),
                _ => None,
            })
            .expect("server");
        // The TV gets the phone and a token of the relay, never the server's credentials.
        assert_eq!(handed.url, format!("https://127.0.0.1:{relay_port}"));
        assert!(
            matches!(handed.auth, ServerAuth::ApiKey { .. }),
            "{}",
            s.name
        );
        assert!(handed.allow_self_signed && handed.pinned_certificate.is_some());

        // The TV plays from the server behind the phone.
        block(tv.connect(handed.clone())).expect("the TV connects to the relay");
        let albums = block(tv.album_list(AlbumListKind::ByName, 50, 0)).expect("albums");
        let sine = albums
            .iter()
            .find(|x| x.name == library::SINE_ALBUM)
            .expect("sine album");
        let songs = block(tv.album(sine.id.clone())).expect("album").songs;
        remote
            .play(songs.iter().map(|s| s.id.clone()).collect(), 0)
            .expect("play");
        until("the TV plays through the relay", || {
            tv.state().is_some_and(|st| {
                st.state == PlayState::Playing
                    && st.current.is_some_and(|c| c.song.id == songs[0].id)
                    && st.position > 0.5
            })
        });

        // In another network the relay closes until a TV is reached there; the TV that plays
        // gets it again with the next connection.
        phone.relay_close();
        assert!(phone.relay_running() && phone.relay_port().is_none());
        assert!(
            block(tv.album_list(AlbumListKind::ByName, 50, 0)).is_err(),
            "{}",
            s.name
        );
        phone
            .clone()
            .remote_use_relay(remote.clone())
            .expect("hand over the relay again");
        until("the TV gets the relay again", || {
            events
                .0
                .lock()
                .iter()
                .filter(|e| matches!(e, TvEvent::Server { .. }))
                .count()
                >= 2
        });
        let again = events
            .0
            .lock()
            .iter()
            .rev()
            .find_map(|e| match e {
                TvEvent::Server { profile, .. } => Some(profile.clone()),
                _ => None,
            })
            .expect("server");
        block(tv.connect(again)).expect("the TV connects to the relay again");
        block(tv.album_list(AlbumListKind::ByName, 50, 0)).expect("albums again");

        // Forgetting the TV on the phone shuts it out of the relay.
        remote.disconnect();
        phone.remote_forget_tv(id).expect("forget");
        assert!(
            block(tv.album_list(AlbumListKind::ByName, 50, 0)).is_err(),
            "{}",
            s.name
        );
        phone.relay_stop();
        assert!(!phone.relay_running());
        tv.disconnect();
    }
}

/// No server anywhere: the TV plays the phone's local music through the phone's relay.
#[test]
fn the_tv_plays_the_phones_local_music() {
    let dir = tempfile::tempdir().expect("tmp");
    let (tv, _events, phone, port) = tv_and_phone(&dir);
    let music = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local");
    let entries = infrasonic_library::walk(&music.join("Collection"), "Collection")
        .into_iter()
        .map(|e| LocalEntry {
            root: e.root,
            path: e.path,
            location: e.location,
            size: e.size,
            modified: e.modified,
        })
        .collect();
    block(phone.local_scan(vec!["Collection".into()], entries)).expect("scan");
    let waves = block(phone.local_albums(LocalOrder::Name))
        .into_iter()
        .find(|a| a.name == "Waves")
        .expect("Waves");
    let songs = block(phone.album(waves.id.clone())).expect("album").songs;
    let lyrics = block(phone.local_songs(LocalOrder::Name))
        .into_iter()
        .find(|s| s.title == "Loud")
        .expect("the song with lyrics");
    tv.connect_local().expect("the TV plays its own music only");

    block(phone.clone().relay_start(0)).expect("relay");
    let id = phone.remote_tvs()[0].id.clone();
    let rec = Arc::new(RemoteRecorder::default());
    let remote =
        block(phone.remote_connect(id, "127.0.0.1".into(), port, rec.clone())).expect("connect");
    phone
        .clone()
        .remote_use_library(remote.clone())
        .expect("hand over the library");
    let mut ids: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
    ids.push(lyrics.id.clone());
    remote.play(ids, 0).expect("play");
    until("the TV plays the phone's song", || {
        tv.state().is_some_and(|st| {
            st.state == PlayState::Playing
                && st.current.is_some_and(|c| c.song.title == songs[0].title)
        })
    });

    // On the TV the songs name the phone: their covers and lyrics come from there too.
    let queue = tv.queue();
    let phone_id = tv.tv_phones()[0].id.clone();
    assert_eq!(queue[0].song.id, format!("{}@{phone_id}", songs[0].id));
    let cover = queue[0].song.cover_art.clone().expect("cover");
    let picture = block(tv.cover_art(cover, None)).expect("the phone's cover");
    assert_eq!(&picture[..2], [0xFF, 0xD8], "the JPEG beside the album");
    let words = block(tv.lyrics(queue[3].song.clone()))
        .expect("lyrics")
        .expect("the .lrc beside the song");
    assert!(words.synced, "{words:?}");
    // Handed back, the phone knows its songs again.
    let back = block(phone.song(queue[0].song.id.clone())).expect("the phone's own song");
    assert_eq!(back.title, songs[0].title);
    until("the whole queue played", || {
        tv.state().is_some_and(|st| st.index == Some(3))
    });
    assert!(
        !rec.0
            .lock()
            .iter()
            .any(|e| matches!(e, RemoteEvent::Problem { .. })),
        "{:?}",
        rec.0.lock()
    );
    phone.relay_stop();
}
