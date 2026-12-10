// SPDX-License-Identifier: GPL-3.0-only
//! The sidebar (NAV-structure, NAV-config): the sections in the user's order, the album lists
//! folded out below Albums, search on top and Settings at the bottom.

use infrasonic_core::settings::{AlbumList, Navigation, Section, Shown};
use leptos::prelude::*;

use super::icons::{Icon, icon};
use super::{App, Route, app};
use crate::i18n::{t, tf};

/// The sections the web player has. Folders, local music, podcasts, bookmarks and offline
/// are not there yet or cannot be in a browser (docs/features.md).
pub fn offered(s: Section) -> bool {
    matches!(
        s,
        Section::Albums
            | Section::Artists
            | Section::Songs
            | Section::Genres
            | Section::Playlists
            | Section::Radio
            | Section::Shares
    )
}

/// The name of the album list in the URL: the `type` of `getAlbumList2`.
pub fn list_slug(l: AlbumList) -> &'static str {
    match l {
        AlbumList::All => "alphabeticalByName",
        AlbumList::Random => "random",
        AlbumList::Favorites => "starred",
        AlbumList::TopRated => "highest",
        AlbumList::Newest => "newest",
        AlbumList::Recent => "recent",
        AlbumList::Frequent => "frequent",
    }
}

/// The album list a URL name belongs to; sorting All by artist is still All.
pub fn list_of(slug: &str) -> Option<AlbumList> {
    if slug == "alphabeticalByArtist" {
        return Some(AlbumList::All);
    }
    AlbumList::ALL.into_iter().find(|l| list_slug(*l) == slug)
}

pub fn list_name(l: AlbumList) -> String {
    t(match l {
        AlbumList::All => "albums.all",
        AlbumList::Random => "albums.random",
        AlbumList::Favorites => "albums.starred",
        AlbumList::TopRated => "albums.highest",
        AlbumList::Newest => "albums.newest",
        AlbumList::Recent => "albums.recent",
        AlbumList::Frequent => "albums.frequent",
    })
}

fn section_route(app: App, s: Section) -> Route {
    match s {
        Section::Artists => Route::Artists,
        Section::Songs => Route::Songs(false),
        Section::Genres => Route::Genres,
        Section::Playlists => Route::Playlists,
        Section::Radio => Route::Radio,
        Section::Shares => Route::Shares,
        _ => Route::Albums(list_slug(first_list(app)).into()),
    }
}

pub fn section_name(s: Section) -> String {
    t(match s {
        Section::Albums => "nav.albums",
        Section::Artists => "nav.artists",
        Section::Songs => "nav.songs",
        Section::Genres => "nav.genres",
        Section::Playlists => "nav.playlists",
        Section::Folders => "nav.folders",
        Section::Local => "nav.local",
        Section::Podcasts => "nav.podcasts",
        Section::Radio => "nav.radio",
        Section::Shares => "nav.shares",
        Section::Bookmarks => "nav.bookmarks",
        Section::Offline => "nav.offline",
    })
}

fn section_icon(s: Section) -> Icon {
    match s {
        Section::Albums => Icon::Albums,
        Section::Artists => Icon::Artists,
        Section::Songs => Icon::Music,
        Section::Genres => Icon::Tag,
        Section::Radio => Icon::Radio,
        Section::Shares => Icon::Share,
        _ => Icon::Playlists,
    }
}

/// The album list the Albums section opens with: the first shown, else the first of all.
pub fn first_list(app: App) -> AlbumList {
    app.settings.with_untracked(|s| {
        let nav = &s.shared.appearance.navigation;
        nav.visible_album_lists()
            .first()
            .copied()
            .or_else(|| nav.album_lists.first().map(|l| l.id))
            .unwrap_or(AlbumList::Newest)
    })
}

/// The section a list page belongs to, for the sidebar.
fn section_of(r: &Route) -> Option<Section> {
    Some(match r {
        Route::Albums(_) | Route::Genre(_) | Route::Years(..) | Route::Album(_) => Section::Albums,
        Route::Artists | Route::Artist(_) => Section::Artists,
        Route::Songs(_) => Section::Songs,
        Route::Genres => Section::Genres,
        Route::Playlists | Route::Playlist(_) => Section::Playlists,
        Route::Radio => Section::Radio,
        Route::Shares => Section::Shares,
        _ => return None,
    })
}

