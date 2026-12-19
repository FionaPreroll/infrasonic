// SPDX-License-Identifier: GPL-3.0-only
//! The page: Leptos components, client-side routing on the URL hash (works on GitHub Pages
//! without server rewrites), the player bar, keyboard shortcuts, Media Session, scrobbling
//! and the server queue sync.

mod icons;
mod nav;
mod pages;
pub mod player;
mod report;
mod settings;
mod stale;
mod vis;
mod widgets;

use infrasonic_core::diagnostics::Line;
use infrasonic_core::scrobble::{ScrobbleAction, ScrobbleTracker};
use infrasonic_core::settings::{Group, Theme};
use infrasonic_engine::{Command, PlayState, Snapshot};
use infrasonic_subsonic::{Client, ServerInfo, StarTarget};
use leptos::prelude::*;
use tracing::Level;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use crate::i18n::{t, tf};
use crate::store::{Profile, Profiles, Settings};
use player::{BackendKind, PlaybackSettings, Player};

/// Where the page is (`#/album/123` and so on).
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Login,
    Albums(String),
    Genre(String),
    Years(i32, i32),
    Album(String),
    Artists,
    Artist(String),
    /// All songs, or only the favourites.
    Songs(bool),
    Genres,
    Playlists,
    Playlist(String),
    Search(String),
    Queue,
    Radio,
    Shares,
    /// Settings, at a group (the first without).
    Settings(Option<Group>),
    Lyrics,
    Visualizer,
    Presets,
    /// The player as a page of its own (below 1024 px; wider, the queue).
    Now,
    /// The sections that do not fit into the bottom bar of a narrow window.
    More,
}

fn decode(s: &str) -> String {
    js_sys::decode_uri_component(s)
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| s.to_string())
}

fn encode(s: &str) -> String {
    js_sys::encode_uri_component(s).into()
}

impl Route {
    pub fn parse(hash: &str) -> Self {
        let h = hash.trim_start_matches('#').trim_start_matches('/');
        let (head, rest) = h.split_once('/').unwrap_or((h, ""));
        let rest = decode(rest);
        match head {
            "albums" if !rest.is_empty() => Self::Albums(rest),
            "genre" => Self::Genre(rest),
            "years" => {
                let (a, b) = rest.split_once('-').unwrap_or((&rest, &rest));
                match (a.parse(), b.parse()) {
                    (Ok(a), Ok(b)) => Self::Years(a, b),
                    _ => Self::Albums("newest".into()),
                }
            }
            "album" => Self::Album(rest),
            "artists" => Self::Artists,
            "songs" => Self::Songs(rest == "favorites"),
            "genres" => Self::Genres,
            "artist" => Self::Artist(rest),
            "playlists" => Self::Playlists,
            "playlist" => Self::Playlist(rest),
            "search" => Self::Search(rest),
            "queue" => Self::Queue,
            "favorites" => Self::Albums("starred".into()),
            "radio" => Self::Radio,
            "shares" => Self::Shares,
            "settings" => Self::Settings(settings::group_of(&rest)),
            "lyrics" => Self::Lyrics,
            "visualizer" => Self::Visualizer,
            "presets" => Self::Presets,
            "now" => Self::Now,
            "more" => Self::More,
            "login" => Self::Login,
            _ => Self::Albums("newest".into()),
        }
    }

    pub fn hash(&self) -> String {
        match self {
            Self::Login => "#/login".into(),
            Self::Albums(l) => format!("#/albums/{}", encode(l)),
            Self::Genre(g) => format!("#/genre/{}", encode(g)),
            Self::Years(a, b) => format!("#/years/{a}-{b}"),
            Self::Album(id) => format!("#/album/{}", encode(id)),
            Self::Artists => "#/artists".into(),
            Self::Songs(false) => "#/songs".into(),
            Self::Songs(true) => "#/songs/favorites".into(),
            Self::Genres => "#/genres".into(),
            Self::Artist(id) => format!("#/artist/{}", encode(id)),
            Self::Playlists => "#/playlists".into(),
            Self::Playlist(id) => format!("#/playlist/{}", encode(id)),
            Self::Search(q) => format!("#/search/{}", encode(q)),
            Self::Queue => "#/queue".into(),
            Self::Radio => "#/radio".into(),
            Self::Shares => "#/shares".into(),
            Self::Settings(None) => "#/settings".into(),
            Self::Settings(Some(g)) => format!("#/settings/{}", settings::slug(*g)),
            Self::Lyrics => "#/lyrics".into(),
            Self::Visualizer => "#/visualizer".into(),
            Self::Presets => "#/presets".into(),
            Self::Now => "#/now".into(),
            Self::More => "#/more".into(),
        }
    }
}

