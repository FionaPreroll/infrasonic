// SPDX-License-Identifier: GPL-3.0-only
//! The sidebar (NAV-structure, NAV-config): the sections in the user's order, the album lists
//! folded out below Albums, search on top and Settings at the bottom.

use infrasonic_core::settings::{AlbumList, Section};
use leptos::prelude::*;

use super::icons::{Icon, icon};
use super::{App, Route, app};
use crate::i18n::t;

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
        let nav = &s.navigation;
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
            .with(|s| s.navigation.visible_album_lists())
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
            .with(|s| s.navigation.visible(offered))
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
                class:active=move || app.route.get() == Route::Settings
                href=Route::Settings.hash()
            >
                {icon(Icon::Settings)}
                <span class="label">{t("nav.settings")}</span>
            </a>
        </nav>
    }
}