/// The title of a list page, for the way back from what was opened on it.
pub fn list_title(r: &Route) -> Option<String> {
    match r {
        Route::Albums(l) => list_of(l).map(list_name),
        Route::Genre(g) => Some(g.clone()),
        Route::Years(a, b) if a == b => Some(a.to_string()),
        Route::Years(a, b) => Some(format!("{a}–{b}")),
        Route::Artists => Some(t("nav.artists")),
        Route::Songs(_) => Some(t("nav.songs")),
        Route::Genres => Some(t("nav.genres")),
        Route::Playlists => Some(t("nav.playlists")),
        Route::Search(q) => Some(q.clone()),
        _ => None,
    }
}

#[component]
pub fn Sidebar() -> impl IntoView {
    let app = app();
    let query = RwSignal::new(String::new());
    let open = RwSignal::new(true);
    // The page the user is on, or for an album or artist the list it was opened from.
    let place = move || {
        let r = app.route.get();
        match r {
            Route::Album(_) | Route::Artist(_) | Route::Playlist(_) => app.list.get(),
            r => r,
        }
    };
    let lists = move || {
        let current = match place() {
            Route::Albums(l) => list_of(&l),
            _ => None,
        };
        app.settings
            .with(|s| s.shared.appearance.navigation.visible_album_lists())
            .into_iter()
            .map(|l| {
                view! {
                    <a class="sub" class:active=current == Some(l) href=Route::Albums(list_slug(l).into()).hash()>
                        {list_name(l)}
                    </a>
                }
            })
            .collect_view()
    };
    let sections = move || {
        let current = section_of(&place());
        app.settings
            .with(|s| s.shared.appearance.navigation.visible(offered))
            .into_iter()
            .map(|s| {
                let active = current == Some(s) && s != Section::Albums;
                if s == Section::Albums {
                    view! {
                        <button
                            class="section"
                            aria-expanded=move || open.get().to_string()
                            on:click=move |_| open.update(|o| *o = !*o)
                        >
                            {icon(section_icon(s))}
                            <span class="label">{section_name(s)}</span>
                            <span class="fold" class:closed=move || !open.get()>{icon(Icon::ChevronDown)}</span>
                        </button>
                        <Show when=move || open.get()>
                            <div class="lists">{lists}</div>
                        </Show>
                    }
                    .into_any()
                } else {
                    view! {
                        <a class="section" class:active=active href=section_route(app, s).hash()>
                            {icon(section_icon(s))}
                            <span class="label">{section_name(s)}</span>
                        </a>
                    }
                    .into_any()
                }
            })
            .collect_view()
    };
    view! {
        <nav class="sidebar">
            <div class="brand">"infrasonic"</div>
            <form
                class="search"
                role="search"
                on:submit=move |ev| {
                    ev.prevent_default();
                    let q = query.get_untracked();
                    if !q.trim().is_empty() {
                        app.go(Route::Search(q.trim().to_string()));
                    }
                }
            >
                {icon(Icon::Search)}
                <input
                    id="search"
                    type="search"
                    placeholder=t("nav.search")
                    aria-label=t("nav.search")
                    prop:value=move || query.get()
                    on:input=move |ev| query.set(event_target_value(&ev))
                />
                <kbd>"/"</kbd>
            </form>
            {sections}
            <a
                class="section settings-link"
                class:active=move || matches!(app.route.get(), Route::Settings(_))
                href=Route::Settings(None).hash()
            >
                {icon(Icon::Settings)}
                <span class="label">{t("nav.settings")}</span>
            </a>
        </nav>
    }
}

/// The position in the full list of the entry `target` stands at, to move another one there.
fn index_of<T: PartialEq>(entries: &[Shown<T>], target: &T) -> usize {
    entries
        .iter()
        .position(|e| e.id == *target)
        .unwrap_or(entries.len())
}

