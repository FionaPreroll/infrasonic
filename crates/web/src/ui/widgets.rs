// SPDX-License-Identifier: GPL-3.0-only
//! Parts shared by the pages: player bar, song lists, album cards, menus, dialogs.

use std::time::Duration;

use infrasonic_core::settings::Group;
use infrasonic_engine::{Command, PlayState, RepeatMode};
use infrasonic_subsonic::{Album, Artist, Child, Client, PlaylistUpdate, StarTarget};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::icons::{Icon, icon};
use super::{App, Route, app};
use crate::i18n::{t, tf};

/// `3:07`, `1:02:03`.
pub fn fmt_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".into();
    }
    let s = secs as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Total length of songs, `1 h 12 min` style.
pub fn fmt_total(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs / 60) % 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

/// "1 song", "12 songs".
pub fn songs_n(n: usize) -> String {
    if n == 1 {
        t("album.songs_one")
    } else {
        tf("album.songs_n", &[("n", &n)])
    }
}

pub fn cover_url(art: Option<&str>, size: u32) -> Option<String> {
    let art = art?;
    app()
        .client()
        .map(|c: Client| c.cover_art_url(art, Some(size)).to_string())
}

/// A cover image, or a neutral tile when there is none.
pub fn cover(art: Option<String>, size: u32, class: &'static str) -> AnyView {
    match cover_url(art.as_deref(), size) {
        Some(src) => view! { <img class=class src=src loading="lazy" alt=""/> }.into_any(),
        None => {
            view! { <div class=format!("{class} nocover")>{icon(Icon::Music)}</div> }.into_any()
        }
    }
}

/// Load something from the server when the page opens and after [`App::reload`].
pub fn load<T, Fut>(f: impl Fn(Client) -> Fut + 'static) -> RwSignal<Option<T>>
where
    T: Send + Sync + 'static,
    Fut: std::future::Future<Output = infrasonic_subsonic::Result<T>> + 'static,
{
    let app = app();
    let data = RwSignal::new(None);
    Effect::new(move |_| {
        app.version.track();
        let Some(c) = app.client() else {
            return;
        };
        let fut = f(c);
        wasm_bindgen_futures::spawn_local(async move {
            match fut.await {
                Ok(v) => {
                    let _ = data.try_set(Some(v));
                }
                Err(e) => app.error(e.to_string()),
            }
        });
    });
    data
}

pub fn loading() -> AnyView {
    view! { <p class="muted">{t("common.loading")}</p> }.into_any()
}

pub fn focus_search() {
    // The window's width decides which field shows: the sidebar's, the top bar's or none (the
    // rail), then the search page's.
    if !focus_visible(&["search", "search-top", "search-page"]) {
        app().go(Route::Search(String::new()));
        set_timeout(
            || {
                focus_visible(&["search-page"]);
            },
            Duration::ZERO,
        );
    }
}

/// Focus the first of these elements that shows.
fn focus_visible(ids: &[&str]) -> bool {
    let Some(d) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    ids.iter()
        .filter_map(|id| d.get_element_by_id(id))
        .filter_map(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        .find(|e| e.offset_parent().is_some())
        .is_some_and(|e| e.focus().is_ok())
}

/// Copy text to the clipboard; show it either way, since the browser may refuse.
pub fn copy_text(app: App, text: String) {
    let Some(w) = web_sys::window() else { return };
    // The clipboard API needs a secure context; over plain HTTP just show the link.
    let nav = w.navigator();
    if !w.is_secure_context() || !js_sys::Reflect::has(&nav, &"clipboard".into()).unwrap_or(false) {
        app.info(tf("status.link", &[("url", &text)]));
        return;
    }
    let promise = nav.clipboard().write_text(&text);
    wasm_bindgen_futures::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => app.info(tf("status.copied", &[("url", &text)])),
            Err(_) => app.info(tf("status.link", &[("url", &text)])),
        }
    });
}

