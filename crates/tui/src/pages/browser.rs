// SPDX-License-Identifier: GPL-3.0-only
//! The browsing sections (`docs/features.md`, NAV-structure): the section's list on the left (an
//! album list, artists, genres, folders, songs, …) and on the right what the selected item holds,
//! one level deeper with each Enter. An album shows as its album page. Songs, Bookmarks and
//! Offline are one list without a right column.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use infrasonic_core::is_local_item;
use infrasonic_core::local::{self, Order};
use infrasonic_core::settings::{AlbumList, Section};
use infrasonic_subsonic::{AlbumListType, SearchOptions};
use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row};

use crate::app::{App, Enqueue, Msg, View};
use crate::entry::{Entry, fmt_time};
use crate::keys::Action;
use crate::list::{ListLike, ListView};
use crate::t;
use crate::theme;
use crate::ui::{self, Column};

/// Delay before the item under the cursor is opened on the right.
const PREVIEW_DELAY: Duration = Duration::from_millis(150);
/// Albums and songs loaded at a time.
const PAGE: u32 = 100;

/// How the local library is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalView {
    Albums,
    Artists,
    Folders,
}

/// What the left column of a section lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    Albums(AlbumList),
    Years { from: i32, to: i32 },
    Artists,
    Songs { favorites: bool },
    Genres,
    Folders,
    Local(LocalView),
    Bookmarks,
    Offline,
}

impl Root {
    /// What a section lists first.
    pub fn of(section: Section, lists: &[AlbumList]) -> Self {
        match section {
            Section::Albums => Self::Albums(lists.first().copied().unwrap_or(AlbumList::Newest)),
            Section::Artists => Self::Artists,
            Section::Songs => Self::Songs { favorites: false },
            Section::Genres => Self::Genres,
            Section::Folders => Self::Folders,
            Section::Local => Self::Local(LocalView::Albums),
            Section::Bookmarks => Self::Bookmarks,
            _ => Self::Offline,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Albums(l) => album_list_name(l).into(),
            Self::Years { from, to } if from == to => from.to_string(),
            Self::Years { from, to } => format!("{from}–{to}"),
            Self::Artists => t!("nav.artists").into(),
            Self::Songs { favorites: false } => t!("songs.all").into(),
            Self::Songs { favorites: true } => t!("songs.favorites").into(),
            Self::Genres => t!("nav.genres").into(),
            Self::Folders => t!("nav.folders").into(),
            Self::Local(LocalView::Albums) => t!("nav.albums").into(),
            Self::Local(LocalView::Artists) => t!("nav.artists").into(),
            Self::Local(LocalView::Folders) => t!("nav.folders").into(),
            Self::Bookmarks => t!("nav.bookmarks").into(),
            Self::Offline => t!("nav.offline").into(),
        }
    }

    /// The next (or previous) list of the section, if it has several.
    fn cycle(self, forward: bool, lists: &[AlbumList]) -> Option<Self> {
        let step = |i: usize, n: usize| {
            if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            }
        };
        match self {
            Self::Albums(l) => {
                let i = lists.iter().position(|x| *x == l)?;
                Some(Self::Albums(lists[step(i, lists.len())]))
            }
            Self::Years { .. } => lists.first().map(|l| Self::Albums(*l)),
            Self::Songs { favorites } => Some(Self::Songs {
                favorites: !favorites,
            }),
            Self::Local(v) => {
                let all = [LocalView::Albums, LocalView::Artists, LocalView::Folders];
                let i = all.iter().position(|x| *x == v).unwrap_or(0);
                Some(Self::Local(all[step(i, all.len())]))
            }
            _ => None,
        }
    }

    /// Whether `[` and `]` switch to other lists.
    fn has_lists(self) -> bool {
        matches!(
            self,
            Self::Albums(_) | Self::Years { .. } | Self::Songs { .. } | Self::Local(_)
        )
    }

    /// One list of songs, without a right column.
    pub fn flat(self) -> bool {
        matches!(self, Self::Songs { .. } | Self::Bookmarks | Self::Offline)
    }

    /// Loaded a page at a time.
    fn paged(self) -> bool {
        matches!(
            self,
            Self::Albums(l) if l != AlbumList::Random
        ) || matches!(self, Self::Years { .. } | Self::Songs { favorites: false })
    }
}

