// SPDX-License-Identifier: GPL-3.0-only
//! Settings (NAV-settings, SET-order): the groups the terminal player has on the left, the
//! group on the right. Appearance arranges the sections and album lists (NAV-config), Local
//! music holds the folders of the local library (LOC-folders), Troubleshooting shows the log
//! and saves the error report. Changes are written to the configuration file at once.

use std::path::PathBuf;

use infrasonic_core::settings::{AlbumList, Group, Section};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::{App, Overlay, PromptAction, SECTIONS, section_name};
use crate::keys::{Action, Context};
use crate::list::{Filterable, ListLike, ListView};
use crate::pages::browser::album_list_name;
use crate::t;
use crate::theme;
use crate::ui::{self, Column};

/// The groups of SET-order the terminal player has: it has no visualizer and no devices, and
/// Playback and Offline are in the configuration file and the command palette for now.
pub const GROUPS: [Group; 5] = [
    Group::Appearance,
    Group::Local,
    Group::Servers,
    Group::Troubleshooting,
    Group::About,
];

pub fn group_name(g: Group) -> &'static str {
    match g {
        Group::Playback => t!("settings.playback"),
        Group::Visualizer => t!("settings.visualizer"),
        Group::Appearance => t!("settings.appearance"),
        Group::Offline => t!("settings.offline"),
        Group::Local => t!("settings.local"),
        Group::Servers => t!("settings.servers"),
        Group::Devices => t!("settings.devices"),
        Group::Troubleshooting => t!("settings.troubleshooting"),
        Group::About => t!("settings.about"),
    }
}

impl Filterable for Group {
    fn filter_text(&self) -> String {
        group_name(*self).into()
    }
}

/// A line of a group.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Heading(&'static str),
    Section(Section, bool),
    AlbumList(AlbumList, bool),
    Folder(PathBuf),
    Excluded(PathBuf),
    /// What the keys of a group do, or that it is empty.
    Note(String),
    Profile {
        name: String,
        current: bool,
    },
    Fact(&'static str, String),
}

impl Filterable for Item {
    fn filter_text(&self) -> String {
        match self {
            Self::Heading(h) => (*h).into(),
            Self::Section(s, _) => section_name(*s).into(),
            Self::AlbumList(l, _) => album_list_name(*l).into(),
            Self::Folder(p) | Self::Excluded(p) => p.display().to_string(),
            Self::Note(n) => n.clone(),
            Self::Profile { name, .. } => name.clone(),
            Self::Fact(k, v) => format!("{k} {v}"),
        }
    }
}

#[derive(Debug, Default)]
pub struct SettingsPage {
    pub groups: ListView<Group>,
    pub items: ListView<Item>,
    pub focus_right: bool,
    /// The group whose items are in `items`.
    shown: Option<Group>,
}

impl SettingsPage {
    pub fn group(&self) -> Group {
        self.groups.selected().copied().unwrap_or(GROUPS[0])
    }

    pub fn focus_at(&mut self, col: u16, row: u16) -> bool {
        let inside = |r: Rect| col >= r.x && col < r.right() && row >= r.y && row < r.bottom();
        if inside(self.groups.area) {
            self.focus_right = false;
            true
        } else {
            self.focus_right = true;
            true
        }
    }
}

/// `entries` (sections or album lists, in the user's order) with `id` moved one place among
/// those in `among`: the position to move it to.
fn neighbour<T: Copy + PartialEq>(order: &[T], among: &[T], id: T, up: bool) -> Option<usize> {
    let shown: Vec<T> = order
        .iter()
        .copied()
        .filter(|x| among.contains(x))
        .collect();
    let i = shown.iter().position(|x| *x == id)?;
    let j = if up { i.checked_sub(1)? } else { i + 1 };
    let target = *shown.get(j)?;
    order.iter().position(|x| *x == target)
}

