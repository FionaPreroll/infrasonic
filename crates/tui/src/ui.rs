// SPDX-License-Identifier: GPL-3.0-only
//! Layout and shared widgets.

use infrasonic_core::engine::{PlayState, RepeatMode};
use infrasonic_core::settings::Section;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Clear, HighlightSpacing, LineGauge, Paragraph, Row, Scrollbar,
    ScrollbarOrientation, ScrollbarState, Table, TableState, Wrap,
};
use unicode_width::UnicodeWidthStr;

use infrasonic_subsonic::Child;

use crate::app::{App, Overlay, PickerItem, View};
use crate::entry::{Entry, fmt_time};
use crate::keys::{Action, Context};
use crate::list::ListView;
use crate::pages;
use crate::palette::ItemKind;
use crate::t;
use crate::theme;

/// Title and state of a list column.
#[derive(Debug)]
pub struct Column {
    pub title: Line<'static>,
    pub focused: bool,
    pub loading: bool,
    pub empty: &'static str,
}

impl Column {
    /// The title line: the title, the spinner while loading, and the filter.
    fn header<T>(&self, list: &ListView<T>, spinner: &str) -> Line<'static> {
        let mut line = self.title.clone();
        if self.loading {
            line.spans
                .push(Span::styled(format!("  {spinner}"), theme::accent()));
        }
        if list.filtering || !list.filter.is_empty() {
            let cursor = if list.filtering { "█" } else { "" };
            line.spans.push(Span::styled(
                format!("  /{}{cursor}", list.filter),
                theme::warn(),
            ));
        }
        line
    }
}

thread_local! {
    static SPINNER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn spinner() -> String {
    SPINNER.with(|s| s.borrow().clone())
}

/// A one-column list.
pub fn draw_list<T>(
    f: &mut Frame,
    area: Rect,
    list: &mut ListView<T>,
    col: &Column,
    line: impl Fn(&T) -> Line<'static>,
) {
    draw_table(
        f,
        area,
        list,
        col,
        Row::default(),
        &[Constraint::Fill(1)],
        |t| Row::new(vec![line(t)]),
    );
}

/// A list under its title line and a blank line, with an optional header row; scrolls so that
/// the selection stays visible. No frame: columns are apart by space or a line (design.md).
pub fn draw_table<T>(
    f: &mut Frame,
    area: Rect,
    list: &mut ListView<T>,
    col: &Column,
    header: Row<'static>,
    widths: &[Constraint],
    row: impl Fn(&T) -> Row<'static>,
) {
    let has_header = header != Row::default();
    let [title, _, inner] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(area);
    list.area = inner;
    list.header_rows = u16::from(has_header);
    f.render_widget(
        Paragraph::new(col.header(list, &spinner())),
        title.inner(Margin {
            horizontal: 2,
            vertical: 0,
        }),
    );
    if list.is_empty() {
        if !col.loading && !col.empty.is_empty() {
            f.render_widget(
                Paragraph::new(col.empty)
                    .style(theme::dim())
                    .wrap(Wrap { trim: true }),
                inner.inner(Margin {
                    horizontal: 2,
                    vertical: 0,
                }),
            );
        }
        return;
    }
    let body = inner.height.saturating_sub(u16::from(has_header)) as usize;
    list.scroll_to_selection(body);
    let rows: Vec<Row> = list
        .visible_items()
        .into_iter()
        .skip(list.offset)
        .take(body)
        .map(&row)
        .collect();
    // The cursor shows in the focused column only.
    let (cursor, mark) = if col.focused {
        (theme::selected(true), "▸ ")
    } else {
        (Style::default(), "  ")
    };
    let mut table = Table::new(rows, widths.to_vec())
        .row_highlight_style(cursor)
        .highlight_symbol(Span::styled(mark, theme::accent()))
        .highlight_spacing(HighlightSpacing::Always)
        .column_spacing(2);
    if has_header {
        table = table.header(header);
    }
    let mut state = TableState::default().with_selected(Some(list.cursor() - list.offset));
    let width = inner.width.saturating_sub(1);
    f.render_stateful_widget(table, Rect { width, ..inner }, &mut state);
    if list.len() > body {
        let mut sb = ScrollbarState::new(list.len().saturating_sub(body)).position(list.offset);
        f.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(None)
                .thumb_style(theme::dim()),
            inner,
            &mut sb,
        );
    }
}

