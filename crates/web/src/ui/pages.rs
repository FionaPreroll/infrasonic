// SPDX-License-Identifier: GPL-3.0-only
//! The pages behind the routes.

use infrasonic_core::lyrics::{self, Lyrics};
use infrasonic_engine::{Command, PlayState};
use infrasonic_subsonic::{Album, AlbumListType, Child, PlaylistUpdate, SearchOptions, StarTarget};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::icons::{Icon, icon};
use super::nav::{list_of, list_slug, list_title};
use super::widgets::{
    ListOpts, album_grid, artist_card, cover, fmt_time, fmt_total, load, loading, menu_item,
    more_menu, no_select, on_row, rating_entry, share, song_actions, song_list, songs_menu,
    songs_n, star_button,
};
use super::{App, Route, app, apply_theme, playback_settings, replay_gain};
use crate::i18n::{t, tf};
use crate::store::{Profile, Settings, web_link};

pub fn page(r: Route) -> AnyView {
    match r {
        Route::Login => view! { <Login/> }.into_any(),
        Route::Albums(list) => albums(list).into_any(),
        Route::Genre(g) => genre(g).into_any(),
        Route::Years(a, b) => years(a, b).into_any(),
        Route::Album(id) => album(id).into_any(),
        Route::Artists => artists().into_any(),
        Route::Artist(id) => artist(id).into_any(),
        Route::Songs(favorites) => songs(favorites).into_any(),
        Route::Genres => genres().into_any(),
        Route::Playlists => playlists().into_any(),
        Route::Playlist(id) => playlist(id).into_any(),
        Route::Search(q) => search(q).into_any(),
        Route::Queue => queue().into_any(),
        Route::Radio => radio().into_any(),
        Route::Shares => shares().into_any(),
        Route::Settings => settings().into_any(),
        Route::Lyrics => lyrics().into_any(),
        Route::Visualizer => super::vis::page().into_any(),
        Route::Presets => super::vis::browser().into_any(),
    }
}

/// A server URL preset by the deployment (`config.js`, see the Docker image).
fn preset(key: &str) -> Option<String> {
    let w = web_sys::window()?;
    let cfg = js_sys::Reflect::get(&w, &"INFRASONIC_CONFIG".into()).ok()?;
    js_sys::Reflect::get(&cfg, &key.into())
        .ok()?
        .as_string()
        .filter(|s| !s.is_empty())
}

fn text_input(sig: RwSignal<String>, kind: &'static str, id: &'static str) -> impl IntoView {
    view! {
        <input
            id=id
            type=kind
            prop:value=move || sig.get()
            on:input=move |ev| sig.set(event_target_value(&ev))
        />
    }
}

#[component]
pub fn Login() -> impl IntoView {
    let app = app();
    let fixed = preset("server");
    let url = RwSignal::new(
        fixed
            .clone()
            .or_else(|| {
                app.profiles
                    .with_untracked(|p| p.current().map(|c| c.url.clone()))
            })
            .unwrap_or_default(),
    );
    let user = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let api_key = RwSignal::new(String::new());
    let legacy = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let p = Profile::new(
            &url.get_untracked(),
            &user.get_untracked(),
            &password.get_untracked(),
            &api_key.get_untracked(),
            legacy.get_untracked(),
        );
        busy.set(true);
        app.player.send(Command::Clear);
        app.login(p);
        // `login` reports the result; allow a new try in any case.
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = busy.try_set(false);
        });
        if let Some(w) = web_sys::window() {
            let _ =
                w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 1500);
        }
    };
    let saved = move || {
        app.profiles
            .get()
            .list
            .into_iter()
            .map(|p| {
                let key = p.key();
                let label = format!("{} · {}", p.name, p.username);
                let p2 = p.clone();
                view! {
                    <li>
                        <button class="link" on:click=move |_| {
                            app.player.send(Command::Clear);
                            app.login(p2.clone());
                        }>{label}</button>
                        <button class="icon-btn" title=t("action.remove") on:click=move |_| {
                            app.profiles.update(|ps| {
                                ps.remove(&key);
                                ps.save();
                            });
                        }>{icon(Icon::Remove)}</button>
                    </li>
                }
            })
            .collect_view()
    };
    view! {
        <div class="login">
            <form class="dialog" on:submit=submit>
                <h1>"infrasonic"</h1>
                <p class="muted">{t("login.intro")}</p>
                <Show when={
                    let f = fixed.is_some();
                    move || !f
                }>
                    <label for="url">{t("login.server")}</label>
                    {text_input(url, "url", "url")}
                </Show>
                <label for="user">{t("login.username")}</label>
                {text_input(user, "text", "user")}
                <label for="password">{t("login.password")}</label>
                {text_input(password, "password", "password")}
                <details>
                    <summary>{t("login.more")}</summary>
                    <label for="apikey">{t("login.api_key")}</label>
                    {text_input(api_key, "password", "apikey")}
                    <p class="hint muted">{t("login.api_key_hint")}</p>
                    <label class="check">
                        <input
                            type="checkbox"
                            prop:checked=move || legacy.get()
                            on:change=move |ev| legacy.set(event_target_checked(&ev))
                        />
                        {t("login.legacy")}
                    </label>
                </details>
                <button type="submit" class="primary" id="login" disabled=move || busy.get()>
                    {t("login.connect")}
                </button>
                <p class="hint muted">{t("login.privacy")}</p>
                <Show when=move || app.profiles.with(|p| !p.list.is_empty())>
                    <h3>{t("login.saved")}</h3>
                    <ul class="pick">{saved}</ul>
                </Show>
            </form>
        </div>
    }
}

// --- albums ----------------------------------------------------------------------------

const PAGE: u32 = 60;