impl App {
    pub fn settings_open(&mut self) {
        if self.settings.groups.is_empty() {
            self.settings.groups.set_items(GROUPS.to_vec());
        }
        self.settings.shown = None;
    }

    pub fn settings_focused(&mut self) -> &mut dyn ListLike {
        let p = &mut self.settings;
        if !p.focus_right {
            &mut p.groups
        } else if p.group() == Group::Troubleshooting {
            &mut self.log.list
        } else {
            &mut p.items
        }
    }

    /// Fill the right column with the selected group, keeping the cursor where it was.
    pub fn settings_refresh(&mut self) {
        let group = self.settings.group();
        let mut items = Vec::new();
        match group {
            Group::Appearance => {
                let nav = &self.config.appearance.navigation;
                items.push(Item::Heading(t!("settings.sections")));
                items.extend(
                    nav.sections
                        .iter()
                        .filter(|s| SECTIONS.contains(&s.id))
                        .map(|s| Item::Section(s.id, s.shown)),
                );
                items.push(Item::Heading(t!("settings.album_lists")));
                items.extend(
                    nav.album_lists
                        .iter()
                        .map(|l| Item::AlbumList(l.id, l.shown)),
                );
            }
            Group::Local => {
                let local = &self.config.local;
                items.push(Item::Heading(t!("settings.folders")));
                items.extend(local.folders.iter().cloned().map(Item::Folder));
                if !local.excluded.is_empty() {
                    items.push(Item::Heading(t!("settings.excluded")));
                    items.extend(local.excluded.iter().cloned().map(Item::Excluded));
                }
                let count = self.local.as_ref().map_or(0, |l| l.len());
                items.push(Item::Note(if self.local_scanning {
                    t!("settings.scanning").into()
                } else {
                    t!("settings.local_songs", n = count)
                }));
            }
            Group::Servers => {
                let current = self.session.profile_name().to_string();
                items.extend(self.config.profiles.keys().map(|name| Item::Profile {
                    current: *name == current,
                    name: name.clone(),
                }));
                if items.is_empty() {
                    items.push(Item::Profile {
                        name: current,
                        current: true,
                    });
                }
            }
            Group::About => {
                items.push(Item::Fact(
                    t!("settings.version"),
                    env!("CARGO_PKG_VERSION").into(),
                ));
                items.push(Item::Fact(
                    t!("settings.licence"),
                    env!("CARGO_PKG_LICENSE").into(),
                ));
                items.push(Item::Fact(
                    t!("settings.source"),
                    env!("CARGO_PKG_REPOSITORY").into(),
                ));
                if let Some(p) = &self.config_path {
                    items.push(Item::Fact(t!("settings.config"), p.display().to_string()));
                }
                if let Some(p) = self.log.buffer.file() {
                    items.push(Item::Fact(t!("settings.log"), p.display().to_string()));
                }
            }
            _ => {}
        }
        let p = &mut self.settings;
        let cursor = if p.shown == Some(group) {
            p.items.cursor()
        } else {
            // The first line that is no heading.
            items
                .iter()
                .position(|i| !matches!(i, Item::Heading(_)))
                .unwrap_or(0)
        };
        p.items.set_items(items);
        p.items.set_cursor(cursor);
        p.shown = Some(group);
    }