/// Two columns apart by a line: the left one `percent` wide. Below 80 columns only the focused
/// one is shown.
pub fn two_columns(f: &mut Frame, area: Rect, percent: u16, focus_right: bool) -> (Rect, Rect) {
    if area.width < 80 {
        return if focus_right {
            (Rect::default(), area)
        } else {
            (area, Rect::default())
        };
    }
    let [left, line, right] = Layout::horizontal([
        Constraint::Percentage(percent),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let rule = vec![Line::from(Span::styled("│", theme::rule())); usize::from(line.height)];
    f.render_widget(Paragraph::new(rule), line);
    (
        left,
        Rect::new(
            right.x + 1,
            right.y,
            right.width.saturating_sub(1),
            right.height,
        ),
    )
}

/// A line in the middle of an empty area.
pub fn draw_placeholder(f: &mut Frame, area: Rect, text: Line<'static>) {
    let [mid] = Layout::vertical([Constraint::Length(1)])
        .flex(Flex::Center)
        .areas(area);
    f.render_widget(Paragraph::new(text.centered()), mid);
}

/// `★★★☆☆` for a rating of 3.
pub fn rating_stars(r: u8) -> String {
    let r = usize::from(r.min(5));
    format!("{}{}", "★".repeat(r), "☆".repeat(5 - r))
}

/// A name with the favourite mark.
pub fn with_star(name: String, starred: bool) -> Line<'static> {
    let mut v = vec![Span::raw(name)];
    if starred {
        v.push(Span::styled(" ♥", theme::accent()));
    }
    Line::from(v)
}

/// A song title with its rating; the favourite has a column of its own.
pub fn song_title(c: &Child) -> Line<'static> {
    let mut v = vec![Span::raw(c.title.clone())];
    if let Some(r) = c.user_rating.filter(|r| *r > 0) {
        v.push(Span::styled(format!(" {r}/5"), theme::dim()));
    }
    Line::from(v)
}

/// A library entry as one line. `detail` adds track numbers, years, artists and durations.
pub fn entry_line(e: &Entry, detail: bool) -> Line<'static> {
    let mut line = match e {
        Entry::Artist { name, .. } => Line::from(name.clone()),
        Entry::Folder { name, .. } => Line::from(format!("{name}/")),
        Entry::Genre { name, albums } => Line::from(vec![
            Span::raw(name.clone()),
            Span::styled(
                albums.map(|n| format!("  {n}")).unwrap_or_default(),
                theme::dim(),
            ),
        ]),
        Entry::Album {
            name, artist, year, ..
        } => {
            let mut v = vec![Span::raw(name.clone())];
            if detail {
                let mut extra = String::new();
                if let Some(y) = year {
                    extra.push_str(&format!(" ({y})"));
                }
                if !artist.is_empty() {
                    extra.push_str(&format!(" · {artist}"));
                }
                v.push(Span::styled(extra, theme::dim()));
            }
            Line::from(v)
        }
        Entry::Song(c) => {
            let mut v = Vec::new();
            if detail && let Some(t) = c.track {
                v.push(Span::styled(format!("{t:>2}. "), theme::dim()));
            }
            v.extend(song_title(c).spans);
            if detail {
                let mut extra = String::new();
                let artist = c.artist_name();
                if !artist.is_empty() {
                    extra.push_str(&format!(" · {artist}"));
                }
                if let Some(d) = c.duration {
                    extra.push_str(&format!(" · {}", fmt_time(f64::from(d))));
                }
                v.push(Span::styled(extra, theme::dim()));
            }
            Line::from(v)
        }
    };
    if e.starred() {
        line.spans.push(Span::styled(" ♥", theme::accent()));
    }
    line
}