/// Star or unstar the playing song (key `l`).
pub fn toggle_star_current(app: App) {
    let Some(cur) = app.player.snapshot.get_untracked().current else {
        return;
    };
    if cur.track.id.starts_with("radio:") {
        return;
    }
    let mut track = cur.track.clone();
    track.starred = !track.starred;
    let star = track.starred;
    let p = app.player;
    app.star(StarTarget::id(track.id.clone()), star, move || {
        p.send(Command::UpdateTrack(track));
    });
}

// --- layout ----------------------------------------------------------------------------

#[component]
pub fn PlayerBar() -> impl IntoView {
    let app = app();
    let p = app.player;
    let snap = p.snapshot;
    let current = move || snap.with(|s| s.current.clone());
    let playing =
        move || snap.with(|s| matches!(s.state, PlayState::Playing | PlayState::Buffering));
    let duration = move || {
        snap.with(|s| {
            s.duration
                .or(s.current.as_ref().and_then(|c| c.track.duration))
                .unwrap_or(0.0)
        })
    };
    // While the user drags the slider, it shows the drag position.
    let dragging = RwSignal::new(None::<f64>);
    let position = move || dragging.get().unwrap_or_else(|| snap.with(|s| s.position));
    let info = move || {
        current().map(|c| {
            let tr = c.track;
            let album = tr.album_id.clone();
            let album2 = tr.album_id.clone();
            let artist = tr.artist_id.clone();
            let radio = tr.id.starts_with("radio:");
            view! {
                {super::vis::bar_cover(tr.cover_art.clone())}
                <div class="now">
                    <a
                        class="title"
                        on:click=move |_| {
                            if let Some(a) = album.clone() {
                                app.go(Route::Album(a));
                            }
                        }
                    >
                        {tr.title.clone()}
                    </a>
                    <span class="sub">
                        <a
                            class="artist"
                            on:click=move |_| {
                                if let Some(a) = artist.clone() {
                                    app.go(Route::Artist(a));
                                }
                            }
                        >
                            {tr.artist.clone()}
                        </a>
                        {(!tr.album.is_empty()).then(|| view! {
                            " · "
                            <a on:click=move |_| {
                                if let Some(a) = album2.clone() {
                                    app.go(Route::Album(a));
                                }
                            }>{tr.album.clone()}</a>
                        })}
                    </span>
                </div>
                <Show when=move || !radio>
                    <button
                        class="icon-btn star"
                        class:on=move || snap.with(|s| s.current.as_ref().is_some_and(|c| c.track.starred))
                        title=t("action.star")
                        aria-label=t("action.star")
                        on:click=move |_| toggle_star_current(app)
                    >
                        {icon(Icon::Heart)}
                    </button>
                </Show>
            }
        })
    };
    let set_volume = move |v: u8| {
        p.send(Command::SetVolume(v));
        app.settings.update(|s| {
            s.shared.playback.volume = v;
            s.save();
        });
    };
    // The volume to go back to after unmuting.
    let unmuted = RwSignal::new(80u8);
    let repeat_icon = move || match snap.with(|s| s.repeat) {
        RepeatMode::Off | RepeatMode::All => icon(Icon::Repeat),
        RepeatMode::One => icon(Icon::RepeatOne),
    };
    let sheet = move || app.route.with(|r| *r == Route::Now);
    view! {
        <footer class="player" class:sheet=sheet>
            // Below 1024 px the bar is a small player that opens the whole one (UX-responsive).
            <button class="open-player" aria-label=t("action.open_player") on:click=move |_| app.go(Route::Now)></button>
            <div class="sheet-top">
                <button
                    class="icon-btn"
                    title=t("action.close_player")
                    aria-label=t("action.close_player")
                    on:click=move |_| super::vis::back(app)
                >
                    {icon(Icon::ChevronDown)}
                </button>
            </div>
            <div class="line" aria-hidden="true">
                <span style:width=move || format!("{:.2}%", position() / duration().max(1.0) * 100.0)></span>
            </div>
            <div class="track">{info}</div>
            <div class="controls">
                <div class="buttons">
                    <button class="icon-btn" title=t("action.shuffle") aria-label=t("action.shuffle") on:click=move |_| p.send(Command::Shuffle)>
                        {icon(Icon::Shuffle)}
                    </button>
                    <button class="icon-btn" title=t("action.previous") aria-label=t("action.previous") on:click=move |_| p.send(Command::Previous)>
                        {icon(Icon::Previous)}
                    </button>
                    <button
                        class="icon-btn play"
                        id="play"
                        title=t("action.play_pause")
                        aria-label=t("action.play_pause")
                        on:click=move |_| p.send(Command::TogglePause)
                    >
                        {move || icon(if playing() { Icon::Pause } else { Icon::Play })}
                    </button>
                    <button class="icon-btn" title=t("action.next") aria-label=t("action.next") on:click=move |_| p.send(Command::Next)>
                        {icon(Icon::Next)}
                    </button>
                    <button
                        class="icon-btn"
                        class:on=move || snap.with(|s| s.repeat != RepeatMode::Off)
                        title=move || t(match snap.with(|s| s.repeat) {
                            RepeatMode::Off => "repeat.off",
                            RepeatMode::All => "repeat.all",
                            RepeatMode::One => "repeat.one",
                        })
                        on:click=move |_| p.send(Command::SetRepeat(snap.with_untracked(|s| s.repeat).cycle()))
                    >
                        {repeat_icon}
                    </button>
                </div>
                <div class="seek">
                    <span class="time" id="position">{move || fmt_time(position())}</span>
                    <input
                        type="range"
                        min="0"
                        step="0.5"
                        aria-label=t("action.seek")
                        style:--fill=move || format!("{:.2}%", position() / duration().max(1.0) * 100.0)
                        prop:max=move || duration().max(1.0)
                        prop:value=position
                        on:input=move |ev| {
                            if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                dragging.set(Some(v));
                            }
                        }
                        on:change=move |ev| {
                            if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                p.send(Command::Seek(v));
                            }
                            dragging.set(None);
                        }
                    />
                    <span class="time">{move || fmt_time(duration())}</span>
                </div>
            </div>
            <div class="extra">
                {super::vis::bar_button()}
                <button
                    class="icon-btn"
                    class:on=move || app.route.with(|r| *r == Route::Lyrics)
                    title=t("nav.lyrics")
                    aria-label=t("nav.lyrics")
                    on:click=move |_| app.go(Route::Lyrics)
                >
                    {icon(Icon::Lyrics)}
                </button>
                <button
                    class="icon-btn queue"
                    class:on=move || app.route.with(|r| *r == Route::Queue)
                    title=t("nav.queue")
                    aria-label=t("nav.queue")
                    on:click=move |_| app.go(Route::Queue)
                >
                    {icon(Icon::Queue)}
                </button>
                <button
                    class="icon-btn"
                    title=t("settings.equalizer")
                    aria-label=t("settings.equalizer")
                    on:click=move |_| {
                        app.go(Route::Settings(Some(Group::Playback)));
                        // once the page is there
                        set_timeout(
                            || {
                                if let Some(el) = document().get_element_by_id("equalizer") {
                                    el.scroll_into_view();
                                }
                            },
                            Duration::ZERO,
                        );
                    }
                >
                    {icon(Icon::Equalizer)}
                </button>
                <div class="vol" on:wheel=move |ev: web_sys::WheelEvent| {
                    // Scrolling up is louder; one notch is 5 %.
                    let dy = ev.delta_y();
                    if dy == 0.0 {
                        return;
                    }
                    ev.prevent_default();
                    let v = snap.with_untracked(|s| s.volume);
                    set_volume(if dy < 0.0 { v.saturating_add(5).min(100) } else { v.saturating_sub(5) });
                }>
                    <button
                        class="icon-btn"
                        title=move || t(if snap.with(|s| s.volume) == 0 { "action.unmute" } else { "action.mute" })
                        aria-label=move || t(if snap.with(|s| s.volume) == 0 { "action.unmute" } else { "action.mute" })
                        on:click=move |_| {
                            let v = snap.with_untracked(|s| s.volume);
                            if v == 0 {
                                set_volume(unmuted.get_untracked().max(5));
                            } else {
                                unmuted.set(v);
                                set_volume(0);
                            }
                        }
                    >
                        {move || icon(if snap.with(|s| s.volume) == 0 { Icon::Muted } else { Icon::Volume })}
                    </button>
                    <input
                        type="range"
                        class="volume"
                        min="0"
                        max="100"
                        aria-label=t("settings.volume")
                        style:--fill=move || format!("{}%", snap.with(|s| s.volume))
                        title=move || format!("{} {} %", t("settings.volume"), snap.with(|s| s.volume))
                        prop:value=move || snap.with(|s| s.volume)
                        on:input=move |ev| {
                            if let Ok(v) = event_target_value(&ev).parse::<u8>() {
                                set_volume(v);
                            }
                        }
                    />
                </div>
            </div>
        </footer>
    }
}