/// `2024` or `1990-1999` (also with `–` or `..`).
pub fn parse_years(s: &str) -> Option<(i32, i32)> {
    let s = s.trim();
    let (a, b) = s
        .split_once('-')
        .or_else(|| s.split_once('–'))
        .or_else(|| s.split_once(".."))
        .unwrap_or((s, s));
    let a: i32 = a.trim().parse().ok()?;
    let b: i32 = b.trim().trim_start_matches('.').parse().ok()?;
    ((0..=9999).contains(&a) && (0..=9999).contains(&b)).then_some((a, b))
}

pub fn album_list_name(l: AlbumList) -> &'static str {
    match l {
        AlbumList::All => t!("album_list.all"),
        AlbumList::Random => t!("album_list.random"),
        AlbumList::Favorites => t!("album_list.favorites"),
        AlbumList::TopRated => t!("album_list.top_rated"),
        AlbumList::Newest => t!("album_list.newest"),
        AlbumList::Recent => t!("album_list.recent"),
        AlbumList::Frequent => t!("album_list.frequent"),
    }
}

fn list_type(l: AlbumList) -> AlbumListType {
    match l {
        AlbumList::All => AlbumListType::AlphabeticalByName,
        AlbumList::Random => AlbumListType::Random,
        AlbumList::Favorites => AlbumListType::Starred,
        AlbumList::TopRated => AlbumListType::Highest,
        AlbumList::Newest => AlbumListType::Newest,
        AlbumList::Recent => AlbumListType::Recent,
        AlbumList::Frequent => AlbumListType::Frequent,
    }
}

/// One level of the right column.
#[derive(Debug, Clone)]
pub struct Level {
    pub entry: Entry,
    pub list: ListView<Entry>,
    pub loading: bool,
}

/// A page of the root list, as loaded.
#[derive(Debug)]
pub struct RootPage {
    pub items: Vec<Entry>,
    /// Positions of bookmarks in seconds, by song id.
    pub positions: Vec<(String, f64)>,
}

/// The state of one section.
#[derive(Debug)]
pub struct Browser {
    pub root: Root,
    pub items: ListView<Entry>,
    pub stack: Vec<Level>,
    pub focus_right: bool,
    pub loading: bool,
    pub positions: HashMap<String, f64>,
    loaded: bool,
    more: bool,
    token: u64,
    preview: Option<(String, Instant)>,
}

impl Browser {
    pub fn new(root: Root) -> Self {
        Self {
            root,
            items: ListView::default(),
            stack: Vec::new(),
            focus_right: false,
            loading: false,
            positions: HashMap::new(),
            loaded: false,
            more: false,
            token: 0,
            preview: None,
        }
    }

    pub fn focused(&mut self) -> &mut dyn ListLike {
        match self.stack.last_mut() {
            Some(level) if self.focus_right => &mut level.list,
            _ => &mut self.items,
        }
    }

    /// The entry under the cursor of the focused column.
    pub fn selected(&self) -> Option<&Entry> {
        match self.stack.last() {
            Some(level) if self.focus_right => level.list.selected(),
            _ => self.items.selected(),
        }
    }

    pub fn for_each_entry(&mut self, mut f: impl FnMut(&mut Entry)) {
        self.items.items_mut().iter_mut().for_each(&mut f);
        for level in &mut self.stack {
            f(&mut level.entry);
            level.list.items_mut().iter_mut().for_each(&mut f);
        }
    }