/// Draw the whole screen: sections on top, the view, the player at the bottom (mockup p. 8).
pub fn draw(app: &mut App, f: &mut Frame) {
    let frames: Vec<char> = app.config.ui.spinner.chars().collect();
    let spin = if frames.is_empty() {
        String::new()
    } else {
        frames[app.spinner_frame % frames.len()].to_string()
    };
    SPINNER.with(|s| *s.borrow_mut() = spin.clone());

    let [tabs, rule1, main, rule2, player] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .areas(f.area().inner(Margin {
        horizontal: 1,
        vertical: 0,
    }));
    draw_tabs(app, f, tabs, &spin);
    for r in [rule1, rule2] {
        f.render_widget(
            Paragraph::new(Span::styled(
                "─".repeat(usize::from(r.width)),
                theme::rule(),
            )),
            r,
        );
    }
    let main = Rect {
        height: main.height.saturating_sub(1),
        y: main.y + 1,
        ..main
    };
    match app.view {
        View::Section(Section::Playlists) => pages::playlists::draw(app, f, main),
        View::Section(s) => pages::browser::draw(app, f, main, s),
        View::Queue => pages::queue::draw(app, f, main),
        View::Search => pages::search::draw(app, f, main),
        View::Lyrics => pages::lyrics::draw(app, f, main),
        View::Settings => pages::settings::draw(app, f, main),
    }
    draw_player(app, f, player);
    if app.overlay.is_some() {
        draw_overlay(app, f);
    }
}