/// Everything the components share; cheap to copy.
#[derive(Debug, Clone, Copy)]
pub struct App {
    pub client: RwSignal<Option<Client>, LocalStorage>,
    pub info: RwSignal<Option<ServerInfo>>,
    pub profiles: RwSignal<Profiles>,
    pub settings: RwSignal<Settings>,
    pub route: RwSignal<Route>,
    /// The last list the user was on, where the way back from an album or artist leads.
    pub list: RwSignal<Route>,
    pub player: Player,
    /// Status line: text and whether it is an error.
    pub toast: RwSignal<Option<(String, bool)>>,
    /// Songs waiting for the "add to playlist" dialog.
    pub picker: RwSignal<Option<Vec<String>>>,
    pub help: RwSignal<bool>,
    /// Bumped after changes on the server so that lists load again.
    pub version: RwSignal<u32>,
    /// How far the page is scrolled, as its last scroll event said.
    pub scroll: RwSignal<f64>,
    pub vis: vis::Vis,
}

pub fn app() -> App {
    expect_context::<App>()
}

/// The element the pages scroll in.
pub fn main_element() -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id("main")
}

pub fn scroll_main_to(top: f64) {
    if let Some(m) = main_element() {
        m.set_scroll_top(top as i32);
    }
}

impl App {
    /// The client of the current server. Pages render only while logged in.
    pub fn client(&self) -> Option<Client> {
        self.client.get_untracked()
    }

    pub fn go(&self, r: Route) {
        if let Some(w) = web_sys::window() {
            let _ = w.location().set_hash(&r.hash());
        }
        self.route.set(r);
    }

    pub fn info(&self, text: impl Into<String>) {
        self.toast.set(Some((text.into(), false)));
    }

    pub fn error(&self, text: impl Into<String>) {
        self.toast.set(Some((text.into(), true)));
    }

    pub fn reload(&self) {
        self.version.update(|v| *v += 1);
    }

    /// Run a server call; report errors, then `ok` with the result.
    pub fn call<T: 'static, F>(&self, fut: F, ok: impl FnOnce(T) + 'static)
    where
        F: std::future::Future<Output = infrasonic_subsonic::Result<T>> + 'static,
    {
        let me = *self;
        wasm_bindgen_futures::spawn_local(async move {
            match fut.await {
                Ok(v) => ok(v),
                Err(e) => me.error(e.to_string()),
            }
        });
    }

    pub fn star(&self, target: StarTarget, star: bool, done: impl FnOnce() + 'static) {
        let Some(c) = self.client() else {
            return;
        };
        let me = *self;
        self.call(
            async move {
                if star {
                    c.star(&target).await
                } else {
                    c.unstar(&target).await
                }
            },
            move |()| {
                me.info(if star {
                    t("status.starred")
                } else {
                    t("status.unstarred")
                });
                done();
            },
        );
    }

    /// Connect with `p`; on success it becomes the current profile.
    pub fn login(&self, p: Profile) {
        let client = match Client::builder(&p.url, p.auth())
            .client_name("infrasonic-web")
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                self.error(e.to_string());
                return;
            }
        };
        let me = *self;
        wasm_bindgen_futures::spawn_local(async move {
            match client.connect().await {
                Ok(info) => {
                    me.profiles.update(|ps| {
                        ps.activate(p);
                        ps.save();
                    });
                    me.player.set_client(Some(client.clone()));
                    me.client.set(Some(client.clone()));
                    me.info.set(Some(info));
                    me.toast.set(None);
                    if me.route.get_untracked() == Route::Login {
                        me.go(Route::Albums(nav::list_slug(nav::first_list(me)).into()));
                    }
                    if me.settings.with_untracked(|s| s.shared.playback.sync_queue) {
                        restore_queue(me, client).await;
                    }
                }
                Err(e) => {
                    me.error(tf("error.connect", &[("e", &e)]));
                    if me.route.get_untracked() != Route::Login {
                        me.go(Route::Login);
                    }
                }
            }
        });
    }

    pub fn logout(&self) {
        self.player.send(Command::Clear);
        self.client.set(None);
        self.player.set_client(None);
        self.info.set(None);
        self.go(Route::Login);
    }
}