    pub fn focus_at(&mut self, col: u16, row: u16) -> bool {
        let inside = |r: Rect| col >= r.x && col < r.right() && row >= r.y && row < r.bottom();
        if inside(self.items.area) {
            self.focus_right = false;
            true
        } else if self.stack.last().is_some_and(|l| inside(l.list.area)) {
            self.focus_right = true;
            true
        } else {
            false
        }
    }

    /// Load again when the section is shown next.
    pub fn reset(&mut self) {
        self.loaded = false;
    }
}

impl App {
    /// The browser of `section`, made on first use.
    pub fn browser(&mut self, section: Section) -> &mut Browser {
        let lists = self.config.appearance.navigation.visible_album_lists();
        self.browsers
            .entry(section)
            .or_insert_with(|| Browser::new(Root::of(section, &lists)))
    }

    /// Load the section's list unless it is loaded.
    pub fn browser_ensure_loaded(&mut self, section: Section) {
        if !self.browser(section).loaded {
            self.browser_load_root(section);
        }
    }

    /// Show `root` in `section` and load it.
    pub fn browser_show(&mut self, section: Section, root: Root) {
        let b = self.browser(section);
        b.root = root;
        b.stack.clear();
        b.focus_right = false;
        b.items.clear_filter();
        b.items.set_items(Vec::new());
        self.browser_load_root(section);
    }

    pub fn browser_load_root(&mut self, section: Section) {
        let root = self.browser(section).root;
        let b = self.browser(section);
        b.token += 1;
        b.loaded = true;
        b.more = root.paged();
        self.browser_fetch(section, 0);
    }