fn list_type(name: &str) -> AlbumListType {
    match name {
        "recent" => AlbumListType::Recent,
        "frequent" => AlbumListType::Frequent,
        "highest" => AlbumListType::Highest,
        "starred" => AlbumListType::Starred,
        "random" => AlbumListType::Random,
        "alphabeticalByName" => AlbumListType::AlphabeticalByName,
        "alphabeticalByArtist" => AlbumListType::AlphabeticalByArtist,
        _ => AlbumListType::Newest,
    }
}

/// Play random songs, of `genre` if given (LIB-random).
fn shuffle_all(genre: Option<String>) {
    let app = app();
    let Some(c) = app.client() else { return };
    let n = infrasonic_core::settings::Playback::default().random_songs;
    app.call(
        async move { c.get_random_songs(n, genre.as_deref()).await },
        move |songs: Vec<Child>| app.player.play_songs(&songs, 0),
    );
}

fn shuffle_all_button(genre: Option<String>) -> impl IntoView {
    view! {
        <button on:click=move |_| shuffle_all(genre.clone())>
            {icon(Icon::Shuffle)} {t("albums.shuffle_all")}
        </button>
    }
}

/// The decades the year filter offers, newest first.
fn decades() -> Vec<i32> {
    let now = js_sys::Date::new_0().get_full_year() as i32;
    (1950..=now).rev().filter(|y| y % 10 == 0).collect()
}

/// Title and filters above an album grid: genre, decade, for All the order, and Shuffle all.
/// `route` is the page it belongs to.
fn album_head(route: Route) -> impl IntoView {
    let app = app();
    let genres = load(|c| async move { c.get_genres().await });
    let title = list_title(&route).unwrap_or_default();
    let genre = match &route {
        Route::Genre(g) => Some(g.clone()),
        _ => None,
    };
    let decade = match route {
        Route::Years(a, _) => Some(a),
        _ => None,
    };
    let sort = match &route {
        Route::Albums(l) if l.starts_with("alphabetical") => Some(l.clone()),
        _ => None,
    };
    let first = move || Route::Albums(list_slug(super::nav::first_list(app)).into());
    let cur_genre = genre.clone();
    view! {
        <header class="page-head">
            <h1>{title}</h1>
            <div class="tools">
                <select aria-label=t("albums.genre") on:change=move |ev| {
                    let g = event_target_value(&ev);
                    app.go(if g.is_empty() { first() } else { Route::Genre(g) });
                }>
                    <option value="">{t("albums.genre_all")}</option>
                    {move || {
                        let cur = cur_genre.clone();
                        genres.get().map(|mut gs| {
                            gs.sort_by_key(|g| g.value.to_lowercase());
                            gs.into_iter()
                                .map(|g| {
                                    let sel = cur.as_deref() == Some(g.value.as_str());
                                    let label = tf("albums.genre_is", &[("g", &g.value)]);
                                    view! { <option value=g.value.clone() selected=sel>{label}</option> }
                                })
                                .collect_view()
                        })
                    }}
                </select>
                <select aria-label=t("albums.years") on:change=move |ev| {
                    match event_target_value(&ev).parse::<i32>() {
                        Ok(y) => app.go(Route::Years(y, y + 9)),
                        Err(_) => app.go(first()),
                    }
                }>
                    <option value="">{t("albums.years_all")}</option>
                    {decades().into_iter().map(|y| view! {
                        <option value=y.to_string() selected=decade == Some(y)>{tf("albums.decade", &[("y", &y)])}</option>
                    }).collect_view()}
                </select>
                {sort.map(|cur| view! {
                    <select aria-label=t("albums.order") on:change=move |ev| app.go(Route::Albums(event_target_value(&ev)))>
                        <option value="alphabeticalByName" selected=cur == "alphabeticalByName">{t("albums.by_name")}</option>
                        <option value="alphabeticalByArtist" selected=cur == "alphabeticalByArtist">{t("albums.by_artist")}</option>
                    </select>
                })}
                {shuffle_all_button(genre)}
            </div>
        </header>
    }
}

/// An album grid that loads pages of `PAGE` with a "more" button.
fn paged_albums<F, Fut>(fetch: F) -> impl IntoView
where
    F: Fn(infrasonic_subsonic::Client, u32) -> Fut + Copy + Send + Sync + 'static,
    Fut: std::future::Future<Output = infrasonic_subsonic::Result<Vec<Album>>> + 'static,
{
    let app = app();
    let albums = RwSignal::new(None::<Vec<Album>>);
    let more = RwSignal::new(false);
    let fetch_page = move |offset: u32| {
        let Some(c) = app.client() else { return };
        app.call(fetch(c, offset), move |page: Vec<Album>| {
            more.set(page.len() as u32 == PAGE);
            albums.update(|a| a.get_or_insert_with(Vec::new).extend(page));
        });
    };
    Effect::new(move |_| {
        app.version.track();
        albums.set(None);
        fetch_page(0);
    });
    view! {
        {move || match albums.get() {
            None => loading(),
            Some(a) if a.is_empty() => view! { <p class="empty">{t("common.empty")}</p> }.into_any(),
            Some(a) => album_grid(&a).into_any(),
        }}
        <Show when=move || more.get()>
            <button class="more" on:click=move |_| {
                let n = albums.with_untracked(|a| a.as_ref().map_or(0, Vec::len)) as u32;
                fetch_page(n);
            }>{t("common.more")}</button>
        </Show>
    }
}

fn albums(list: String) -> impl IntoView {
    let app = app();
    let list = if list_of(&list).is_some() {
        list
    } else {
        list_slug(super::nav::first_list(app)).to_string()
    };
    let ty = list_type(&list);
    view! {
        {album_head(Route::Albums(list))}
        {paged_albums(move |c, off| async move { c.get_album_list2(ty, PAGE, off).await })}
    }
}

fn genre(g: String) -> impl IntoView {
    let name = StoredValue::new(g.clone());
    view! {
        {album_head(Route::Genre(g))}
        {paged_albums(move |c, off| async move {
            c.get_albums_by_genre(&name.get_value(), PAGE, off).await
        })}
    }
}