#[component]
pub fn Toast() -> impl IntoView {
    let app = app();
    move || {
        app.toast.get().map(|(text, err)| {
            view! {
                <div class="toast" class:error=err role="status" on:click=move |_| app.toast.set(None)>
                    {text}
                </div>
            }
        })
    }
}

#[component]
pub fn Help() -> impl IntoView {
    let app = app();
    let rows = [
        ("Space", "help.play_pause"),
        ("← →", "help.seek"),
        ("Shift + ← →", "help.skip"),
        ("= / -", "help.volume"),
        ("l", "help.star"),
        ("r", "help.repeat"),
        ("q", "help.queue"),
        ("y", "help.lyrics"),
        ("v", "help.visualizer"),
        (", .", "help.presets"),
        ("h", "help.hold"),
        ("f", "help.full"),
        ("/", "help.search"),
        ("?", "help.help"),
        ("Esc", "help.close"),
    ];
    view! {
        <Show when=move || app.help.get()>
            <div class="modal" on:click=move |_| app.help.set(false)>
                <div class="dialog" on:click=|ev| ev.stop_propagation()>
                    <h2>{t("help.title")}</h2>
                    <table class="keys">
                        {rows
                            .iter()
                            .map(|(k, d)| view! { <tr><td><kbd>{*k}</kbd></td><td>{t(d)}</td></tr> })
                            .collect_view()}
                    </table>
                    <button on:click=move |_| app.help.set(false)>{t("common.close")}</button>
                </div>
            </div>
        </Show>
    }
}