    pub fn settings_action(&mut self, a: Action) {
        let p = &mut self.settings;
        let group = p.group();
        if !p.focus_right {
            match a {
                Action::Left | Action::Back => self.goto(self.section),
                Action::Right | Action::Activate | Action::FocusNext => {
                    p.focus_right = group != Group::About || !p.items.is_empty();
                }
                Action::ExportLog => self.export_log(),
                _ => {}
            }
            return;
        }
        let item = p.items.selected().cloned();
        match a {
            Action::Left | Action::Back | Action::FocusNext => p.focus_right = false,
            Action::ExportLog => self.export_log(),
            Action::Activate => match item {
                Some(Item::Section(s, shown)) => {
                    if self.config.appearance.navigation.set_shown(s, !shown) {
                        self.navigation_changed();
                    } else {
                        self.error(t!("error.last_section"));
                    }
                }
                Some(Item::AlbumList(l, shown)) => {
                    self.config
                        .appearance
                        .navigation
                        .set_album_list_shown(l, !shown);
                    self.navigation_changed();
                }
                Some(Item::Profile { name, .. }) => self.switch_profile(&name),
                _ => {}
            },
            Action::MoveUp | Action::MoveDown => {
                let up = a == Action::MoveUp;
                let nav = &mut self.config.appearance.navigation;
                let moved = match item {
                    Some(Item::Section(s, _)) => {
                        let order: Vec<Section> = nav.sections.iter().map(|x| x.id).collect();
                        neighbour(&order, &SECTIONS, s, up)
                            .map(|to| nav.move_section(s, to))
                            .is_some()
                    }
                    Some(Item::AlbumList(l, _)) => {
                        let order: Vec<AlbumList> = nav.album_lists.iter().map(|x| x.id).collect();
                        neighbour(&order, &AlbumList::ALL, l, up)
                            .map(|to| nav.move_album_list(l, to))
                            .is_some()
                    }
                    _ => false,
                };
                if moved {
                    self.settings.items.move_by(if up { -1 } else { 1 });
                    self.navigation_changed();
                }
            }
            Action::Append | Action::Exclude if group == Group::Local => {
                let exclude = a == Action::Exclude;
                self.overlay = Some(Overlay::Prompt {
                    title: if exclude {
                        t!("prompt.exclude_folder")
                    } else {
                        t!("prompt.add_folder")
                    }
                    .into(),
                    input: String::new(),
                    action: PromptAction::AddFolder { exclude },
                });
            }
            Action::Remove => match item {
                Some(Item::Folder(dir)) => {
                    self.config.local.folders.retain(|d| *d != dir);
                    if let Some(l) = self.local.clone() {
                        let root = dir.to_string_lossy().into_owned();
                        if let Err(e) = l.forget(&root) {
                            self.error(t!("error.local_scan", e = e));
                        }
                    }
                    self.folders_changed();
                }
                Some(Item::Excluded(dir)) => {
                    self.config.local.excluded.retain(|d| *d != dir);
                    self.folders_changed();
                }
                _ => {}
            },
            Action::Refresh if group == Group::Local => {
                self.local_scan();
                self.settings_refresh();
            }
            _ => {}
        }
    }

    /// A folder typed in the prompt: added to the folders or to those left out.
    pub fn add_folder(&mut self, input: &str, exclude: bool) {
        let path = match input.strip_prefix("~/") {
            Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
            None => PathBuf::from(input),
        };
        let Ok(path) = path
            .canonicalize()
            .map_err(|_| ())
            .and_then(|p| if p.is_dir() { Ok(p) } else { Err(()) })
        else {
            self.error(t!("error.no_folder", path = input));
            return;
        };
        let list = if exclude {
            &mut self.config.local.excluded
        } else {
            &mut self.config.local.folders
        };
        if !list.contains(&path) {
            list.push(path);
        }
        self.folders_changed();
    }

    fn folders_changed(&mut self) {
        self.save_config();
        self.local_scan();
        self.settings_refresh();
    }