fn years(a: i32, b: i32) -> impl IntoView {
    let ty = AlbumListType::ByYear { from: a, to: b };
    view! {
        {album_head(Route::Years(a, b))}
        {paged_albums(move |c, off| async move { c.get_album_list2(ty, PAGE, off).await })}
    }
}

/// Back to the list an album, artist or playlist was opened from.
fn back_link() -> impl IntoView {
    let app = app();
    let to = app.list.get_untracked();
    list_title(&to).map(|title| {
        view! {
            <a class="back" href=to.hash()>{icon(Icon::ChevronLeft)} {title}</a>
        }
    })
}

fn album(id: String) -> impl IntoView {
    let app = app();
    let data = load({
        let id = id.clone();
        move |c| {
            let id = id.clone();
            async move { c.get_album(&id).await }
        }
    });
    move || {
        let Some(a) = data.get() else {
            return loading();
        };
        let total: u64 = a
            .song
            .iter()
            .map(|s| u64::from(s.duration.unwrap_or(0)))
            .sum();
        let artist = a.artist_id.clone();
        let menu = {
            let (id, name) = (a.id.clone(), a.display_name().to_string());
            let (songs, artist) = (a.song.clone(), a.artist_id.clone());
            let rating = a.user_rating.filter(|r| *r > 0);
            move || {
                let (id, name, artist) = (id.clone(), name.clone(), artist.clone());
                view! {
                    {songs_menu(songs.clone())}
                    {menu_item(Icon::Share, t("action.share"), {
                        let id = id.clone();
                        move || share(app, id.clone(), name.clone())
                    })}
                    {artist.map(|a| menu_item(Icon::Artists, t("action.go_artist"), move || app.go(Route::Artist(a.clone()))))}
                    {rating_entry(id, rating)}
                }
            }
        };
        let album_artist = a.artist.clone();
        view! {
            {back_link()}
            <header class="head">
                {cover(a.cover_art.clone(), 600, "big")}
                <div>
                    <h1 class="album-title">{a.display_name().to_string()}</h1>
                    <a class="by" on:click=move |_| {
                        if let Some(id) = artist.clone() {
                            app.go(Route::Artist(id));
                        }
                    }>{a.artist.clone().unwrap_or_default()}</a>
                    <p class="meta">
                        {a.year.map(|y| format!("{y} · ")).unwrap_or_default()}
                        {a.genre.clone().map(|g| format!("{g} · ")).unwrap_or_default()}
                        {songs_n(a.song.len())}
                        " · " {fmt_total(total)}
                    </p>
                    {song_actions(a.song.clone(), view! {
                        {star_button(StarTarget::album(a.id.clone()), a.starred.is_some())}
                        {more_menu(menu)}
                    })}
                </div>
            </header>
            {song_list(a.song.clone(), ListOpts {
                show_track: true,
                header: true,
                album_artist,
                ..ListOpts::default()
            })}
        }
        .into_any()
    }
}

// --- artists ---------------------------------------------------------------------------

fn artists() -> impl IntoView {
    let data = load(|c| async move { c.get_artists().await });
    view! {
        <h1>{t("nav.artists")}</h1>
        {move || {
            let Some(a) = data.get() else { return loading() };
            view! {
                <div class="letters">
                    {a.index.iter().map(|i| view! { <a href=format!("#/artists") on:click={
                        let n = i.name.clone();
                        move |ev: web_sys::MouseEvent| {
                            ev.prevent_default();
                            if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&format!("letter-{n}"))) {
                                el.scroll_into_view();
                            }
                        }
                    }>{i.name.clone()}</a> }).collect_view()}
                </div>
                {a.index.iter().map(|i| view! {
                    <h2 id=format!("letter-{}", i.name)>{i.name.clone()}</h2>
                    <div class="grid">{i.artist.iter().map(artist_card).collect_view()}</div>
                }).collect_view()}
            }
            .into_any()
        }}
    }
}

/// Last.fm biographies come with HTML links; keep the text only.
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

fn artist(id: String) -> impl IntoView {
    let app = app();
    let data = load({
        let id = id.clone();
        move |c| {
            let id = id.clone();
            async move { c.get_artist(&id).await }
        }
    });
    let info = load({
        let id = id.clone();
        move |c| {
            let id = id.clone();
            async move { c.get_artist_info2(&id, 12).await }
        }
    });
    let top = RwSignal::new(None::<Vec<Child>>);
    Effect::new(move |done: Option<bool>| {
        if done == Some(true) {
            return true;
        }
        let Some(name) = data.with(|d| d.as_ref().map(|a| a.name.clone())) else {
            return false;
        };
        if let Some(c) = app.client() {
            wasm_bindgen_futures::spawn_local(async move {
                // Not every server has top songs (Last.fm); the page works without.
                let songs = c.get_top_songs(&name, 10).await.unwrap_or_default();
                let _ = top.try_set(Some(songs));
            });
        }
        true
    });
    let radio = {
        let id = id.clone();
        move |_| {
            let Some(c) = app.client() else { return };
            let id = id.clone();
            app.call(
                async move { c.get_similar_songs2(&id, 50).await },
                move |songs: Vec<Child>| {
                    if songs.is_empty() {
                        app.info(t("artist.no_similar"));
                    } else {
                        app.player.play_songs(&songs, 0);
                    }
                },
            );
        }
    };
    move || {
        let Some(a) = data.get() else {
            return loading();
        };
        let radio = radio.clone();
        let image = info
            .with(|i| {
                i.as_ref()
                    .and_then(|i| i.large_image_url.clone().or(i.medium_image_url.clone()))
            })
            .filter(|u| !u.is_empty() && !u.contains("2a96cbd8b46e442fc41c2b86b821562f"));
        let mut albums = a.album.clone();
        albums.sort_by_key(|x| std::cmp::Reverse(x.year.unwrap_or(0)));
        view! {
            {back_link()}
            <header class="head">
                {match image {
                    Some(src) => view! { <img class="big round" src=src alt=""/> }.into_any(),
                    None => cover(a.cover_art.clone(), 600, "big round"),
                }}
                <div>
                    <h1 class="album-title">{a.name.clone()}</h1>
                    <p class="meta">{tf("artist.albums_n", &[("n", &a.album.len())])}</p>
                    <div class="actions-row">
                        <button on:click=radio>{icon(Icon::Radio)} {t("artist.radio")}</button>
                        {star_button(StarTarget::artist(a.id.clone()), a.starred.is_some())}
                    </div>
                    {move || info.get().and_then(|i| i.biography).map(|b| strip_tags(&b)).filter(|b| !b.is_empty()).map(|b| view! {
                        <details class="bio"><summary>{t("artist.bio")}</summary><p>{b}</p></details>
                    })}
                </div>
            </header>
            {move || top.get().filter(|s| !s.is_empty()).map(|s| view! {
                <h2>{t("artist.top")}</h2>
                {song_actions(s.clone(), more_menu({
                    let s = s.clone();
                    move || songs_menu(s.clone())
                }))}
                {song_list(s, ListOpts { show_album: true, ..ListOpts::default() })}
            })}
            <h2>{t("nav.albums")}</h2>
            {album_grid(&albums)}
            {move || info.get().map(|i| i.similar_artist).filter(|s| !s.is_empty()).map(|s| view! {
                <h2>{t("artist.similar")}</h2>
                <div class="grid">{s.iter().map(artist_card).collect_view()}</div>
            })}
        }
        .into_any()
    }
}

