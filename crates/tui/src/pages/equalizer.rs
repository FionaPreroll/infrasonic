// SPDX-License-Identifier: GPL-3.0-only
//! The equalizer (PLAY-eq), over any page with `E`: the preamp and the ten bands of the engine
//! as bars around 0 dB, the presets of `core::comfort`. Every change is heard at once and saved
//! in `[equalizer]` of `config.toml`.

use crossterm::event::{KeyCode, KeyEvent};
use infrasonic_core::comfort::{EQ_MAX_DB, EQ_PRESETS};
use infrasonic_core::config::EqualizerConfig;
use infrasonic_core::engine::Command;
use infrasonic_core::engine::eq::BANDS;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::app::{App, Overlay};
use crate::t;
use crate::theme;

/// Rows: the preamp, then the bands.
const ROWS: usize = 1 + BANDS.len();
/// Cells of a bar on each side of 0 dB: two per dB.
const HALF: usize = 2 * EQ_MAX_DB as usize;

/// The id of the preset the gains are, if any.
pub fn preset_of(gains: &[f32]) -> Option<&'static str> {
    EQ_PRESETS
        .iter()
        .find(|(_, g)| g.as_slice() == gains)
        .map(|(id, _)| *id)
}

fn preset_name(id: Option<&str>) -> &'static str {
    match id {
        Some(id) => crate::i18n::tr_dyn(&format!("equalizer.{id}")),
        None => t!("equalizer.custom"),
    }
}

/// `31 Hz`, `1 kHz`.
fn band_label(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{} kHz", hz / 1000.0)
    } else {
        format!("{hz} Hz")
    }
}

impl App {
    pub fn open_equalizer(&mut self) {
        self.overlay = Some(Overlay::Equalizer { row: 0 });
    }

    pub fn equalizer_key(&mut self, k: KeyEvent, row: usize) {
        let eq = &mut self.config.equalizer;
        fn gain(eq: &mut EqualizerConfig, row: usize) -> &mut f32 {
            match row {
                0 => &mut eq.preamp_db,
                r => &mut eq.gains_db[r - 1],
            }
        }
        match k.code {
            KeyCode::Esc | KeyCode::Char('E') => {
                self.overlay = None;
                return;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.overlay = Some(Overlay::Equalizer {
                    row: row.saturating_sub(1),
                });
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.overlay = Some(Overlay::Equalizer {
                    row: (row + 1).min(ROWS - 1),
                });
                return;
            }
            KeyCode::Char(' ') | KeyCode::Enter => eq.on = !eq.on,
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Right | KeyCode::Char('l') => {
                let by = if matches!(k.code, KeyCode::Left | KeyCode::Char('h')) {
                    -1.0
                } else {
                    1.0
                };
                let g = gain(eq, row);
                *g = (g.round() + by).clamp(-EQ_MAX_DB, EQ_MAX_DB);
                eq.on = true;
            }
            KeyCode::Char('0') => {
                *gain(eq, row) = 0.0;
                eq.on = true;
            }
            KeyCode::Char('[') | KeyCode::Char(']') => {
                let n = EQ_PRESETS.len();
                let next = match preset_of(&eq.gains_db) {
                    Some(id) => {
                        let i = EQ_PRESETS.iter().position(|(p, _)| *p == id).unwrap_or(0);
                        if k.code == KeyCode::Char(']') {
                            (i + 1) % n
                        } else {
                            (i + n - 1) % n
                        }
                    }
                    None => 0,
                };
                eq.gains_db = EQ_PRESETS[next].1.to_vec();
                eq.on = true;
            }
            // The player's keys still work, such as play and pause.
            _ => {
                if let Some(a) = self.keys.lookup(&k, &[crate::keys::Context::Global]) {
                    self.action(a);
                }
                return;
            }
        }
        self.send(Command::SetEqualizer(self.config.equalizer.engine()));
        self.save_config();
    }
}

/// One row: its name, the bar around 0 dB and the value.
fn row_line(name: &str, db: f32, selected: bool, on: bool) -> Line<'static> {
    let cells = ((2.0 * db.abs()).round() as usize).min(HALF);
    let fill = if on { theme::accent() } else { theme::dim() };
    let (left, right) = if db < 0.0 { (cells, 0) } else { (0, cells) };
    let marker = if selected {
        Span::styled("▸ ", theme::accent())
    } else {
        Span::raw("  ")
    };
    let label = if selected {
        Span::styled(
            format!("{name:<8}"),
            ratatui::style::Style::default().add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw(format!("{name:<8}"))
    };
    Line::from(vec![
        marker,
        label,
        Span::styled("─".repeat(HALF - left), theme::dim()),
        Span::styled("━".repeat(left), fill),
        Span::styled("│", theme::dim()),
        Span::styled("━".repeat(right), fill),
        Span::styled("─".repeat(HALF - right), theme::dim()),
        Span::raw(format!("  {db:+5.1} dB")),
    ])
}

pub fn draw(app: &App, f: &mut Frame, area: Rect, row: usize) {
    let eq = &app.config.equalizer;
    let (state, state_style) = if eq.on {
        (format!("● {}", t!("equalizer.on")), theme::accent())
    } else {
        (format!("○ {}", t!("equalizer.off")), theme::dim())
    };
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!("  {state:<10}"), state_style),
            Span::styled(format!("{}  ", t!("equalizer.preset")), theme::dim()),
            Span::raw(preset_name(preset_of(&eq.gains_db))),
        ]),
        Line::from(""),
        row_line(t!("equalizer.preamp"), eq.preamp_db, row == 0, eq.on),
    ];
    for (i, (hz, db)) in BANDS.iter().zip(&eq.gains_db).enumerate() {
        lines.push(row_line(&band_label(*hz), *db, row == i + 1, eq.on));
    }
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme::accent())
                .title(format!(" {} ", t!("equalizer.title")))
                .title_bottom(
                    Line::styled(format!(" {} ", t!("equalizer.keys")), theme::dim())
                        .right_aligned(),
                ),
        ),
        area,
    );
}

/// The size of the box.
pub const SIZE: (u16, u16) = (
    2 + 2 + 8 + 2 * HALF as u16 + 1 + 10 + 2,
    2 + 2 + ROWS as u16,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_presets() {
        assert_eq!(preset_of(&[0.0; 10]), Some("flat"));
        assert_eq!(preset_of(&EQ_PRESETS[7].1), Some(EQ_PRESETS[7].0));
        assert_eq!(preset_of(&[1.0; 10]), None);
        for (id, _) in EQ_PRESETS {
            assert_ne!(preset_name(Some(id)), format!("equalizer.{id}"), "{id}");
        }
    }

    #[test]
    fn labels_the_bands() {
        assert_eq!(band_label(31.0), "31 Hz");
        assert_eq!(band_label(1000.0), "1 kHz");
        assert_eq!(band_label(16000.0), "16 kHz");
    }
}