/// Load the queue saved on the server, without starting playback.
async fn restore_queue(app: App, client: Client) {
    if !app.player.queue.with_untracked(|q| q.is_empty()) {
        return;
    }
    if let Ok(Some(pq)) = client.get_play_queue().await
        && !pq.entry.is_empty()
    {
        let start = pq
            .current
            .as_ref()
            .and_then(|c| pq.entry.iter().position(|e| &e.id == c))
            .unwrap_or(0);
        let pos = pq.position.unwrap_or(0) as f64 / 1000.0;
        app.player.play_tracks(&pq.entry, start, pos, false);
        app.info(tf("status.restored", &[("n", &pq.entry.len())]));
    }
}

pub fn playback_settings(s: &Settings) -> PlaybackSettings {
    let p = &s.shared.playback;
    PlaybackSettings {
        max_bit_rate: p.max_bit_rate,
        format: (!p.format.is_empty()).then(|| p.format.clone()),
        replay_gain: p.replay_gain_config(),
        crossfade_secs: p.crossfade_secs,
        speed: p.speed_music,
        equalizer: s.equalizer_on.then_some(s.equalizer),
    }
}

fn backend_kind(s: &Settings) -> BackendKind {
    match s.backend.as_str() {
        "engine" => BackendKind::Engine,
        "element" => BackendKind::Element,
        _ => BackendKind::auto(),
    }
}