/// "Add to playlist": pick one or create a new one.
#[component]
pub fn PlaylistPicker() -> impl IntoView {
    let app = app();
    let lists = RwSignal::new(None::<Vec<infrasonic_subsonic::Playlist>>);
    let name = RwSignal::new(String::new());
    Effect::new(move |_| {
        if app.picker.with(|p| p.is_some())
            && let Some(c) = app.client()
        {
            app.call(async move { c.get_playlists().await }, move |l| {
                lists.set(Some(l))
            });
        }
    });
    let add = move |id: String| {
        let Some(songs) = app.picker.get_untracked() else {
            return;
        };
        let Some(c) = app.client() else {
            return;
        };
        let n = songs.len();
        app.call(
            async move {
                c.update_playlist(
                    &id,
                    &PlaylistUpdate {
                        add_song_ids: songs,
                        ..PlaylistUpdate::default()
                    },
                )
                .await
            },
            move |()| {
                app.picker.set(None);
                app.info(tf("status.added_to_playlist", &[("n", &n)]));
                app.reload();
            },
        );
    };
    let create = move || {
        let Some(songs) = app.picker.get_untracked() else {
            return;
        };
        let n = name.get_untracked();
        if n.trim().is_empty() {
            return;
        }
        let Some(c) = app.client() else {
            return;
        };
        app.call(
            async move { c.create_playlist(n.trim(), &songs).await },
            move |_| {
                app.picker.set(None);
                name.set(String::new());
                app.info(t("status.playlist_created"));
                app.reload();
            },
        );
    };
    view! {
        <Show when=move || app.picker.with(|p| p.is_some())>
            <div class="modal" on:click=move |_| app.picker.set(None)>
                <div class="dialog" on:click=|ev| ev.stop_propagation()>
                    <h2>{t("playlist.add_to")}</h2>
                    <ul class="pick">
                        {move || {
                            lists
                                .get()
                                .map(|l| {
                                    l.into_iter()
                                        .map(|pl| {
                                            let id = pl.id.clone();
                                            view! {
                                                <li>
                                                    <button class="link" on:click=move |_| add(id.clone())>
                                                        {pl.name.clone()}
                                                    </button>
                                                </li>
                                            }
                                        })
                                        .collect_view()
                                })
                        }}
                    </ul>
                    <form
                        class="row"
                        on:submit=move |ev| {
                            ev.prevent_default();
                            create();
                        }
                    >
                        <input
                            placeholder=t("playlist.new_name")
                            prop:value=move || name.get()
                            on:input=move |ev| name.set(event_target_value(&ev))
                        />
                        <button type="submit">{t("playlist.create")}</button>
                    </form>
                    <button class="secondary" on:click=move |_| app.picker.set(None)>
                        {t("common.cancel")}
                    </button>
                </div>
            </div>
        </Show>
    }
}