    /// The sections or album lists changed: save them, and leave a section that is gone.
    fn navigation_changed(&mut self) {
        self.save_config();
        self.settings_refresh();
        let sections = self.sections();
        if !sections.contains(&self.section)
            && let Some(first) = sections.first()
        {
            self.section = *first;
        }
        let lists = self.config.appearance.navigation.visible_album_lists();
        if let Some(b) = self.browsers.get_mut(&Section::Albums)
            && let crate::pages::browser::Root::Albums(l) = b.root
            && !lists.contains(&l)
        {
            self.browsers.remove(&Section::Albums);
        }
    }
}

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    if app.settings.groups.is_empty() {
        app.settings_open();
    }
    if app.settings.shown != Some(app.settings.group()) {
        app.settings_refresh();
    }
    let keys = |a| app.keys.first_key(Context::Settings, a);
    let hint = match app.settings.group() {
        Group::Appearance => t!(
            "settings.appearance_keys",
            toggle = keys(Action::Activate),
            up = keys(Action::MoveUp),
            down = keys(Action::MoveDown)
        ),
        Group::Local => t!(
            "settings.local_keys",
            add = keys(Action::Append),
            exclude = keys(Action::Exclude),
            remove = keys(Action::Remove),
            scan = keys(Action::Refresh)
        ),
        Group::Servers => t!("settings.servers_keys", switch = keys(Action::Activate)),
        Group::Troubleshooting => t!("settings.log_keys", report = keys(Action::ExportLog)),
        _ => String::new(),
    };
    let p = &mut app.settings;
    let (left, right) = ui::two_columns(f, area, 28, p.focus_right);
    let group = p.group();
    ui::draw_list(
        f,
        left,
        &mut p.groups,
        &Column {
            title: Line::from(Span::styled(t!("settings.title"), theme::header())),
            focused: !p.focus_right,
            loading: false,
            empty: "",
        },
        |g| Line::from(group_name(*g)),
    );
    let title = Line::from(vec![
        Span::styled(group_name(group), theme::header()),
        Span::styled(format!("  {hint}"), theme::dim()),
    ]);
    if group == Group::Troubleshooting {
        crate::pages::logpage::draw(&mut app.log, f, right, title, p.focus_right);
        return;
    }
    let focused = p.focus_right;
    ui::draw_list(
        f,
        right,
        &mut p.items,
        &Column {
            title,
            focused,
            loading: false,
            empty: "",
        },
        |i| match i {
            Item::Heading(h) => Line::from(Span::styled(
                (*h).to_string(),
                theme::dim().add_modifier(Modifier::BOLD),
            )),
            Item::Section(s, shown) => toggle(section_name(*s), *shown),
            Item::AlbumList(l, shown) => toggle(album_list_name(*l), *shown),
            Item::Folder(p) => Line::from(format!("  {}", p.display())),
            Item::Excluded(p) => {
                Line::from(Span::styled(format!("  {}", p.display()), theme::dim()))
            }
            Item::Note(n) => Line::from(Span::styled(format!("  {n}"), theme::dim())),
            Item::Profile { name, current } => {
                let mut v = vec![Span::raw(format!("  {name}"))];
                if *current {
                    v.push(Span::styled(
                        format!("  {}", t!("settings.connected")),
                        theme::accent(),
                    ));
                }
                Line::from(v)
            }
            Item::Fact(k, v) => Line::from(vec![
                Span::styled(format!("  {k:<14}"), theme::dim()),
                Span::raw(v.clone()),
            ]),
        },
    );
}

/// A section or list that can be shown or hidden.
fn toggle(name: &str, shown: bool) -> Line<'static> {
    if shown {
        Line::from(vec![
            Span::styled("  ● ", theme::accent()),
            Span::raw(name.to_string()),
        ])
    } else {
        Line::from(vec![
            Span::styled("  ○ ", theme::dim()),
            Span::styled(name.to_string(), theme::dim()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_among_the_sections_of_this_player() {
        let order = Section::ALL.to_vec();
        // Bookmarks is after Shares, Radio and Podcasts, which the terminal player lacks:
        // moving it up puts it before Local.
        assert_eq!(
            neighbour(&order, &SECTIONS, Section::Bookmarks, true),
            Some(6)
        );
        assert_eq!(neighbour(&order, &SECTIONS, Section::Albums, true), None);
        assert_eq!(
            neighbour(&order, &SECTIONS, Section::Local, false),
            Some(10)
        );
        assert_eq!(neighbour(&order, &SECTIONS, Section::Offline, false), None);
    }
}
