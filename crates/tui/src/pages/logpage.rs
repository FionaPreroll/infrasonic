// SPDX-License-Identifier: GPL-3.0-only
//! The log, in Settings › Troubleshooting (NAV-settings).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use tracing::Level;

use infrasonic_core::diagnostics::format_time;

use crate::list::{Filterable, ListView};
use crate::logging::{LogBuffer, LogLine};
use crate::t;
use crate::theme;
use crate::ui::{self, Column};

impl Filterable for LogLine {
    fn filter_text(&self) -> String {
        format!("{} {} {}", self.level, self.target, self.message)
    }
}

#[derive(Debug)]
pub struct LogPage {
    pub buffer: LogBuffer,
    generation: u64,
    pub list: ListView<LogLine>,
}

impl LogPage {
    pub fn new(buffer: LogBuffer) -> Self {
        Self {
            buffer,
            generation: u64::MAX,
            list: ListView::default(),
        }
    }

    /// Pull new lines; stays at the end if it was there.
    pub fn sync(&mut self) {
        let g = self.buffer.generation();
        if g == self.generation {
            return;
        }
        self.generation = g;
        let at_end = self.list.cursor() + 1 >= self.list.len();
        self.list.set_items(self.buffer.lines());
        if at_end {
            self.list.bottom();
        }
    }
}

pub fn draw(page: &mut LogPage, f: &mut Frame, area: Rect, title: Line<'static>, focused: bool) {
    page.sync();
    ui::draw_list(
        f,
        area,
        &mut page.list,
        &Column {
            title,
            focused,
            loading: false,
            empty: t!("log.empty"),
        },
        |l| {
            let style = match l.level {
                Level::ERROR => theme::error(),
                Level::WARN => theme::warn(),
                Level::INFO => ratatui::style::Style::default(),
                _ => theme::dim(),
            };
            // The time of day, UTC.
            let time = format_time(l.time);
            Line::from(vec![
                Span::styled(format!("{} ", &time[11..19]), theme::dim()),
                Span::styled(format!("{:5} ", l.level), style),
                Span::styled(l.message.clone(), style),
            ])
        },
    );
}