fn browser_languages() -> Vec<String> {
    web_sys::window()
        .map(|w| {
            w.navigator()
                .languages()
                .iter()
                .filter_map(|v| v.as_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Apply `theme` to the document (`tokens.css`).
pub fn apply_theme(theme: Theme) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let name = match theme {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Black => "black",
            Theme::System => "auto",
        };
        let _ = el.set_attribute("data-theme", name);
    }
}

/// Entry point of the page program.
pub fn start() {
    console_error_panic_hook::set_once();
    report::start();
    let settings = Settings::load();
    let appearance = &settings.shared.appearance;
    crate::i18n::set_language(appearance.language.code(), &browser_languages());
    apply_theme(appearance.theme);
    if let Some(d) = web_sys::window().and_then(|w| w.document())
        && let Some(el) = d.document_element()
    {
        let _ = el.set_attribute("lang", if crate::i18n::is_german() { "de" } else { "en" });
    }
    register_service_worker();
    leptos::mount::mount_to_body(Root);
}

fn register_service_worker() {
    let Some(w) = web_sys::window() else {
        return;
    };
    // Not on localhost during development, where a stale cache gets in the way.
    let host = w.location().hostname().unwrap_or_default();
    if host == "127.0.0.1" || host == "localhost" {
        return;
    }
    // Service workers need a secure context (HTTPS or localhost); over plain HTTP in a home
    // network `navigator.serviceWorker` does not exist and the player runs without one.
    let nav = w.navigator();
    if !w.is_secure_context()
        || !js_sys::Reflect::has(&nav, &"serviceWorker".into()).unwrap_or(false)
    {
        return;
    }
    let _ = nav.service_worker().register("sw.js");
}

#[component]
fn Root() -> impl IntoView {
    let settings = Settings::load();
    let player = Player::new(backend_kind(&settings), playback_settings(&settings));
    player
        .snapshot
        .update(|s| s.volume = settings.shared.playback.volume);
    let hash = web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .unwrap_or_default();
    let toast = RwSignal::new(None);
    let app = App {
        client: RwSignal::new_local(None),
        info: RwSignal::new(None),
        profiles: RwSignal::new(Profiles::load()),
        settings: RwSignal::new(settings),
        route: RwSignal::new(Route::parse(&hash)),
        list: RwSignal::new(Route::Albums("newest".into())),
        player,
        toast,
        picker: RwSignal::new(None),
        help: RwSignal::new(false),
        version: RwSignal::new(0),
        scroll: RwSignal::new(0.0),
        vis: vis::Vis::new(toast),
    };
    provide_context(app);
    app.vis.set(|p| p.in_cover = p.starts_in_cover());
    app.vis.follow(app);

    // Back and forward buttons.
    let on_hash = Closure::<dyn FnMut()>::new(move || {
        let h = web_sys::window()
            .and_then(|w| w.location().hash().ok())
            .unwrap_or_default();
        let r = Route::parse(&h);
        if app.route.get_untracked() != r {
            app.route.set(r);
        }
    });
    if let Some(w) = web_sys::window() {
        w.set_onhashchange(Some(on_hash.as_ref().unchecked_ref()));
    }
    on_hash.forget();

    // Log in with the saved profile, or a server preset by the deployment.
    match app.profiles.get_untracked().current().cloned() {
        Some(p) => app.login(p),
        None => app.route.set(Route::Login),
    }

    Effect::new(move |_| {
        let r = app.route.get();
        if nav::list_title(&r).is_some() {
            app.list.set(r);
        }
    });

    // What the settings change takes effect at once.
    Effect::new(move |_| {
        let s = app.settings.get();
        app.player.apply(playback_settings(&s));
        app.player.preferred.set(backend_kind(&s));
        apply_theme(s.shared.appearance.theme);
    });

    keyboard(app);
    media_session(app);
    scrobbling(app);
    queue_sync(app);

    // Messages from the player go to the status line.
    Effect::new(move |_| {
        if let Some(m) = app.player.message.get() {
            app.error(m);
        }
    });
    // Toasts go away after a while; problems go into the error report.
    Effect::new(move |_| {
        if let Some((text, error)) = app.toast.get() {
            if error {
                report::push(Line::now(Level::WARN, "infrasonic_web", text));
            }
            let cb = Closure::once_into_js(move || app.toast.set(None));
            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.unchecked_ref(),
                    6000,
                );
            }
        }
    });

    let logged_in = move || app.client.with(|c| c.is_some());
    view! {
        <Show
            when=logged_in
            fallback=move || view! { <pages::Login/> }
        >
            <div class="layout" class:sheet-open=move || app.route.with(|r| *r == Route::Now)>
                <nav::TopBar/>
                <nav::Sidebar/>
                <main id="main" on:scroll=move |ev| {
                    if let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                        app.scroll.set(f64::from(el.scroll_top()));
                    }
                }>
                    {move || {
                        // a new page starts at the top; a list shown again goes back to where it was
                        scroll_main_to(0.0);
                        pages::page(app.route.get())
                    }}
                </main>
                <widgets::PlayerBar/>
                <nav::BottomBar/>
            </div>
            <widgets::PlaylistPicker/>
            <widgets::Help/>
        </Show>
        <widgets::Toast/>
    }
}

fn keyboard(app: App) {
    let handler =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            // Not while typing in a field.
            if let Some(t) = e.target()
                && let Ok(el) = t.dyn_into::<web_sys::HtmlElement>()
            {
                let tag = el.tag_name();
                if matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
                    if e.key() == "Escape" {
                        let _ = el.blur();
                    }
                    return;
                }
            }
            if e.ctrl_key() || e.meta_key() || e.alt_key() {
                return;
            }
            let p = app.player;
            let snap = p.snapshot.get_untracked();
            let handled = match (e.key().as_str(), e.shift_key()) {
                (" ", _) => {
                    p.send(Command::TogglePause);
                    true
                }
                ("ArrowRight", false) => {
                    p.send(Command::SeekBy(10.0));
                    true
                }
                ("ArrowLeft", false) => {
                    p.send(Command::SeekBy(-10.0));
                    true
                }
                ("ArrowRight", true) => {
                    p.send(Command::Next);
                    true
                }
                ("ArrowLeft", true) => {
                    p.send(Command::Previous);
                    true
                }
                ("=" | "+", _) => {
                    p.send(Command::SetVolume(snap.volume.saturating_add(5).min(100)));
                    true
                }
                ("-", _) => {
                    p.send(Command::SetVolume(snap.volume.saturating_sub(5)));
                    true
                }
                ("l" | "L", _) => {
                    widgets::toggle_star_current(app);
                    true
                }
                ("r", _) => {
                    p.send(Command::SetRepeat(snap.repeat.cycle()));
                    true
                }
                ("q", _) => {
                    app.go(Route::Queue);
                    true
                }
                ("y", _) => {
                    app.go(Route::Lyrics);
                    true
                }
                (k, _) if vis::key(app, k) => true,
                ("/", _) => {
                    widgets::focus_search();
                    true
                }
                ("?", _) => {
                    app.help.update(|h| *h = !*h);
                    true
                }
                ("Escape", _) => {
                    app.help.set(false);
                    app.picker.set(None);
                    app.vis.sheet.set(false);
                    true
                }
                _ => false,
            };
            if handled {
                e.prevent_default();
            }
        });
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
    }
    handler.forget();
}