/// Settings › Appearance › Navigation (NAV-config): the sections the web player has, each with
/// a switch, moved by dragging or with ↑ ↓ on its handle; the album lists as chips below
/// Albums, switched by a click and moved by dragging.
pub fn editor() -> impl IntoView {
    let app = app();
    let change = move |f: &dyn Fn(&mut Navigation)| {
        app.settings.update(|s| {
            f(&mut s.shared.appearance.navigation);
            s.save();
        });
    };
    let dragged = StoredValue::new(None::<Section>);
    let dragged_list = StoredValue::new(None::<AlbumList>);
    let sections = move || {
        app.settings
            .with(|s| s.shared.appearance.navigation.sections.clone())
            .into_iter()
            .filter(|s| offered(s.id))
            .collect::<Vec<_>>()
    };
    // Moves `s` one place up or down among the sections shown here.
    let step = move |s: Section, down: bool| {
        let list = sections();
        let Some(i) = list.iter().position(|x| x.id == s) else {
            return;
        };
        let j = if down { i + 1 } else { i.wrapping_sub(1) };
        if let Some(target) = list.get(j).map(|x| x.id) {
            change(&|n| n.move_section(s, index_of(&n.sections, &target)));
            // The rows are drawn again; the handle keeps the focus.
            let refocus = wasm_bindgen::closure::Closure::once_into_js(move || {
                if let Some(el) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id(&format!("grip-{s:?}")))
                    .and_then(|e| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(e).ok())
                {
                    let _ = el.focus();
                }
            });
            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback(wasm_bindgen::JsCast::unchecked_ref(&refocus));
            }
        }
    };
    let chips = move || {
        app.settings
            .with(|s| s.shared.appearance.navigation.album_lists.clone())
            .into_iter()
            .map(|l| {
                let id = l.id;
                view! {
                    <button
                        class="chip"
                        class:off=!l.shown
                        aria-pressed=l.shown.to_string()
                        draggable="true"
                        on:dragstart=move |_| dragged_list.set_value(Some(id))
                        on:dragover=|ev| ev.prevent_default()
                        on:drop=move |ev| {
                            ev.prevent_default();
                            if let Some(from) = dragged_list.get_value().filter(|f| *f != id) {
                                change(&|n| n.move_album_list(from, index_of(&n.album_lists, &id)));
                            }
                            dragged_list.set_value(None);
                        }
                        on:click=move |_| change(&|n| n.set_album_list_shown(id, !l.shown))
                    >
                        {list_name(id)}
                    </button>
                }
            })
            .collect_view()
    };
    move || {
        sections()
            .into_iter()
            .map(|s| {
                let id = s.id;
                let name = section_name(id);
                view! {
                    <div
                        class="nav-row"
                        class:off=!s.shown
                        on:dragover=|ev| ev.prevent_default()
                        on:drop=move |ev| {
                            ev.prevent_default();
                            if let Some(from) = dragged.get_value().filter(|f| *f != id) {
                                change(&|n| n.move_section(from, index_of(&n.sections, &id)));
                            }
                            dragged.set_value(None);
                        }
                    >
                        <div class="line">
                            <button
                                class="icon-btn grip"
                                id=format!("grip-{id:?}")
                                draggable="true"
                                title=tf("settings.move", &[("name", &name)])
                                aria-label=tf("settings.move", &[("name", &name)])
                                on:dragstart=move |_| dragged.set_value(Some(id))
                                on:keydown=move |ev: web_sys::KeyboardEvent| match ev.key().as_str() {
                                    "ArrowUp" => {
                                        ev.prevent_default();
                                        step(id, false);
                                    }
                                    "ArrowDown" => {
                                        ev.prevent_default();
                                        step(id, true);
                                    }
                                    _ => {}
                                }
                            >
                                {icon(Icon::Grip)}
                            </button>
                            <span class="name">{name.clone()}</span>
                            {super::settings::switch(&name, move || s.shown, move |on| {
                                change(&|n| {
                                    n.set_shown(id, on);
                                });
                            })}
                        </div>
                        {(id == Section::Albums).then(|| view! { <div class="chips">{chips}</div> })}
                    </div>
                }
            })
            .collect_view()
    }
}