// --- playlists -------------------------------------------------------------------------

fn playlists() -> impl IntoView {
    let app = app();
    let data = load(|c| async move { c.get_playlists().await });
    let name = RwSignal::new(String::new());
    let create = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let n = name.get_untracked();
        if n.trim().is_empty() {
            return;
        }
        let Some(c) = app.client() else { return };
        app.call(
            async move { c.create_playlist(n.trim(), &[]).await },
            move |_| {
                name.set(String::new());
                app.reload();
            },
        );
    };
    view! {
        <h1>{t("nav.playlists")}</h1>
        <form class="row" on:submit=create>
            <input placeholder=t("playlist.new_name") prop:value=move || name.get()
                on:input=move |ev| name.set(event_target_value(&ev))/>
            <button type="submit">{t("playlist.create")}</button>
        </form>
        {move || {
            let Some(list) = data.get() else { return loading() };
            if list.is_empty() {
                return view! { <p class="muted">{t("common.empty")}</p> }.into_any();
            }
            view! {
                <div class="grid">
                    {list.iter().map(|p| view! {
                        <a class="card" href=Route::Playlist(p.id.clone()).hash()>
                            {cover(p.cover_art.clone(), 300, "cover")}
                            <span class="name">{p.name.clone()}</span>
                            <span class="muted sub">
                                {songs_n(p.song_count.unwrap_or(0) as usize)}
                                {p.owner.clone().map(|o| format!(" · {o}")).unwrap_or_default()}
                            </span>
                        </a>
                    }).collect_view()}
                </div>
            }
            .into_any()
        }}
    }
}

fn playlist(id: String) -> impl IntoView {
    let app = app();
    let id = StoredValue::new(id);
    let data = load(move |c| {
        let id = id.get_value();
        async move { c.get_playlist(&id).await }
    });
    let on_move = Callback::new(move |(from, to): (usize, usize)| {
        let Some(mut pl) = data.get_untracked() else {
            return;
        };
        if from >= pl.entry.len() || to >= pl.entry.len() {
            return;
        }
        let s = pl.entry.remove(from);
        pl.entry.insert(to, s);
        let ids: Vec<String> = pl.entry.iter().map(|e| e.id.clone()).collect();
        let Some(c) = app.client() else { return };
        app.call(
            async move { c.replace_playlist(&id.get_value(), &ids).await },
            move |()| data.set(Some(pl)),
        );
    });
    let on_remove = Callback::new(move |i: usize| {
        let Some(c) = app.client() else { return };
        app.call(
            async move {
                c.update_playlist(
                    &id.get_value(),
                    &PlaylistUpdate {
                        remove_indexes: vec![i],
                        ..PlaylistUpdate::default()
                    },
                )
                .await
            },
            move |()| app.reload(),
        );
    });
    let delete = move || {
        let ok = web_sys::window()
            .and_then(|w| w.confirm_with_message(&t("playlist.confirm_delete")).ok())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let Some(c) = app.client() else { return };
        app.call(
            async move { c.delete_playlist(&id.get_value()).await },
            move |()| {
                app.go(Route::Playlists);
            },
        );
    };
    move || {
        let Some(p) = data.get() else {
            return loading();
        };
        let total: u64 = p
            .entry
            .iter()
            .map(|s| u64::from(s.duration.unwrap_or(0)))
            .sum();
        let menu = {
            let (name, songs) = (p.name.clone(), p.entry.clone());
            move || {
                let name = name.clone();
                view! {
                    {songs_menu(songs.clone())}
                    {menu_item(Icon::Share, t("action.share"), move || share(app, id.get_value(), name.clone()))}
                    {menu_item(Icon::Delete, t("playlist.delete"), delete)}
                }
            }
        };
        view! {
            {back_link()}
            <header class="head">
                {cover(p.cover_art.clone(), 600, "big")}
                <div>
                    <h1 class="album-title">{p.name.clone()}</h1>
                    <p class="meta">
                        {p.comment.clone().map(|c| format!("{c} · ")).unwrap_or_default()}
                        {songs_n(p.entry.len())} " · " {fmt_total(total)}
                    </p>
                    {song_actions(p.entry.clone(), more_menu(menu))}
                </div>
            </header>
            <p class="hint">{t("playlist.drag_hint")}</p>
            {song_list(p.entry.clone(), ListOpts {
                show_album: true,
                on_move: Some(on_move),
                on_remove: Some(on_remove),
                ..ListOpts::default()
            })}
        }
        .into_any()
    }
}

