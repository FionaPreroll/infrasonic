// SPDX-License-Identifier: GPL-3.0-only
//! Settings (NAV-settings, SET-order): the groups the terminal player has on the left, the
//! group on the right. Playback and Offline and storage step through the values of their
//! settings (see [`setting`](super::setting)), Appearance arranges the sections and album lists
//! (NAV-config), Local music holds the folders of the local library (LOC-folders) and lists the
//! files whose tags could not be read (LOC-unreadable), Troubleshooting shows the log and saves
//! the error report, with or without paths (UI-report-anon). Changes are written to the
//! configuration file at once and take effect at once where the player can.

use std::path::PathBuf;

use infrasonic_core::engine::Command;
use infrasonic_core::settings::{AlbumList, Group, Section};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::{App, ConfirmAction, Overlay, PromptAction, SECTIONS, section_name};
use crate::keys::{Action, Context};
use crate::list::{Filterable, ListLike, ListView};
use crate::pages::browser::album_list_name;
use crate::pages::setting::{self, Key, Value, megabytes};
use crate::t;
use crate::theme;
use crate::ui::{self, Column};

/// The groups of SET-order the terminal player has: it has no visualizer and no devices.
pub const GROUPS: [Group; 7] = [
    Group::Playback,
    Group::Appearance,
    Group::Offline,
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
    /// A file whose tags could not be read, and why.
    Unreadable(String, String),
    /// What the keys of a group do, or that it is empty.
    Note(String),
    Profile {
        name: String,
        current: bool,
    },
    Fact(&'static str, String),
    Setting(Key, Value),
    /// What the cache or the downloads take up, under the settings.
    Usage(String),
    ClearCache,
}

impl Filterable for Item {
    fn filter_text(&self) -> String {
        match self {
            Self::Heading(h) => (*h).into(),
            Self::Section(s, _) => section_name(*s).into(),
            Self::AlbumList(l, _) => album_list_name(*l).into(),
            Self::Folder(p) | Self::Excluded(p) => p.display().to_string(),
            Self::Unreadable(location, reason) => format!("{location} {reason}"),
            Self::Note(n) | Self::Usage(n) => n.clone(),
            Self::Profile { name, .. } => name.clone(),
            Self::Fact(k, v) => format!("{k} {v}"),
            Self::Setting(k, Value::Text(v)) => format!("{} {v}", k.name()),
            Self::Setting(k, Value::On(_)) => k.name().into(),
            Self::ClearCache => t!("settings.clear_song_cache").into(),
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
        let config = &self.config;
        let settings = |keys: &[Key]| -> Vec<Item> {
            keys.iter()
                .map(|k| Item::Setting(*k, k.value(config)))
                .collect()
        };
        match group {
            Group::Playback => items.extend(settings(&setting::PLAYBACK)),
            Group::Offline => {
                items.extend(settings(&setting::OFFLINE));
                if let Some(cache) = self.session.cache() {
                    let used = cache.usage();
                    let pinned = cache.pinned_usage();
                    items.push(Item::Usage(t!(
                        "settings.song_cache_used",
                        size = megabytes(used.bytes >> 20)
                    )));
                    items.push(Item::Usage(t!(
                        "settings.pinned_used",
                        n = pinned.files,
                        size = megabytes(pinned.bytes >> 20)
                    )));
                    items.push(Item::ClearCache);
                }
            }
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
                let view = self.local.as_ref().map(|l| l.view());
                let unreadable = view.as_ref().map_or(&[][..], |v| &v.unreadable[..]);
                if !unreadable.is_empty() {
                    items.push(Item::Heading(t!("settings.unreadable")));
                    items.push(Item::Note(t!(
                        "settings.unreadable_hint",
                        n = unreadable.len()
                    )));
                    items.extend(
                        unreadable
                            .iter()
                            .map(|u| Item::Unreadable(u.location.clone(), u.reason.clone())),
                    );
                }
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
                Action::AnonymizeFileNames => self.anonymize_changed(),
                _ => {}
            }
            return;
        }
        let item = p.items.selected().cloned();
        match a {
            Action::Left | Action::Back | Action::FocusNext => p.focus_right = false,
            Action::ExportLog => self.export_log(),
            Action::AnonymizeFileNames => self.anonymize_changed(),
            Action::Activate | Action::MoveUp | Action::MoveDown
                if matches!(item, Some(Item::Setting(..))) =>
            {
                if let Some(Item::Setting(key, _)) = item {
                    self.setting_changed(key, if a == Action::MoveUp { -1 } else { 1 });
                }
            }
            Action::Activate => match item {
                Some(Item::ClearCache) => {
                    self.overlay = Some(Overlay::Confirm {
                        text: t!("confirm.clear_cache").into(),
                        action: ConfirmAction::ClearCache,
                    });
                }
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

    /// Step a setting on (1) or back (-1), and hand the new value to the session.
    fn setting_changed(&mut self, key: Key, by: isize) {
        key.step(&mut self.config, by);
        let p = &self.config.playback;
        match key {
            Key::BitRate | Key::Format => {
                self.session
                    .set_max_bit_rate(p.max_bit_rate, Some(p.format.clone()));
                self.session
                    .set_pin_bit_rate(setting::pin_quality(&self.config));
            }
            Key::DownloadBitRate => self
                .session
                .set_pin_bit_rate(setting::pin_quality(&self.config)),
            Key::ReplayGain | Key::Preamp | Key::Fallback | Key::PreventClipping => {
                self.send(Command::SetReplayGain(p.replay_gain_config()));
            }
            Key::Crossfade => self.send(Command::SetCrossfade(p.crossfade_secs)),
            Key::Resume => self.session.set_resume_after(p.resume_after_minutes),
            Key::AutoFavorites if self.config.offline.auto_favorites => self.keep_favorites(),
            Key::AutoFavorites => {
                if let (Some(d), Some(cache)) = (&self.downloads, self.session.cache()) {
                    d.stop_favorites(&cache);
                }
            }
            // Read when they are used, or at the next start.
            _ => {}
        }
        if key.at_start() {
            self.info(t!("status.next_start"));
        }
        self.save_config();
        self.settings_refresh();
    }

    /// Whether the error report shows paths, switched (UI-report-anon).
    fn anonymize_changed(&mut self) {
        let t = &mut self.config.troubleshooting;
        t.anonymize_file_names = !t.anonymize_file_names;
        let on = t.anonymize_file_names;
        self.info(if on {
            t!("status.anonymized")
        } else {
            t!("status.not_anonymized")
        });
        self.save_config();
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
        Group::Playback | Group::Offline => t!(
            "settings.value_keys",
            next = keys(Action::Activate),
            up = keys(Action::MoveUp),
            down = keys(Action::MoveDown)
        ),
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
        Group::Troubleshooting => t!(
            "settings.log_keys",
            report = keys(Action::ExportLog),
            names = keys(Action::AnonymizeFileNames),
            state = if app.config.troubleshooting.anonymize_file_names {
                t!("settings.anonymized")
            } else {
                t!("settings.not_anonymized")
            }
        ),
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
    // The values line up after the longest name.
    let width = p
        .items
        .items()
        .iter()
        .filter_map(|i| match i {
            Item::Setting(k, Value::Text(_)) => Some(k.name().chars().count()),
            _ => None,
        })
        .max()
        .unwrap_or(0);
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
            Item::Unreadable(location, reason) => Line::from(vec![
                Span::styled("  ! ", theme::warn()),
                Span::raw(location.clone()),
                Span::styled(format!("  {reason}"), theme::dim()),
            ]),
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
            Item::Setting(k, Value::On(on)) => toggle(k.name(), *on),
            Item::Setting(k, Value::Text(v)) => Line::from(vec![
                Span::raw(format!("    {:<width$}  ", k.name())),
                Span::styled(v.clone(), theme::accent()),
            ]),
            Item::Usage(u) => Line::from(Span::styled(format!("    {u}"), theme::dim())),
            Item::ClearCache => Line::from(format!("    {}", t!("settings.clear_song_cache"))),
        },
    );
}

/// A section or list that can be shown or hidden, or a setting that is on or off.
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