/// The sections, numbered, and on the right the keys for search, commands and settings.
fn draw_tabs(app: &mut App, f: &mut Frame, area: Rect, spin: &str) {
    app.tab_areas.clear();
    let sections = app.sections();
    let current = match app.view {
        View::Section(s) => Some(s),
        _ => None,
    };
    let key = |a| app.keys.first_key(Context::Global, a);
    let mut right: Vec<Span> = Vec::new();
    if app.busy() > 0 || app.local_scanning {
        right.push(Span::styled(format!("{spin}  "), theme::accent()));
    }
    if !app.session.is_online() {
        right.push(Span::styled(
            format!("{}  ", t!("player.offline")),
            theme::warn(),
        ));
    }
    for (a, label) in [
        (Action::Search, t!("hint.search")),
        (Action::Palette, t!("hint.commands")),
        (Action::Settings, t!("hint.settings")),
    ] {
        let k = key(a);
        if !k.is_empty() {
            right.push(Span::styled(format!("{k} {label}  "), theme::dim()));
        }
    }
    if let Some(last) = right.last_mut() {
        last.content = last.content.trim_end().to_string().into();
    }
    let right = Line::from(right);
    let right_w = right.width() as u16;
    // Names while they fit, next to the keys if there is room; else numbers and the current
    // name.
    let label = |i: usize, s: Section, name: bool| {
        let text = if name {
            format!("{} {}", tab_key(i), crate::app::section_name(s))
        } else {
            tab_key(i)
        };
        if Some(s) == current {
            format!(" {text} ")
        } else {
            text
        }
    };
    let width = |name: bool| -> u16 {
        sections
            .iter()
            .enumerate()
            .map(|(i, s)| label(i, *s, name || Some(*s) == current).width() as u16 + 2)
            .sum()
    };
    let names = width(true) <= area.width;
    let room = width(names) + right_w < area.width;
    let mut spans = Vec::new();
    let mut x = area.x;
    for (i, s) in sections.iter().enumerate() {
        let text = label(i, *s, names || Some(*s) == current);
        let w = text.width() as u16;
        let style = if Some(*s) == current {
            theme::selected(true).add_modifier(Modifier::BOLD)
        } else {
            theme::dim()
        };
        app.tab_areas.push((*s, Rect::new(x, area.y, w, 1)));
        x += w + 2;
        spans.push(Span::styled(text, style));
        spans.push(Span::raw("  "));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
    if room {
        f.render_widget(Paragraph::new(right).alignment(Alignment::Right), area);
    }
}

/// The key of the `i`-th section: `1`–`9`, nothing after.
fn tab_key(i: usize) -> String {
    if i < 9 {
        (i + 1).to_string()
    } else {
        "·".into()
    }
}

/// The playing song, its progress, repeat and volume; below, the player's views or a message.
fn draw_player(app: &mut App, f: &mut Frame, area: Rect) {
    let [line1, line2] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let snap = &app.snap;
    let icon = match snap.state {
        PlayState::Playing => "▶",
        PlayState::Paused => "⏸",
        PlayState::Buffering => "…",
        PlayState::Stopped => "■",
    };
    let title = match &snap.current {
        Some(c) => {
            let t = &c.track;
            let mut v = vec![
                Span::styled(format!("{icon} "), theme::accent()),
                Span::styled(
                    t.title.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ];
            if !t.artist.is_empty() {
                v.push(Span::styled(format!(" · {}", t.artist), theme::dim()));
            }
            if t.starred {
                v.push(Span::styled(" ♥", theme::accent()));
            }
            Line::from(v)
        }
        None => Line::from(vec![
            Span::styled(format!("{icon} "), theme::dim()),
            Span::styled(t!("player.nothing"), theme::dim()),
        ]),
    };
    let (position, duration) = match snap.current {
        Some(_) => (snap.position, snap.duration),
        None => (0.0, None),
    };
    let dur = duration.unwrap_or(0.0);
    let ratio = if dur > 0.0 {
        (position / dur).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let time = format!(
        "{} / {}",
        fmt_time(position),
        duration.map(fmt_time).unwrap_or_else(|| "–:––".into())
    );
    let repeat = match snap.repeat {
        RepeatMode::Off => Span::styled("↻ ", theme::dim()),
        RepeatMode::All => Span::styled("↻ ", theme::accent()),
        RepeatMode::One => Span::styled("↻1", theme::accent()),
    };
    let flags = Line::from(vec![
        Span::raw(time),
        Span::raw("   "),
        repeat,
        Span::styled(
            format!("   {}", t!("player.volume", n = snap.volume)),
            theme::dim(),
        ),
    ]);
    let title_w = (title.width() as u16).min(area.width / 3);
    let [t, gauge, flags_area] = Layout::horizontal([
        Constraint::Length(title_w + 3),
        Constraint::Min(4),
        Constraint::Length(flags.width() as u16 + 3),
    ])
    .areas(line1);
    f.render_widget(Paragraph::new(title), t);
    app.progress_area = gauge;
    f.render_widget(
        LineGauge::default()
            .ratio(ratio)
            .filled_style(theme::accent())
            .unfilled_style(theme::rule())
            .label(""),
        gauge,
    );
    f.render_widget(
        Paragraph::new(flags).alignment(Alignment::Right),
        flags_area,
    );
    draw_hints(app, f, line2);
}

/// The views of the player and where the keys are, or the latest message.
fn draw_hints(app: &mut App, f: &mut Frame, area: Rect) {
    let line = match &app.status {
        Some(s) => Line::from(Span::styled(
            s.text.clone(),
            if s.error {
                theme::error()
            } else {
                Style::default()
            },
        )),
        None => {
            let mut v = Vec::new();
            for (a, label) in [
                (Action::Queue, t!("hint.queue")),
                (Action::Lyrics, t!("hint.lyrics")),
                (Action::Help, t!("hint.help")),
            ] {
                let k = app.keys.first_key(Context::Global, a);
                if !k.is_empty() {
                    v.push(Span::styled(format!("{k} {label}     "), theme::dim()));
                }
            }
            Line::from(v)
        }
    };
    f.render_widget(Paragraph::new(line), area);
}

/// A window above the page: cleared, framed; the area inside.
fn framed(f: &mut Frame, area: Rect) -> Rect {
    f.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::accent());
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [r] = Layout::horizontal([Constraint::Length(w.min(area.width))])
        .flex(Flex::Center)
        .areas(area);
    let [r] = Layout::vertical([Constraint::Length(h.min(area.height))])
        .flex(Flex::Center)
        .areas(r);
    r
}

fn draw_overlay(app: &mut App, f: &mut Frame) {
    let screen = f.area();
    let contexts = app.contexts();
    let current_profile = app.session.profile_name().to_string();
    if let Some(Overlay::Equalizer { row }) = app.overlay {
        let (w, h) = crate::pages::equalizer::SIZE;
        crate::pages::equalizer::draw(app, f, centered(screen, w, h), row);
        return;
    }
    match &mut app.overlay {
        Some(Overlay::Help { scroll }) => {
            let mut lines = Vec::new();
            let mut last: Option<Context> = None;
            for (ctx, keys, help) in app.keys.help_rows() {
                if last != Some(ctx) {
                    if last.is_some() {
                        lines.push(Line::from(""));
                    }
                    lines.push(Line::from(Span::styled(ctx.title(), theme::header())));
                    last = Some(ctx);
                }
                lines.push(Line::from(vec![
                    Span::styled(format!("  {keys:<18}"), theme::accent()),
                    Span::raw(help),
                ]));
            }
            let area = centered(screen, 72, screen.height.saturating_sub(4));
            let max = (lines.len() as u16).saturating_sub(area.height.saturating_sub(2));
            *scroll = (*scroll).min(max);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(lines).scroll((*scroll, 0)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::accent())
                        .title(format!(" {} ", t!("help.title")))
                        .title_bottom(
                            Line::from(format!(" {} ", t!("help.footer"))).right_aligned(),
                        ),
                ),
                area,
            );
        }
        Some(Overlay::Prompt { title, input, .. }) => {
            let area = centered(screen, 60, 3);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::raw(input.clone()),
                    Span::styled("█", theme::accent()),
                ]))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::accent())
                        .title(format!(" {title} "))
                        .title_bottom(
                            Line::from(format!(" {} ", t!("prompt.footer"))).right_aligned(),
                        ),
                ),
                area,
            );
        }
        Some(Overlay::Confirm { text, .. }) => {
            let area = centered(screen, 60, 4);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(text.clone())
                    .wrap(Wrap { trim: true })
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .border_style(theme::warn())
                            .title(format!(" {} ", t!("confirm.title")))
                            .title_bottom(
                                Line::from(format!(" {} ", t!("confirm.footer"))).right_aligned(),
                            ),
                    ),
                area,
            );
        }
        Some(Overlay::PlaylistPicker { songs, list }) => {
            let area = framed(f, centered(screen, 50, 18));
            let title = t!("picker.title", n = songs.len());
            draw_list(
                f,
                area,
                list,
                &Column {
                    title: title.into(),
                    focused: true,
                    loading: false,
                    empty: "",
                },
                |p| match p {
                    PickerItem::New => Line::from(Span::styled(t!("picker.new"), theme::accent())),
                    PickerItem::Existing(p) => Line::from(p.name.clone()),
                },
            );
        }
        Some(Overlay::Palette { input, list }) => {
            let h = (list.len() as u16 + 7).clamp(10, 24);
            let area = centered(screen, 76, h);
            f.render_widget(Clear, area);
            let [inp, rest] =
                Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(":", theme::accent()),
                    Span::raw(input.clone()),
                    Span::styled("█", theme::accent()),
                ]))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::accent())
                        .title(format!(" {} ", t!("palette.title")))
                        .title_bottom(
                            Line::from(format!(" {} ", t!("palette.footer"))).right_aligned(),
                        ),
                ),
                inp,
            );
            let rest = framed(f, rest);
            draw_table(
                f,
                rest,
                list,
                &Column {
                    title: crate::palette::title(&contexts).into(),
                    focused: true,
                    loading: false,
                    empty: t!("palette.nothing"),
                },
                Row::default(),
                &[Constraint::Fill(1), Constraint::Length(16)],
                |i| {
                    let label = match &i.kind {
                        ItemKind::Action(_) => Line::from(i.label.clone()),
                        ItemKind::Command(c) => Line::from(vec![
                            Span::styled(format!("{c} "), theme::accent()),
                            Span::styled(i.label.clone(), theme::dim()),
                        ]),
                    };
                    Row::new(vec![
                        Cell::from(label),
                        Cell::from(Span::styled(i.keys.clone(), theme::dim())),
                    ])
                },
            );
        }
        Some(Overlay::Rate { name, .. }) => {
            let area = centered(screen, 60, 4);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(t!("rate.text"))
                    .wrap(Wrap { trim: true })
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .border_style(theme::accent())
                            .title(format!(" {} ", t!("rate.title", name = name))),
                    ),
                area,
            );
        }
        Some(Overlay::ProfilePicker { list }) => {
            let h = (list.len() as u16 + 4).clamp(6, 18);
            let area = framed(f, centered(screen, 50, h));
            draw_list(
                f,
                area,
                list,
                &Column {
                    title: t!("profile.title").into(),
                    focused: true,
                    loading: false,
                    empty: "",
                },
                |p| {
                    if *p == current_profile {
                        Line::from(vec![
                            Span::raw(p.clone()),
                            Span::styled(" ●", theme::accent()),
                        ])
                    } else {
                        Line::from(p.clone())
                    }
                },
            );
        }
        Some(Overlay::Equalizer { .. }) | None => {}
    }
}