// --- search, favorites -----------------------------------------------------------------

fn search(q: String) -> impl IntoView {
    let query = StoredValue::new(q.clone());
    let data = load(move |c| {
        let q = query.get_value();
        async move {
            c.search3(
                &q,
                SearchOptions {
                    artist_count: 12,
                    album_count: 24,
                    song_count: 50,
                    ..SearchOptions::default()
                },
            )
            .await
        }
    });
    view! {
        <h1>{tf("search.title", &[("q", &q)])}</h1>
        {move || {
            let Some(r) = data.get() else { return loading() };
            if r.artist.is_empty() && r.album.is_empty() && r.song.is_empty() {
                return view! { <p class="muted">{t("search.nothing")}</p> }.into_any();
            }
            view! {
                {(!r.artist.is_empty()).then(|| view! {
                    <h2>{t("nav.artists")}</h2>
                    <div class="grid">{r.artist.iter().map(artist_card).collect_view()}</div>
                })}
                {(!r.album.is_empty()).then(|| view! { <h2>{t("nav.albums")}</h2> {album_grid(&r.album)} })}
                {(!r.song.is_empty()).then(|| view! {
                    <h2>{t("search.songs")}</h2>
                    {song_list(r.song.clone(), ListOpts { show_album: true, ..ListOpts::default() })}
                })}
            }
            .into_any()
        }}
    }
}

const SONG_PAGE: u32 = 100;

/// Every song of the server page by page (LIB-songs, NAV-songs), or the favourites.
fn songs(favorites: bool) -> impl IntoView {
    let app = app();
    let list = RwSignal::new(None::<Vec<Child>>);
    let more = RwSignal::new(false);
    let fetch_page = move |offset: u32| {
        let Some(c) = app.client() else { return };
        if favorites {
            app.call(async move { c.get_starred2().await }, move |r| {
                list.set(Some(r.song));
            });
            return;
        }
        app.call(
            async move {
                let opts = SearchOptions {
                    artist_count: 0,
                    album_count: 0,
                    song_count: SONG_PAGE,
                    song_offset: offset,
                    ..SearchOptions::default()
                };
                c.search3("", opts).await
            },
            move |r| {
                more.set(r.song.len() as u32 == SONG_PAGE);
                list.update(|l| l.get_or_insert_with(Vec::new).extend(r.song));
            },
        );
    };
    Effect::new(move |_| {
        app.version.track();
        list.set(None);
        fetch_page(0);
    });
    view! {
        <header class="page-head">
            <h1>{t("nav.songs")}</h1>
            <div class="tools">
                <select aria-label=t("songs.which") on:change=move |ev| app.go(Route::Songs(event_target_value(&ev) == "favorites"))>
                    <option value="" selected=!favorites>{t("songs.all")}</option>
                    <option value="favorites" selected=favorites>{t("albums.starred")}</option>
                </select>
                {shuffle_all_button(None)}
            </div>
        </header>
        {move || match list.get() {
            None => loading(),
            Some(l) if l.is_empty() => view! {
                <p class="empty">{t(if favorites { "favorites.empty" } else { "common.empty" })}</p>
            }.into_any(),
            Some(l) => song_list(l, ListOpts { show_album: true, ..ListOpts::default() }).into_any(),
        }}
        <Show when=move || more.get()>
            <button class="more" on:click=move |_| {
                let n = list.with_untracked(|l| l.as_ref().map_or(0, Vec::len)) as u32;
                fetch_page(n);
            }>{t("common.more")}</button>
        </Show>
    }
}