// --- songs, albums, artists ------------------------------------------------------------

/// Clickable stars 1–5; a click on the set rating clears it.
pub fn stars(id: String, rating: Option<u8>) -> impl IntoView {
    let app = app();
    let value = RwSignal::new(rating.unwrap_or(0));
    view! {
        <span class="stars" title=t("action.rate")>
            {(1..=5u8)
                .map(|n| {
                    let id = id.clone();
                    view! {
                        <button
                            class="star-btn"
                            class:on={move || value.get() >= n}
                            on:click=move |ev| {
                                ev.stop_propagation();
                                let new = if value.get_untracked() == n { 0 } else { n };
                                let Some(c) = app.client() else { return };
                                let id = id.clone();
                                app.call(
                                    async move { c.set_rating(&id, new).await },
                                    move |()| value.set(new),
                                );
                            }
                        >
                            {icon(Icon::Star)}
                        </button>
                    }
                })
                .collect_view()}
        </span>
    }
}

/// A heart that stars and unstars.
pub fn star_button(target: StarTarget, starred: bool) -> impl IntoView {
    let app = app();
    let on = RwSignal::new(starred);
    view! {
        <button
            class="icon-btn star"
            class:on=move || on.get()
            title=t("action.star")
            aria-label=t("action.star")
            aria-pressed=move || on.get().to_string()
            on:click=move |ev| {
                ev.stop_propagation();
                let new = !on.get_untracked();
                app.star(target.clone(), new, move || on.set(new));
            }
        >
            {icon(Icon::Heart)}
        </button>
    }
}