/// Lock screen, media keys and the notification show the playing song. Uses the API
/// through reflection, since web-sys only binds it behind an unstable flag.
fn media_session(app: App) {
    use js_sys::{Function, Reflect};
    let Some(ms) = web_sys::window()
        .and_then(|w| Reflect::get(&w.navigator(), &"mediaSession".into()).ok())
        .filter(|v| v.is_object())
    else {
        return;
    };
    let p = app.player;
    type Handler = Box<dyn Fn(JsValue)>;
    let actions: [(&str, Handler); 7] = [
        ("play", Box::new(move |_| p.send(Command::Play))),
        ("pause", Box::new(move |_| p.send(Command::Pause))),
        ("nexttrack", Box::new(move |_| p.send(Command::Next))),
        (
            "previoustrack",
            Box::new(move |_| p.send(Command::Previous)),
        ),
        (
            "seekforward",
            Box::new(move |_| p.send(Command::SeekBy(10.0))),
        ),
        (
            "seekbackward",
            Box::new(move |_| p.send(Command::SeekBy(-10.0))),
        ),
        (
            "seekto",
            Box::new(move |d: JsValue| {
                if let Some(t) = Reflect::get(&d, &"seekTime".into())
                    .ok()
                    .and_then(|v| v.as_f64())
                {
                    p.send(Command::Seek(t));
                }
            }),
        ),
    ];
    if let Ok(set) =
        Reflect::get(&ms, &"setActionHandler".into()).and_then(|f| f.dyn_into::<Function>())
    {
        for (a, f) in actions {
            let cb = Closure::<dyn Fn(JsValue)>::new(f);
            // Browsers throw for actions they do not know.
            let _ = set.call2(&ms, &a.into(), cb.as_ref());
            cb.forget();
        }
    }
    let ms = StoredValue::new_local(ms);
    Effect::new(move |prev: Option<Option<String>>| {
        let snap = p.snapshot.get();
        let id = snap.current.as_ref().map(|c| c.track.id.clone());
        ms.with_value(|ms| {
            if prev.as_ref() != Some(&id) {
                update_metadata(app, ms, &snap);
            }
            let state = match snap.state {
                PlayState::Playing | PlayState::Buffering => "playing",
                PlayState::Paused => "paused",
                PlayState::Stopped => "none",
            };
            let _ = Reflect::set(ms, &"playbackState".into(), &state.into());
        });
        id
    });
}