    fn browser_fetch(&mut self, section: Section, offset: u32) {
        let folders = self.config.local.folders.clone();
        let local = self.local.clone();
        let s = self.session.clone();
        let b = self.browser(section);
        b.loading = true;
        let (root, token) = (b.root, b.token);
        self.spawn(async move {
            let c = s.client();
            let albums = |r: Result<Vec<infrasonic_subsonic::Album>, _>| {
                r.map(|v: Vec<_>| v.into_iter().map(Entry::from_album).collect::<Vec<_>>())
            };
            let mut positions = Vec::new();
            let result: Result<Vec<Entry>, String> = match root {
                Root::Albums(l) => albums(c.get_album_list2(list_type(l), PAGE, offset).await)
                    .map_err(|e| e.to_string()),
                Root::Years { from, to } => albums(
                    c.get_album_list2(AlbumListType::ByYear { from, to }, PAGE, offset)
                        .await,
                )
                .map_err(|e| e.to_string()),
                Root::Artists => c
                    .get_artists()
                    .await
                    .map(|a| {
                        a.index
                            .into_iter()
                            .flat_map(|i| i.artist)
                            .map(Entry::from_artist)
                            .collect()
                    })
                    .map_err(|e| e.to_string()),
                Root::Songs { favorites: false } => {
                    let opts = SearchOptions {
                        artist_count: 0,
                        album_count: 0,
                        song_count: PAGE,
                        song_offset: offset,
                        ..SearchOptions::default()
                    };
                    c.search3("", opts)
                        .await
                        .map(|r| r.song.into_iter().map(Entry::from_child).collect())
                        .map_err(|e| e.to_string())
                }
                Root::Songs { favorites: true } => c
                    .get_starred2()
                    .await
                    .map(|r| r.song.into_iter().map(Entry::from_child).collect())
                    .map_err(|e| e.to_string()),
                Root::Genres => c
                    .get_genres()
                    .await
                    .map(|mut g| {
                        g.sort_by_key(|g| g.value.to_lowercase());
                        g.into_iter()
                            .filter(|g| g.album_count.is_none_or(|n| n > 0))
                            .map(|g| Entry::Genre {
                                name: g.value,
                                albums: g.album_count,
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string()),
                Root::Folders => c
                    .get_indexes(None)
                    .await
                    .map(|idx| {
                        let mut v: Vec<Entry> = idx
                            .index
                            .into_iter()
                            .flat_map(|i| i.artist)
                            .map(Entry::from_index_artist)
                            .collect();
                        v.extend(idx.child.into_iter().map(Entry::from_child));
                        v
                    })
                    .map_err(|e| e.to_string()),
                Root::Local(view) => Ok(match (view, local) {
                    (_, None) => Vec::new(),
                    (LocalView::Albums, Some(l)) => l
                        .albums(Order::Name)
                        .into_iter()
                        .map(Entry::from_album)
                        .collect(),
                    (LocalView::Artists, Some(l)) => l
                        .artists()
                        .into_iter()
                        .flat_map(|i| i.artist)
                        .map(Entry::from_artist)
                        .collect(),
                    (LocalView::Folders, Some(_)) => folders
                        .iter()
                        .map(|d| {
                            let root = d.to_string_lossy();
                            Entry::Folder {
                                id: local::root_folder_id(&root),
                                name: root.into_owned(),
                                starred: false,
                            }
                        })
                        .collect(),
                }),
                Root::Bookmarks => c
                    .get_bookmarks()
                    .await
                    .map(|b| {
                        b.into_iter()
                            .map(|b| {
                                positions.push((b.entry.id.clone(), b.position as f64 / 1000.0));
                                Entry::from_child(b.entry)
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string()),
                Root::Offline => Ok(s
                    .cache()
                    .map(|c| c.pinned())
                    .unwrap_or_default()
                    .into_iter()
                    .map(Entry::from_child)
                    .collect()),
            };
            Msg::BrowserRoot {
                section,
                token,
                offset,
                result: result.map(|items| RootPage { items, positions }),
            }
        });
    }

    pub fn browser_root_loaded(
        &mut self,
        section: Section,
        token: u64,
        offset: u32,
        result: Result<RootPage, String>,
    ) {
        let b = self.browser(section);
        if token != b.token {
            return;
        }
        b.loading = false;
        match result {
            Ok(page) => {
                if page.items.len() < PAGE as usize {
                    b.more = false;
                }
                b.positions.extend(page.positions);
                if offset == 0 {
                    let keep = b.items.selected().map(|e| e.id().to_string());
                    b.items.set_items(page.items);
                    if let Some(id) = keep {
                        b.items.select_where(|e| e.id() == id);
                    }
                } else {
                    let cursor = b.items.cursor();
                    let mut all = b.items.items().to_vec();
                    all.extend(page.items);
                    b.items.set_items(all);
                    b.items.set_cursor(cursor);
                }
            }
            Err(e) => {
                b.more = false;
                self.error(t!("error.load_list", e = e));
            }
        }
    }

    /// Show `entry` in the right column, as a new level or as the new first one.
    fn browser_open(&mut self, section: Section, entry: Entry, push: bool) {
        let level = Level {
            entry: entry.clone(),
            list: ListView::default(),
            loading: true,
        };
        let b = self.browser(section);
        if push {
            b.stack.push(level);
        } else {
            b.stack = vec![level];
        }
        let s = self.session.clone();
        let local = self.local.clone();
        self.spawn(async move {
            Msg::BrowserDir {
                section,
                id: entry.id().to_string(),
                result: entry.children(&s, local.as_deref()).await,
            }
        });
    }

    pub fn browser_dir_loaded(
        &mut self,
        section: Section,
        id: &str,
        result: Result<Vec<Entry>, String>,
    ) {
        let b = self.browser(section);
        let Some(level) = b
            .stack
            .iter_mut()
            .rev()
            .find(|l| l.entry.id() == id && l.loading)
        else {
            return;
        };
        level.loading = false;
        match result {
            Ok(items) => {
                let keep = level.list.selected().map(|e| e.id().to_string());
                level.list.set_items(items);
                if let Some(k) = keep {
                    level.list.select_where(|e| e.id() == k);
                }
            }
            Err(e) => self.error(t!("error.load", e = e)),
        }
    }

    /// Load the next page at the end of the list, and open the item under the cursor on the
    /// right once it stays there for a moment.
    pub fn browser_tick(&mut self) {
        let View::Section(section) = self.view else {
            return;
        };
        let Some(b) = self.browsers.get_mut(&section) else {
            return;
        };
        if b.more
            && !b.loading
            && !b.items.has_filter_applied()
            && !b.items.is_empty()
            && b.items.cursor() + 1 >= b.items.len()
        {
            let offset = b.items.items().len() as u32;
            self.browser_fetch(section, offset);
            return;
        }
        let Some(sel) = b.items.selected() else {
            return;
        };
        if sel.is_song() || b.stack.first().is_some_and(|l| l.entry.id() == sel.id()) {
            b.preview = None;
            return;
        }
        let id = sel.id().to_string();
        match &b.preview {
            Some((p, at)) if *p == id => {
                if at.elapsed() >= PREVIEW_DELAY {
                    b.preview = None;
                    let e = sel.clone();
                    self.browser_open(section, e, false);
                }
            }
            _ => b.preview = Some((id, Instant::now())),
        }
    }

    /// Songs of the focused column, as filtered.
    fn browser_songs(b: &Browser) -> Vec<infrasonic_subsonic::Child> {
        let list = match b.stack.last() {
            Some(level) if b.focus_right => &level.list,
            _ => &b.items,
        };
        list.visible_items()
            .into_iter()
            .filter_map(|e| e.song().cloned())
            .collect()
    }

    pub fn browser_action(&mut self, section: Section, a: Action) {
        let lists = self.config.appearance.navigation.visible_album_lists();
        let b = self.browser(section);
        match a {
            Action::NextList | Action::PrevList => {
                if let Some(root) = b.root.cycle(a == Action::NextList, &lists) {
                    self.browser_show(section, root);
                }
            }
            Action::Left | Action::Back => {
                if b.focus_right {
                    if b.stack.len() > 1 {
                        let popped = b.stack.pop().map(|l| l.entry.id().to_string());
                        if let (Some(id), Some(top)) = (popped, b.stack.last_mut()) {
                            top.list.select_where(|e| e.id() == id);
                        }
                    } else {
                        b.focus_right = false;
                    }
                }
            }
            Action::FocusNext => b.focus_right = !b.focus_right && !b.stack.is_empty(),
            Action::Right | Action::Activate => {
                let Some(sel) = b.selected().cloned() else {
                    return;
                };
                match (&sel, b.focus_right) {
                    (Entry::Song(c), _) if a == Action::Activate => {
                        if let Some(&pos) = b.positions.get(&c.id).filter(|_| !b.focus_right) {
                            self.enqueue(vec![(**c).clone()], Enqueue::ReplaceAt(0, pos));
                            return;
                        }
                        let songs = Self::browser_songs(b);
                        let start = songs.iter().position(|s| s.id == c.id).unwrap_or(0);
                        self.enqueue(songs, Enqueue::Replace(start));
                    }
                    (Entry::Song(_), _) => {}
                    (_, false) => {
                        if b.stack.first().is_none_or(|l| l.entry.id() != sel.id()) {
                            self.browser_open(section, sel, false);
                        }
                        self.browser(section).focus_right = true;
                    }
                    (_, true) => self.browser_open(section, sel, true),
                }
            }
            Action::Append | Action::PlayNext => {
                if let Some(sel) = b.selected().cloned() {
                    let how = if a == Action::Append {
                        Enqueue::Append
                    } else {
                        Enqueue::Next
                    };
                    self.enqueue_entry(sel, how);
                }
            }
            Action::Star => {
                if let Some(sel) = b.selected() {
                    let (t, s) = (sel.star_target(), sel.starred());
                    self.toggle_star(t, s);
                }
            }
            Action::Rate => {
                if let Some(sel) = b.selected() {
                    let (id, name) = (sel.id().to_string(), sel.name().to_string());
                    self.rate(id, name);
                }
            }
            Action::Pin => {
                if let Some(sel) = b.selected().cloned() {
                    self.pin_entry(sel);
                }
            }
            Action::AddToPlaylist => {
                if let Some(sel) = b.selected().cloned() {
                    let s = self.session.clone();
                    let local = self.local.clone();
                    self.spawn(
                        async move { Msg::PickPlaylist(sel.songs(&s, local.as_deref()).await) },
                    );
                }
            }
            Action::Remove if !b.focus_right => self.browser_remove(section),
            Action::Refresh => {
                if matches!(b.root, Root::Local(_)) {
                    self.local_scan();
                }
                self.browser_load_root(section);
                if let Some(top) = self.browser(section).stack.pop() {
                    let push = !self.browser(section).stack.is_empty();
                    self.browser_open(section, top.entry, push);
                }
            }
            Action::Similar => {
                let Some(sel) = b.selected().cloned() else {
                    return;
                };
                if is_local_item(sel.id()) {
                    self.error(t!("error.local"));
                    return;
                }
                let s = self.session.clone();
                self.info(t!("status.similar", name = sel.name()));
                self.spawn(async move {
                    let c = s.client();
                    let r = match &sel {
                        Entry::Artist { id, id3: true, .. } => c.get_similar_songs2(id, 50).await,
                        _ => c.get_similar_songs(sel.id(), 50).await,
                    };
                    Msg::Songs {
                        how: Enqueue::Append,
                        result: r.map_err(|e| e.to_string()),
                    }
                });
            }
            _ => {}
        }
    }

    /// Delete the bookmark, or let go of the offline song, under the cursor.
    fn browser_remove(&mut self, section: Section) {
        let b = self.browser(section);
        let Some(sel) = b.items.selected().cloned() else {
            return;
        };
        let id = sel.id().to_string();
        match b.root {
            Root::Bookmarks => {
                b.positions.remove(&id);
                let rest = b
                    .items
                    .items()
                    .iter()
                    .filter(|e| e.id() != id)
                    .cloned()
                    .collect();
                b.items.set_items(rest);
                let s = self.session.clone();
                self.spawn(async move {
                    match s.client().delete_bookmark(&id).await {
                        Ok(()) => Msg::Info(t!("status.bookmark_deleted").into()),
                        Err(e) => Msg::Error(t!("error.bookmark", e = e)),
                    }
                });
            }
            Root::Offline => {
                self.session.unpin(&[id]);
                self.info(t!("status.unpinned", name = sel.name()));
                self.browser_load_root(section);
            }
            _ => self.error(t!("error.remove_here")),
        }
    }
}

/// Header of the left column: the list, the keys that change it and how many it holds.
fn root_title(b: &Browser, keys: &str) -> Line<'static> {
    let mut v = vec![Span::styled(b.root.label(), theme::header())];
    if b.root.has_lists() && !keys.is_empty() {
        v.push(Span::styled(format!("  ‹ {keys} ›"), theme::dim()));
    }
    if !b.items.is_empty() {
        v.push(Span::styled(format!("  {}", b.items.len()), theme::dim()));
    }
    Line::from(v)
}

pub fn draw(app: &mut App, f: &mut Frame, area: Rect, section: Section) {
    let keys = format!(
        "{} {}",
        app.keys
            .first_key(crate::keys::Context::Browser, Action::PrevList),
        app.keys
            .first_key(crate::keys::Context::Browser, Action::NextList)
    );
    let playing = app.snap.current.as_ref().map(|c| c.track.id.clone());
    let empty_local = section == Section::Local && app.config.local.folders.is_empty();
    let b = app.browser(section);
    let title = root_title(b, keys.trim());
    let empty = if empty_local {
        t!("local.no_folders")
    } else {
        match b.root {
            Root::Bookmarks => t!("browser.no_bookmarks"),
            Root::Offline => t!("browser.no_pins"),
            _ => t!("browser.empty"),
        }
    };
    let loading = b.loading;
    if b.root.flat() {
        b.items.area = Rect::default();
        let positions = b.positions.clone();
        draw_songs(
            f,
            area,
            &mut b.items,
            Column {
                title,
                focused: true,
                loading,
                empty,
            },
            playing.as_deref(),
            &positions,
        );
        return;
    }
    let (left, right) = ui::two_columns(f, area, 40, b.focus_right);
    let albums = matches!(
        b.root,
        Root::Albums(_) | Root::Years { .. } | Root::Local(LocalView::Albums)
    );
    let focus_right = b.focus_right;
    let column = Column {
        title,
        focused: !focus_right,
        loading,
        empty,
    };
    if albums {
        ui::draw_table(
            f,
            left,
            &mut b.items,
            &column,
            Row::default(),
            &[Constraint::Fill(3), Constraint::Fill(2)],
            |e| match e {
                Entry::Album { name, artist, .. } => Row::new(vec![
                    Cell::from(ui::with_star(name.clone(), e.starred())),
                    Cell::from(Span::styled(artist.clone(), theme::dim())),
                ]),
                other => Row::new(vec![Cell::from(ui::entry_line(other, false))]),
            },
        );
    } else {
        ui::draw_list(f, left, &mut b.items, &column, |e| ui::entry_line(e, false));
    }
    match b.stack.last_mut() {
        Some(level) => draw_level(f, right, level, focus_right, playing.as_deref()),
        None => {
            let hint = Line::from(Span::styled(t!("browser.hint"), theme::dim()));
            ui::draw_placeholder(f, right, hint);
        }
    }
}

/// The right column: an album page, or the children of an artist, genre or folder.
fn draw_level(f: &mut Frame, area: Rect, level: &mut Level, focused: bool, playing: Option<&str>) {
    let loading = level.loading;
    if let Entry::Album {
        name,
        artist,
        year,
        genre,
        duration,
        ..
    } = &level.entry
    {
        let mut facts: Vec<String> = Vec::new();
        if !artist.is_empty() {
            facts.push(artist.clone());
        }
        facts.extend(year.map(|y| y.to_string()));
        facts.extend(genre.clone());
        let total = duration.filter(|d| *d > 0).or_else(|| {
            let s: u32 = level
                .list
                .items()
                .iter()
                .filter_map(|e| e.song().and_then(|c| c.duration))
                .sum();
            (s > 0).then_some(s)
        });
        facts.extend(total.map(|d| t!("album.minutes", n = d.div_ceil(60))));
        let title = Line::from(vec![
            Span::styled(name.clone(), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {}", facts.join(" · ")), theme::dim()),
        ]);
        ui::draw_table(
            f,
            area,
            &mut level.list,
            &Column {
                title,
                focused,
                loading,
                empty: t!("browser.empty"),
            },
            Row::default(),
            &[
                Constraint::Length(2),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(7),
            ],
            |e| song_row(e, playing, true),
        );
        return;
    }
    let depth_title = Line::from(Span::styled(
        level.entry.name().to_string(),
        theme::header(),
    ));
    ui::draw_table(
        f,
        area,
        &mut level.list,
        &Column {
            title: depth_title,
            focused,
            loading,
            empty: t!("browser.empty"),
        },
        Row::default(),
        &[
            Constraint::Length(2),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(7),
        ],
        |e| match e {
            Entry::Song(_) => song_row(e, playing, true),
            Entry::Album { name, year, .. } => Row::new(vec![
                Cell::from(""),
                Cell::from(ui::with_star(name.clone(), e.starred())),
                Cell::from(""),
                Cell::from(Span::styled(
                    year.map(|y| y.to_string()).unwrap_or_default(),
                    theme::dim(),
                ))
                .style(Style::default()),
            ]),
            other => Row::new(vec![
                Cell::from(""),
                Cell::from(ui::entry_line(other, false)),
            ]),
        },
    );
}

/// A song on an album page or in a folder: number, title, favourite, length; the playing one
/// in the accent with ▶ for its number.
fn song_row(e: &Entry, playing: Option<&str>, number: bool) -> Row<'static> {
    let Some(c) = e.song() else {
        return Row::new(vec![Cell::from(""), Cell::from(e.name().to_string())]);
    };
    let now = playing == Some(c.id.as_str());
    let no = if now {
        "▶".to_string()
    } else if number {
        c.track.map(|t| t.to_string()).unwrap_or_default()
    } else {
        String::new()
    };
    let style = if now {
        theme::playing().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    Row::new(vec![
        Cell::from(Span::styled(no, if now { style } else { theme::dim() })),
        Cell::from(ui::song_title(c)),
        Cell::from(Span::styled(
            if c.is_starred() { "♥" } else { "" },
            theme::accent(),
        )),
        Cell::from(
            Line::from(
                c.duration
                    .map(|d| fmt_time(f64::from(d)))
                    .unwrap_or_default(),
            )
            .right_aligned(),
        ),
    ])
    .style(style)
}

/// Songs as one list: title, artist, album, length (Songs, Bookmarks, Offline).
fn draw_songs(
    f: &mut Frame,
    area: Rect,
    list: &mut ListView<Entry>,
    column: Column,
    playing: Option<&str>,
    positions: &HashMap<String, f64>,
) {
    ui::draw_table(
        f,
        area,
        list,
        &column,
        Row::default(),
        &[
            Constraint::Length(1),
            Constraint::Fill(3),
            Constraint::Fill(2),
            Constraint::Fill(2),
            Constraint::Length(1),
            Constraint::Length(9),
        ],
        |e| {
            let Some(c) = e.song() else {
                return Row::new(vec![Cell::from(""), Cell::from(e.name().to_string())]);
            };
            let now = playing == Some(c.id.as_str());
            let time = match positions.get(&c.id) {
                Some(p) => Span::styled(format!("@ {}", fmt_time(*p)), theme::accent()),
                None => Span::raw(
                    c.duration
                        .map(|d| fmt_time(f64::from(d)))
                        .unwrap_or_default(),
                ),
            };
            Row::new(vec![
                Cell::from(if now { "▶" } else { "" }),
                Cell::from(ui::song_title(c)),
                Cell::from(Span::styled(c.artist_name().to_string(), theme::dim())),
                Cell::from(Span::styled(
                    c.album.clone().unwrap_or_default(),
                    theme::dim(),
                )),
                Cell::from(Span::styled(
                    if c.is_starred() { "♥" } else { "" },
                    theme::accent(),
                )),
                Cell::from(Line::from(time).right_aligned()),
            ])
            .style(if now {
                theme::playing().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years() {
        assert_eq!(parse_years("2024"), Some((2024, 2024)));
        assert_eq!(parse_years("1990-1999"), Some((1990, 1999)));
        assert_eq!(parse_years("1990 – 1999"), Some((1990, 1999)));
        assert_eq!(parse_years("2000..1990"), Some((2000, 1990)));
        assert_eq!(parse_years("soon"), None);
    }

    #[test]
    fn lists_cycle_through_the_shown_ones() {
        let lists = [AlbumList::Newest, AlbumList::Random];
        let r = Root::of(Section::Albums, &lists);
        assert_eq!(r, Root::Albums(AlbumList::Newest));
        assert_eq!(r.cycle(true, &lists), Some(Root::Albums(AlbumList::Random)));
        assert_eq!(
            r.cycle(false, &lists),
            Some(Root::Albums(AlbumList::Random))
        );
        let years = Root::Years {
            from: 1990,
            to: 1999,
        };
        assert_eq!(years.cycle(true, &lists), Some(r));
        let local = Root::of(Section::Local, &lists);
        assert_eq!(
            local.cycle(false, &lists),
            Some(Root::Local(LocalView::Folders))
        );
        assert_eq!(Root::Artists.cycle(true, &lists), None);
        assert!(Root::Bookmarks.flat() && !Root::Genres.flat());
    }
}