/// The "more" button of a row or a page, and its menu, built when it opens. A click on an
/// entry or beside the menu closes it, as does Escape.
pub fn more_menu<V: IntoView + 'static>(
    items: impl Fn() -> V + Clone + Send + Sync + 'static,
) -> impl IntoView {
    let open = RwSignal::new(false);
    view! {
        // A double click in the menu or beside it is not one on the row around it.
        <span class="more-wrap" on:dblclick=|ev| ev.stop_propagation()>
            <button
                class="icon-btn more-btn"
                title=t("action.more")
                aria-label=t("action.more")
                aria-haspopup="menu"
                aria-expanded=move || open.get().to_string()
                on:click=move |ev| {
                    ev.stop_propagation();
                    open.update(|o| *o = !*o);
                }
            >
                {icon(Icon::More)}
            </button>
            {move || {
                let items = items.clone();
                open.get().then(move || view! {
                    <div class="scrim" on:click=move |ev| {
                        ev.stop_propagation();
                        open.set(false);
                    }></div>
                    <div
                        class="menu"
                        role="menu"
                        on:click=move |ev| {
                            ev.stop_propagation();
                            open.set(false);
                        }
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            if ev.key() == "Escape" {
                                open.set(false);
                            }
                        }
                    >
                        {items()}
                    </div>
                })
            }}
        </span>
    }
}

/// An entry of a [`more_menu`].
pub fn menu_item(ic: Icon, label: String, run: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button class="item" role="menuitem" on:click=move |_| run()>
            {icon(ic)}
            <span>{label}</span>
        </button>
    }
}

/// The rating as an entry of a menu; picking a star keeps the menu open.
pub fn rating_entry(id: String, rating: Option<u8>) -> impl IntoView {
    view! {
        <div class="item rating" role="none">
            <span>{t("action.rate")}</span>
            {stars(id, rating)}
        </div>
    }
}

/// How a song list looks and what it can do.
#[derive(Clone, Default)]
pub struct ListOpts {
    pub show_album: bool,
    pub show_track: bool,
    /// The album's artist: a song's artist shows only where it is someone else.
    pub album_artist: Option<String>,
    /// Column titles above the songs.
    pub header: bool,
    /// Called with (from, to) when a row is dragged elsewhere.
    pub on_move: Option<Callback<(usize, usize)>>,
    /// Offers to remove a song from the list.
    pub on_remove: Option<Callback<usize>>,
}

/// Whether a double click on a song row hit the row itself, not one of its links or buttons,
/// which have their own action.
pub fn on_row(ev: &web_sys::MouseEvent) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|e| matches!(e.closest("a, button"), Ok(None)))
}

/// Keeps a double click on a row from selecting text.
pub fn no_select(ev: web_sys::MouseEvent) {
    if ev.detail() > 1 {
        ev.prevent_default();
    }
}

/// What a song's menu offers.
fn song_menu(
    s: &Child,
    opts: &ListOpts,
    i: usize,
) -> impl Fn() -> AnyView + Clone + Send + Sync + use<> {
    let app = app();
    let one = StoredValue::new(s.clone());
    let (album, artist) = (s.album_id.clone(), s.artist_id.clone());
    let id = s.id.clone();
    let on_remove = opts.on_remove;
    let to_album = (!opts.show_track).then_some(album).flatten();
    let rating = s.user_rating.filter(|r| *r > 0);
    move || {
        let (album, artist, id) = (to_album.clone(), artist.clone(), id.clone());
        let id2 = id.clone();
        view! {
            {menu_item(Icon::PlayNext, t("action.play_next"), move || one.with_value(|s| app.player.play_next(std::slice::from_ref(s))))}
            {menu_item(Icon::Enqueue, t("action.enqueue"), move || one.with_value(|s| app.player.enqueue(std::slice::from_ref(s))))}
            {menu_item(Icon::AddToPlaylist, t("playlist.add_to"), move || app.picker.set(Some(vec![id.clone()])))}
            {album.map(|a| menu_item(Icon::Albums, t("action.go_album"), move || app.go(Route::Album(a.clone()))))}
            {artist.map(|a| menu_item(Icon::Artists, t("action.go_artist"), move || app.go(Route::Artist(a.clone()))))}
            {on_remove.map(|cb| menu_item(Icon::Remove, t("action.remove"), move || cb.run(i)))}
            {rating_entry(id2, rating)}
        }
        .into_any()
    }
}