fn update_metadata(app: App, ms: &JsValue, snap: &Snapshot) {
    use js_sys::{Array, Object, Reflect};
    let Some(cur) = &snap.current else {
        let _ = Reflect::set(ms, &"metadata".into(), &JsValue::NULL);
        set_title(None);
        return;
    };
    let t = &cur.track;
    let init = Object::new();
    let _ = Reflect::set(&init, &"title".into(), &crate::plain(&t.title).into());
    let _ = Reflect::set(&init, &"artist".into(), &crate::plain(&t.artist).into());
    let _ = Reflect::set(&init, &"album".into(), &crate::plain(&t.album).into());
    if let (Some(c), Some(art)) = (app.client(), &t.cover_art) {
        let img = Object::new();
        let _ = Reflect::set(
            &img,
            &"src".into(),
            &c.cover_art_url(art, Some(512)).to_string().into(),
        );
        let _ = Reflect::set(&img, &"sizes".into(), &"512x512".into());
        let _ = Reflect::set(&init, &"artwork".into(), &Array::of1(&img));
    }
    if let Some(ctor) = web_sys::window()
        .and_then(|w| Reflect::get(&w, &"MediaMetadata".into()).ok())
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        && let Ok(md) = Reflect::construct(&ctor, &Array::of1(&init))
    {
        let _ = Reflect::set(ms, &"metadata".into(), &md);
    }
    set_title(Some(&format!("{} · {}", t.title, t.artist)));
}

fn set_title(song: Option<&str>) {
    if let Some(d) = web_sys::window().and_then(|w| w.document()) {
        d.set_title(&match song {
            Some(s) => format!("{} · infrasonic", crate::plain(s)),
            None => "infrasonic".into(),
        });
    }
}

/// "Now playing" when a song starts to play, and a scrobble once it was listened to long enough,
/// by the rules of the other players (`infrasonic_core::scrobble`).
fn scrobbling(app: App) {
    let tracker = StoredValue::new(ScrobbleTracker::new());
    // The entry the tracker follows.
    let following = StoredValue::new(None::<u64>);
    Effect::new(move |_| {
        let snap = app.player.snapshot.get();
        if !app.settings.with_untracked(|s| s.shared.playback.scrobble) {
            return;
        }
        let Some(cur) = snap.current else {
            return;
        };
        if cur.track.id.starts_with("radio:") {
            return;
        }
        let Some(c) = app.client() else {
            return;
        };
        let mut actions = Vec::new();
        if snap.state == PlayState::Playing && following.get_value() != Some(cur.uid) {
            following.set_value(Some(cur.uid));
            let duration = snap.duration.or(cur.track.duration);
            let now = js_sys::Date::now() as u64;
            actions.extend(
                tracker
                    .try_update_value(|t| t.track_changed(Some(&cur.track.id), duration, now))
                    .flatten(),
            );
        }
        if following.get_value() == Some(cur.uid) {
            actions.extend(
                tracker
                    .try_update_value(|t| t.position(snap.position))
                    .flatten(),
            );
        }
        for action in actions {
            let c = c.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let _ = match action {
                    ScrobbleAction::NowPlaying { id } => c.scrobble(&id, false, None).await,
                    ScrobbleAction::Submit { id, time_ms } => {
                        c.scrobble(&id, true, Some(time_ms)).await
                    }
                };
            });
        }
    });
}

/// Save the queue on the server when it or the song changes (at most every 10 s), and
/// when the page goes away.
fn queue_sync(app: App) {
    let last = StoredValue::new(0.0f64);
    let save = move || {
        if !app
            .settings
            .with_untracked(|s| s.shared.playback.sync_queue)
        {
            return;
        }
        let Some(c) = app.client() else {
            return;
        };
        let ids: Vec<String> = app.player.queue.with_untracked(|q| {
            q.iter()
                .filter(|e| !e.track.id.starts_with("radio:"))
                .map(|e| e.track.id.clone())
                .collect()
        });
        if ids.is_empty() {
            return;
        }
        let snap = app.player.snapshot.get_untracked();
        let current = snap.current.map(|c| c.track.id);
        let pos = (snap.position * 1000.0) as u64;
        wasm_bindgen_futures::spawn_local(async move {
            let _ = c.save_play_queue(&ids, current.as_deref(), Some(pos)).await;
        });
    };
    Effect::new(move |_| {
        let _ = app.player.queue.with(|q| q.len());
        let _ = app
            .player
            .snapshot
            .with(|s| s.current.as_ref().map(|c| c.uid));
        let now = js_sys::Date::now();
        if now - last.get_value() > 10_000.0 {
            last.set_value(now);
            save();
        }
    });
    let on_hide = Closure::<dyn FnMut()>::new(save);
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback("pagehide", on_hide.as_ref().unchecked_ref());
    }
    on_hide.forget();
}