/// The server's genres with their counts; each opens its albums.
fn genres() -> impl IntoView {
    let data = load(|c| async move { c.get_genres().await });
    view! {
        <header class="page-head"><h1>{t("nav.genres")}</h1></header>
        {move || {
            let Some(mut list) = data.get() else { return loading() };
            if list.is_empty() {
                return view! { <p class="empty">{t("common.empty")}</p> }.into_any();
            }
            list.sort_by_key(|g| g.value.to_lowercase());
            view! {
                <ul class="rows">
                    {list.into_iter().map(|g| {
                        let counts = [
                            g.album_count.map(|n| tf("artist.albums_n", &[("n", &n)])),
                            g.song_count.map(|n| songs_n(n as usize)),
                        ];
                        let counts = counts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
                        view! {
                            <li>
                                <a href=Route::Genre(g.value.clone()).hash()>
                                    <span class="name">{g.value.clone()}</span>
                                    <span class="count">{counts}</span>
                                </a>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            }
            .into_any()
        }}
    }
}

// --- queue -----------------------------------------------------------------------------

fn queue() -> impl IntoView {
    let app = app();
    let p = app.player;
    let drag = StoredValue::new(None::<usize>);
    let over = RwSignal::new(None::<usize>);
    let save = move |_| {
        let ids: Vec<String> = p.queue.with_untracked(|q| {
            q.iter()
                .filter(|e| !e.track.id.starts_with("radio:"))
                .map(|e| e.track.id.clone())
                .collect()
        });
        app.picker.set(Some(ids));
    };
    let rows = move || {
        let current = p.snapshot.with(|s| s.current_index);
        p.queue
            .get()
            .into_iter()
            .enumerate()
            .map(|(i, e)| {
                let tr = e.track;
                let album = tr.album_id.clone();
                view! {
                    <tr
                        class:current=current == Some(i)
                        class:over=move || over.get() == Some(i)
                        draggable="true"
                        on:dragstart=move |ev| {
                            drag.set_value(Some(i));
                            if let Some(dt) = ev.data_transfer() {
                                let _ = dt.set_data("text/plain", &i.to_string());
                            }
                        }
                        on:dragover=move |ev| {
                            ev.prevent_default();
                            over.set(Some(i));
                        }
                        on:dragleave=move |_| over.set(None)
                        on:mousedown=no_select
                        on:dblclick=move |ev| {
                            if on_row(&ev) {
                                p.send(Command::PlayIndex(i));
                            }
                        }
                        on:drop=move |ev| {
                            ev.prevent_default();
                            over.set(None);
                            if let Some(from) = drag.get_value() && from != i {
                                p.send(Command::Move { from, to: i });
                            }
                            drag.set_value(None);
                        }
                    >
                        <td class="num muted">{i + 1}</td>
                        <td class="title">
                            <a on:click=move |_| p.send(Command::PlayIndex(i))>{tr.title.clone()}</a>
                            <div class="sub muted">
                                {tr.artist.clone()} " · "
                                <a on:click=move |_| {
                                    if let Some(a) = album.clone() {
                                        app.go(Route::Album(a));
                                    }
                                }>{tr.album.clone()}</a>
                            </div>
                        </td>
                        <td class="actions">
                            <button class="icon-btn" title=t("action.up") disabled=i == 0
                                on:click=move |_| p.send(Command::Move { from: i, to: i.saturating_sub(1) })>{icon(Icon::Up)}</button>
                            <button class="icon-btn" title=t("action.down")
                                on:click=move |_| p.send(Command::Move { from: i, to: i + 1 })>{icon(Icon::Down)}</button>
                            <button class="icon-btn" title=t("action.remove") on:click=move |_| p.send(Command::Remove(i))>{icon(Icon::Remove)}</button>
                        </td>
                        <td class="dur muted">{fmt_time(tr.duration.unwrap_or(0.0))}</td>
                    </tr>
                }
            })
            .collect_view()
    };
    let total = move || {
        p.queue.with(|q| {
            q.iter()
                .map(|e| e.track.duration.unwrap_or(0.0))
                .sum::<f64>()
        }) as u64
    };
    view! {
        <h1>{t("nav.queue")}</h1>
        <p class="muted">
            {move || songs_n(p.queue.with(Vec::len))} " · " {move || fmt_total(total())}
            {move || {
                let (cached, loading) = p.cache.get();
                (cached + loading > 0).then(|| format!(" · {}", tf("queue.cache", &[("n", &cached), ("m", &loading)])))
            }}
        </p>
        <div class="actions-row">
            <button on:click=move |_| p.send(Command::Shuffle)>{icon(Icon::Shuffle)} {t("action.shuffle")}</button>
            <button on:click=save>{icon(Icon::Save)} {t("queue.save")}</button>
            <button on:click=move |_| p.send(Command::Clear)>{icon(Icon::Delete)} {t("queue.clear")}</button>
        </div>
        <Show
            when=move || p.queue.with(|q| !q.is_empty())
            fallback=|| view! { <p class="muted">{t("queue.empty")}</p> }
        >
            <table class="songs"><tbody>{rows}</tbody></table>
        </Show>
    }
}

// --- radio, shares ---------------------------------------------------------------------

fn radio() -> impl IntoView {
    let app = app();
    let data = load(|c| async move { c.get_internet_radio_stations().await });
    let name = RwSignal::new(String::new());
    let url = RwSignal::new(String::new());
    let home = RwSignal::new(String::new());
    let add = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let (n, u, h) = (
            name.get_untracked(),
            url.get_untracked(),
            home.get_untracked(),
        );
        if n.trim().is_empty() || u.trim().is_empty() {
            return;
        }
        let Some(c) = app.client() else { return };
        app.call(
            async move {
                let h = h.trim();
                c.create_internet_radio_station(n.trim(), u.trim(), (!h.is_empty()).then_some(h))
                    .await
            },
            move |()| {
                name.set(String::new());
                url.set(String::new());
                home.set(String::new());
                app.reload();
            },
        );
    };
    view! {
        <h1>{t("nav.radio")}</h1>
        {move || {
            let Some(list) = data.get() else { return loading() };
            if list.is_empty() {
                return view! { <p class="muted">{t("radio.empty")}</p> }.into_any();
            }
            view! {
                <table class="songs"><tbody>
                    {list.into_iter().map(|s| {
                        let (id, n, u) = (s.id.clone(), s.name.clone(), s.stream_url.clone());
                        let del = s.id.clone();
                        view! {
                            <tr>
                                <td class="title">
                                    <a on:click=move |_| app.player.play_radio(&id, &n, &u)>{s.name.clone()}</a>
                                    <div class="sub muted">{s.stream_url.clone()}</div>
                                </td>
                                <td class="actions">
                                    {s.home_page_url.as_deref().and_then(web_link).map(|h| view! {
                                        <a class="icon-btn" href=h target="_blank" rel="noopener" title=t("radio.home")>{icon(Icon::External)}</a>
                                    })}
                                    <button class="icon-btn" title=t("action.remove") on:click=move |_| {
                                        let Some(c) = app.client() else { return };
                                        let id = del.clone();
                                        app.call(async move { c.delete_internet_radio_station(&id).await }, move |()| app.reload());
                                    }>{icon(Icon::Remove)}</button>
                                </td>
                            </tr>
                        }
                    }).collect_view()}
                </tbody></table>
            }
            .into_any()
        }}
        <h2>{t("radio.add")}</h2>
        <form class="stack" on:submit=add>
            <input placeholder=t("radio.name") prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/>
            <input type="url" placeholder=t("radio.stream") prop:value=move || url.get() on:input=move |ev| url.set(event_target_value(&ev))/>
            <input type="url" placeholder=t("radio.home") prop:value=move || home.get() on:input=move |ev| home.set(event_target_value(&ev))/>
            <button type="submit">{t("radio.add")}</button>
        </form>
        <p class="hint muted">{t("radio.hint")}</p>
    }
}

fn shares() -> impl IntoView {
    let app = app();
    let data = load(|c| async move { c.get_shares().await });
    view! {
        <h1>{t("nav.shares")}</h1>
        <p class="hint muted">{t("shares.hint")}</p>
        {move || {
            let Some(list) = data.get() else { return loading() };
            if list.is_empty() {
                return view! { <p class="muted">{t("shares.empty")}</p> }.into_any();
            }
            view! {
                <table class="songs"><tbody>
                    {list.into_iter().map(|s| {
                        let url = s.url.clone();
                        let id = s.id.clone();
                        view! {
                            <tr>
                                <td class="title">
                                    <a href=web_link(&s.url) target="_blank" rel="noopener">
                                        {s.description.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| s.url.clone())}
                                    </a>
                                    <div class="sub muted">
                                        {songs_n(s.entry.len())} " · "
                                        {tf("shares.visits", &[("n", &s.visit_count)])}
                                        {s.expires.clone().map(|e| format!(" · {} {}", t("shares.expires"), e.get(..10).unwrap_or(&e))).unwrap_or_default()}
                                    </div>
                                </td>
                                <td class="actions">
                                    <button class="icon-btn" title=t("action.copy") on:click=move |_| super::widgets::copy_text(app, url.clone())>{icon(Icon::Copy)}</button>
                                    <button class="icon-btn" title=t("action.remove") on:click=move |_| {
                                        let Some(c) = app.client() else { return };
                                        let id = id.clone();
                                        app.call(async move { c.delete_share(&id).await }, move |()| app.reload());
                                    }>{icon(Icon::Remove)}</button>
                                </td>
                            </tr>
                        }
                    }).collect_view()}
                </tbody></table>
            }
            .into_any()
        }}
    }
}

// --- settings --------------------------------------------------------------------------

fn select(
    label: &'static str,
    id: &'static str,
    options: Vec<(String, String)>,
    current: impl Fn(&Settings) -> String + Copy + Send + Sync + 'static,
    set: impl Fn(&mut Settings, String) + Copy + 'static,
    after: impl Fn(App, &Settings) + Copy + 'static,
) -> impl IntoView {
    let app = app();
    view! {
        <label for=id>{t(label)}</label>
        <select id=id on:change=move |ev| {
            let v = event_target_value(&ev);
            app.settings.update(|s| {
                set(s, v);
                s.save();
            });
            app.settings.with_untracked(|s| after(app, s));
        }>
            {options.into_iter().map(|(v, l)| {
                let v2 = v.clone();
                view! { <option value=v selected=move || app.settings.with(|s| current(s) == v2)>{l}</option> }
            }).collect_view()}
        </select>
    }
}

fn opts(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(v, k)| ((*v).to_string(), t(k)))
        .collect()
}

fn settings() -> impl IntoView {
    let app = app();
    let reload_page = |_: App, _: &Settings| {
        if let Some(w) = web_sys::window() {
            let _ = w.location().reload();
        }
    };
    let playback = |app: App, s: &Settings| {
        app.player.settings.set(playback_settings(s));
        app.player.set_replay_gain(replay_gain(s));
    };
    let bitrates: Vec<(String, String)> =
        std::iter::once(("0".to_string(), t("settings.original")))
            .chain([96, 128, 160, 192, 256, 320].map(|b| (b.to_string(), format!("{b} kbit/s"))))
            .collect();
    let profiles = move || {
        let current = app.profiles.with(|p| p.current().map(Profile::key));
        app.profiles.get().list.into_iter().map(|p| {
            let key = p.key();
            let is_current = current.as_deref() == Some(key.as_str());
            let p2 = p.clone();
            view! {
                <li class:current=is_current>
                    <button class="link" disabled=is_current on:click=move |_| {
                        app.player.send(Command::Clear);
                        app.login(p2.clone());
                    }>{format!("{} · {}", p.name, p.username)}</button>
                    <span class="muted sub">{p.url.clone()}</span>
                    <button class="icon-btn" title=t("action.remove") disabled=is_current on:click=move |_| {
                        app.profiles.update(|ps| {
                            ps.remove(&key);
                            ps.save();
                        });
                    }>{icon(Icon::Remove)}</button>
                </li>
            }
        }).collect_view()
    };
    let logout = move |_| {
        app.profiles.update(|ps| {
            if let Some(k) = ps.current().map(Profile::key) {
                ps.remove(&k);
            }
            ps.save();
        });
        app.logout();
    };
    let server = move || {
        app.info.get().map(|i| {
            format!(
                "{} {} · API {}{}",
                i.server_type.unwrap_or_else(|| "Subsonic".into()),
                i.server_version.unwrap_or_default(),
                i.version,
                if i.open_subsonic {
                    " · OpenSubsonic"
                } else {
                    ""
                }
            )
        })
    };
    let backend_now = move || match app.player.active.get() {
        Some(super::player::BackendKind::Engine) => t("settings.backend_engine"),
        Some(super::player::BackendKind::Element) => t("settings.backend_element"),
        None => "–".into(),
    };
    view! {
        <h1>{t("nav.settings")}</h1>
        <section class="settings">
            <h2>{t("settings.servers")}</h2>
            <p class="muted">{server}</p>
            <ul class="pick">{profiles}</ul>
            <div class="row">
                <button on:click=move |_| app.go(Route::Login)>{t("settings.add_server")}</button>
                <button class="secondary" on:click=logout>{t("settings.logout")}</button>
            </div>

            <h2>{t("settings.look")}</h2>
            {select("settings.theme", "theme", opts(&[("auto", "settings.auto"), ("light", "settings.light"), ("dark", "settings.dark")]),
                |s| s.theme.clone(), |s, v| s.theme = v, |_, s| apply_theme(&s.theme))}
            {select("settings.language", "language", vec![
                    ("auto".into(), t("settings.auto")), ("en".into(), "English".into()), ("de".into(), "Deutsch".into())],
                |s| s.language.clone(), |s, v| s.language = v, reload_page)}

            <h2>{t("settings.playback")}</h2>
            {select("settings.backend", "backend", opts(&[("auto", "settings.auto"), ("engine", "settings.backend_engine"), ("element", "settings.backend_element")]),
                |s| s.backend.clone(), |s, v| s.backend = v,
                |app, s| app.player.preferred.set(super::backend_kind(s)))}
            <p class="hint muted">{t("settings.backend_hint")} " " {t("settings.backend_now")} " " {backend_now}</p>
            {(!super::player::BackendKind::engine_available())
                .then(|| view! { <p class="hint warn">{t("settings.engine_needs_https")}</p> })}
            {select("settings.bitrate", "bitrate", bitrates,
                |s| s.max_bit_rate.to_string(), |s, v| s.max_bit_rate = v.parse().unwrap_or(0), playback)}
            {select("settings.format", "format", vec![
                    (String::new(), t("settings.original")), ("opus".into(), "Opus".into()),
                    ("mp3".into(), "MP3".into()), ("aac".into(), "AAC".into())],
                |s| s.format.clone(), |s, v| s.format = v, playback)}
            {select("settings.replay_gain", "replay-gain", opts(&[("auto", "settings.auto"), ("track", "settings.rg_track"), ("album", "settings.rg_album"), ("off", "settings.off")]),
                |s| s.replay_gain.clone(), |s, v| s.replay_gain = v, playback)}
            <label class="check">
                <input type="checkbox" prop:checked=move || app.settings.with(|s| s.sync_queue)
                    on:change=move |ev| app.settings.update(|s| { s.sync_queue = event_target_checked(&ev); s.save(); })/>
                {t("settings.sync_queue")}
            </label>
            <label class="check">
                <input type="checkbox" prop:checked=move || app.settings.with(|s| s.scrobble)
                    on:change=move |ev| app.settings.update(|s| { s.scrobble = event_target_checked(&ev); s.save(); })/>
                {t("settings.scrobble")}
            </label>

            {super::vis::settings()}

            <h2>{t("settings.troubleshooting")}</h2>
            <p class="hint muted">{t("settings.error_report_hint")}</p>
            <div class="row">
                <button on:click=move |_| super::report::export(app)>{t("settings.error_report")}</button>
            </div>

            <h2>{t("settings.about")}</h2>
            <p class="muted">
                {format!("infrasonic {} · GPL-3.0-only · ", env!("CARGO_PKG_VERSION"))}
                <a href="https://github.com/FionaPreroll/infrasonic" target="_blank" rel="noopener">"GitHub"</a>
                " · " <a on:click=move |_| app.help.set(true)>{t("help.title")}</a>
            </p>
        </section>
    }
}

// --- lyrics ----------------------------------------------------------------------------

/// Lyrics of the playing song: synced (OpenSubsonic) with the current line marked, or text.
fn lyrics() -> impl IntoView {
    let app = app();
    let p = app.player;
    let lines = RwSignal::new(None::<Lyrics>);
    let song = move || {
        p.snapshot
            .with(|s| s.current.as_ref().map(|c| c.track.clone()))
    };
    Effect::new(move |prev: Option<Option<String>>| {
        let track = song();
        let id = track.as_ref().map(|t| t.id.clone());
        if prev.as_ref() == Some(&id) {
            return id;
        }
        lines.set(None);
        if let (Some(tr), Some(c)) = (track, app.client())
            && !tr.id.starts_with("radio:")
        {
            wasm_bindgen_futures::spawn_local(async move {
                let found = lyrics::fetch(&c, &tr.id, &tr.artist, &tr.title).await;
                let _ = lines.try_set(Some(found.ok().flatten().unwrap_or_default()));
            });
        }
        id
    });
    // Index of the line being sung.
    let current = Memo::new(move |_| {
        let ms = (p.snapshot.with(|s| s.position) * 1000.0) as i64;
        lines.with(|l| l.as_ref()?.line_at(ms))
    });
    Effect::new(move |_| {
        if current.get().is_some()
            && let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(".lyrics .current").ok().flatten())
        {
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(web_sys::ScrollLogicalPosition::Center);
            opts.set_behavior(web_sys::ScrollBehavior::Smooth);
            el.scroll_into_view_with_scroll_into_view_options(&opts);
        }
    });
    view! {
        <h1>{t("nav.lyrics")}</h1>
        {move || song().map(|s| view! { <p class="muted">{format!("{} · {}", s.title, s.artist)}</p> })}
        {move || {
            if song().is_none() {
                return view! { <p class="muted">{t("lyrics.nothing_playing")}</p> }.into_any();
            }
            match lines.get() {
                None => loading(),
                Some(l) if l.lines.is_empty() => view! { <p class="muted">{t("lyrics.none")}</p> }.into_any(),
                Some(l) => {
                    let synced = l.synced;
                    view! {
                        <div class="lyrics" class:synced=synced>
                            {l.lines.into_iter().enumerate().map(|(i, x)| {
                                let start = x.start_ms;
                                view! {
                                    <p
                                        class:current=move || current.get() == Some(i)
                                        on:click=move |_| {
                                            if let Some(ms) = start && synced {
                                                p.send(Command::Seek(ms as f64 / 1000.0));
                                                if p.snapshot.with_untracked(|s| s.state) == PlayState::Paused {
                                                    p.send(Command::Play);
                                                }
                                            }
                                        }
                                    >
                                        {if x.text.is_empty() { "\u{a0}".to_string() } else { x.text }}
                                    </p>
                                }
                            }).collect_view()}
                        </div>
                    }
                    .into_any()
                }
            }
        }}
    }
}