/// A list of songs: number, title, length, and on hover or focus the heart, "add to queue" and
/// the menu. Clicking a title or double clicking the row plays the list from there.
pub fn song_list(songs: Vec<Child>, opts: ListOpts) -> impl IntoView {
    let app = app();
    let songs = StoredValue::new(songs);
    let drag = StoredValue::new(None::<usize>);
    let over = RwSignal::new(None::<usize>);
    let playing_id = move || {
        app.player
            .snapshot
            .with(|s| s.current.as_ref().map(|c| c.track.id.clone()))
    };
    let header = opts.header.then(|| {
        view! {
            <thead>
                <tr>
                    <th class="num">"#"</th>
                    <th class="title">{t("songs.title")}</th>
                    <th class="actions"></th>
                    <th class="dur">{t("songs.length")}</th>
                </tr>
            </thead>
        }
    });
    let rows = songs.with_value(|list| {
        list.iter()
            .enumerate()
            .map(|(i, s)| {
                let s = s.clone();
                let id = s.id.clone();
                let current = Memo::new(move |_| playing_id().as_deref() == Some(id.as_str()));
                let album_id = s.album_id.clone();
                let movable = opts.on_move.is_some();
                let on_move = opts.on_move;
                let one = s.clone();
                let number = if opts.show_track {
                    s.track.map(|n| n.to_string()).unwrap_or_default()
                } else {
                    (i + 1).to_string()
                };
                let menu = song_menu(&s, &opts, i);
                let artist = s.artist_name().to_string();
                let other_artist = opts
                    .album_artist
                    .as_deref()
                    .is_none_or(|a| a != artist && !artist.is_empty());
                let sub = if opts.show_album {
                    Some(view! {
                        {artist.clone()} " · "
                        <a on:click=move |_| {
                            if let Some(a) = album_id.clone() {
                                app.go(Route::Album(a));
                            }
                        }>{s.album.clone().unwrap_or_default()}</a>
                    }
                    .into_any())
                } else {
                    other_artist.then(|| artist.clone().into_any())
                };
                view! {
                    <tr
                        class:current=current
                        class:over=move || over.get() == Some(i)
                        draggable=if movable { "true" } else { "false" }
                        on:dragstart=move |ev| {
                            drag.set_value(Some(i));
                            if let Some(dt) = ev.data_transfer() {
                                let _ = dt.set_data("text/plain", &i.to_string());
                                dt.set_effect_allowed("move");
                            }
                        }
                        on:dragover=move |ev| {
                            if movable {
                                ev.prevent_default();
                                over.set(Some(i));
                            }
                        }
                        on:dragleave=move |_| over.set(None)
                        on:mousedown=no_select
                        on:dblclick=move |ev| {
                            if on_row(&ev) {
                                songs.with_value(|l| app.player.play_songs(l, i));
                            }
                        }
                        on:drop=move |ev| {
                            ev.prevent_default();
                            over.set(None);
                            if let (Some(from), Some(cb)) = (drag.get_value(), on_move)
                                && from != i
                            {
                                cb.run((from, i));
                            }
                            drag.set_value(None);
                        }
                    >
                        <td class="num">
                            {move || if current.get() { icon(Icon::Playing).into_any() } else { number.clone().into_any() }}
                        </td>
                        <td class="title">
                            <a on:click=move |_| songs.with_value(|l| app.player.play_songs(l, i))>
                                {s.title.clone()}
                            </a>
                            {sub.map(|v| view! { <div class="sub">{v}</div> })}
                        </td>
                        <td class="actions">
                            {star_button(StarTarget::id(s.id.clone()), s.is_starred())}
                            <button
                                class="icon-btn"
                                title=t("action.enqueue")
                                aria-label=t("action.enqueue")
                                on:click=move |_| app.player.enqueue(std::slice::from_ref(&one))
                            >
                                {icon(Icon::Enqueue)}
                            </button>
                            {more_menu(menu)}
                        </td>
                        <td class="dur">{fmt_time(f64::from(s.duration.unwrap_or(0)))}</td>
                    </tr>
                }
            })
            .collect_view()
    });
    view! { <table class="songs calm">{header}<tbody>{rows}</tbody></table> }
}

pub fn album_card(a: &Album) -> impl IntoView + use<> {
    let app = app();
    let id = a.id.clone();
    let id2 = a.id.clone();
    let artist = a.artist_id.clone();
    let play = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        let Some(c) = app.client() else { return };
        let id = id2.clone();
        app.call(async move { c.get_album(&id).await }, move |al| {
            app.player.play_songs(&al.song, 0);
        });
    };
    view! {
        <div class="card">
            <div class="art" on:click=move |_| app.go(Route::Album(id.clone()))>
                {cover(a.cover_art.clone(), 300, "cover")}
                <button class="play-over" title=t("action.play") aria-label=t("action.play") on:click=play>
                    {icon(Icon::Play)}
                </button>
            </div>
            <a class="name" href=Route::Album(a.id.clone()).hash() title=a.display_name().to_string()>
                {a.display_name().to_string()}
            </a>
            <span class="sub">
                <a on:click=move |_| {
                    if let Some(a) = artist.clone() {
                        app.go(Route::Artist(a));
                    }
                }>{a.artist.clone().unwrap_or_default()}</a>
                {a.year.map(|y| format!(" · {y}"))}
            </span>
        </div>
    }
}

pub fn album_grid(albums: &[Album]) -> impl IntoView + use<> {
    view! { <div class="grid">{albums.iter().map(album_card).collect_view()}</div> }
}

pub fn artist_card(a: &Artist) -> impl IntoView + use<> {
    view! {
        <a class="card artist-card" href=Route::Artist(a.id.clone()).hash()>
            {cover(a.cover_art.clone(), 300, "cover round")}
            <span class="name">{a.name.clone()}</span>
            <span class="sub">
                {a.album_count.map(|n| tf("artist.albums_n", &[("n", &n)])).unwrap_or_default()}
            </span>
        </a>
    }
}

/// The buttons above a set of songs: Play (the page's main action), Shuffle, then `rest`
/// (a heart, the page's menu).
pub fn song_actions(songs: Vec<Child>, rest: impl IntoView) -> impl IntoView {
    let app = app();
    let songs = StoredValue::new(songs);
    view! {
        <div class="actions-row">
            <button class="primary" on:click=move |_| songs.with_value(|s| app.player.play_songs(s, 0))>
                {icon(Icon::Play)} {t("action.play")}
            </button>
            <button on:click=move |_| {
                songs.with_value(|s| app.player.play_songs(s, 0));
                app.player.send(Command::Shuffle);
            }>
                {icon(Icon::Shuffle)} {t("action.shuffle")}
            </button>
            {rest}
        </div>
    }
}

/// Menu entries for a set of songs: add them to the queue or a playlist.
pub fn songs_menu(songs: Vec<Child>) -> impl IntoView {
    let app = app();
    let songs = StoredValue::new(songs);
    view! {
        {menu_item(Icon::PlayNext, t("action.play_next"), move || songs.with_value(|s| app.player.play_next(s)))}
        {menu_item(Icon::Enqueue, t("action.enqueue"), move || songs.with_value(|s| app.player.enqueue(s)))}
        {menu_item(Icon::AddToPlaylist, t("playlist.add_to"), move || {
            songs.with_value(|s| app.picker.set(Some(s.iter().map(|c| c.id.clone()).collect())));
        })}
    }
}

/// Create a public link to `id` (album, playlist or song) and copy it.
pub fn share(app: App, id: String, description: String) {
    let Some(c) = app.client() else { return };
    app.call(
        async move { c.create_share(&[&id], Some(&description), None).await },
        move |s| {
            app.reload();
            copy_text(app, s.url);
        },
    );
}
