// SPDX-License-Identifier: GPL-3.0-only
//! What happened, for finding out what went wrong: the events `tracing` logs ([`layer`]), a [`Journal`] of the
//! recent ones that natively also keeps them in a file across restarts, and the [`report`] users export for the
//! developer from the settings.

use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Lines a journal keeps in memory.
pub const MAX_LINES: usize = 2000;
/// Bytes of a journal file before it is moved aside to `<name>.1` and a new one begins.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_FILE_BYTES: u64 = 512 << 10;
/// Bytes of one message at most (a long error chain, a stack trace).
const MAX_MESSAGE: usize = 8 << 10;

/// One logged event.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Line {
    /// Milliseconds since 1970, UTC.
    pub time: u64,
    #[serde(with = "level")]
    pub level: Level,
    pub target: String,
    pub message: String,
}

impl Line {
    /// A line logged now; a message longer than [`MAX_MESSAGE`] bytes is cut.
    pub fn now(level: Level, target: impl Into<String>, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if message.len() > MAX_MESSAGE {
            let mut end = MAX_MESSAGE;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
            message.push('…');
        }
        Self {
            time: now_ms(),
            level,
            target: target.into(),
            message,
        }
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:5} {}: {}",
            format_time(self.time),
            self.level,
            self.target,
            self.message
        )
    }
}

mod level {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use tracing::Level;

    pub fn serialize<S: Serializer>(l: &Level, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(l.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Level, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// Milliseconds since 1970, UTC.
pub fn now_ms() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `ms` since 1970 as `2026-11-30 15:04:05.123` (UTC).
pub fn format_time(ms: u64) -> String {
    let secs = ms / 1000;
    let rest = secs % 86_400;
    // Howard Hinnant's `civil_from_days`.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60,
        ms % 1000
    )
}

/// The recent lines, at most [`MAX_LINES`], and natively a file that keeps them across restarts
/// ([`Journal::with_file`]). A line that comes again right after itself is only counted: one line says how often.
#[derive(Debug, Default)]
pub struct Journal {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    lines: VecDeque<Line>,
    /// Lines pushed so far.
    count: u64,
    /// The last line kept, and how often it came again right after.
    last: Option<(Line, u64)>,
    #[cfg(not(target_arch = "wasm32"))]
    file: Option<file::JournalFile>,
}

impl Journal {
    /// A journal that also appends its lines to `path`, which is moved aside to `<path>.1` once it holds
    /// [`MAX_FILE_BYTES`]. If the file cannot be opened, the lines stay in memory only.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_file(path: impl Into<std::path::PathBuf>) -> Self {
        let journal = Self::default();
        journal.inner().file = file::JournalFile::open(path.into());
        journal
    }

    pub fn push(&self, line: Line) {
        let mut guard = self.inner();
        let inner = &mut *guard;
        inner.count += 1;
        let again = match &mut inner.last {
            Some((last, times))
                if (last.level, &last.target, &last.message)
                    == (line.level, &line.target, &line.message) =>
            {
                *times += 1;
                Some((again(last, *times, line.time), *times))
            }
            _ => None,
        };
        // In memory the count stands right after the line and grows; the file gets it once the run ends.
        if let Some((again, times)) = again {
            if times > 1 {
                inner.lines.pop_back();
            }
            inner.keep(again);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = &mut inner.file {
            if let (Some((_, 1..)), Some(again)) = (&inner.last, inner.lines.back()) {
                f.append(again);
            }
            f.append(&line);
        }
        inner.last = Some((line.clone(), 0));
        inner.keep(line);
    }

    /// The file it writes, if it has one.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn file(&self) -> Option<std::path::PathBuf> {
        self.inner().file.as_ref().map(|f| f.path.clone())
    }

    /// A count that changes with every new line.
    pub fn generation(&self) -> u64 {
        self.inner().count
    }

    /// The lines in memory, oldest first.
    pub fn lines(&self) -> Vec<Line> {
        self.inner().lines.iter().cloned().collect()
    }

    /// Everything it holds as text, oldest first: with a file, the file and the one before it (so earlier runs
    /// too), otherwise the lines in memory.
    pub fn text(&self) -> String {
        let inner = self.inner();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = &inner.file {
            let mut text = f.text();
            if let (Some((_, 1..)), Some(again)) = (&inner.last, inner.lines.back()) {
                let _ = writeln!(text, "{again}");
            }
            return text;
        }
        inner.lines.iter().fold(String::new(), |mut out, l| {
            let _ = writeln!(out, "{l}");
            out
        })
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn keep(&mut self, line: Line) {
        if self.lines.len() >= MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
}

/// The line that says `line` came `times` more times, the last at `time`.
fn again(line: &Line, times: u64, time: u64) -> Line {
    Line {
        time,
        level: line.level,
        target: line.target.clone(),
        message: format!(
            "… the same {times} more time{}",
            if times == 1 { "" } else { "s" }
        ),
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod file {
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::path::{Path, PathBuf};

    use super::{Line, MAX_FILE_BYTES};

    #[derive(Debug)]
    pub(super) struct JournalFile {
        pub(super) path: PathBuf,
        file: File,
        size: u64,
    }

    impl JournalFile {
        pub(super) fn open(path: PathBuf) -> Option<Self> {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok()?;
            let size = file.metadata().map_or(0, |m| m.len());
            Some(Self { path, file, size })
        }

        fn older(&self) -> PathBuf {
            let mut name = self.path.as_os_str().to_owned();
            name.push(".1");
            name.into()
        }

        pub(super) fn append(&mut self, line: &Line) {
            if self.size >= MAX_FILE_BYTES {
                let _ = std::fs::rename(&self.path, self.older());
                if let Some(fresh) = Self::open(self.path.clone()) {
                    *self = fresh;
                }
            }
            let text = format!("{line}\n");
            if self.file.write_all(text.as_bytes()).is_ok() {
                self.size += text.len() as u64;
            }
        }

        pub(super) fn text(&self) -> String {
            tail(&self.older()) + &tail(&self.path)
        }
    }

    /// The last [`MAX_FILE_BYTES`] of the file at `path` (from the first full line), or nothing.
    fn tail(path: &Path) -> String {
        let Ok(mut f) = File::open(path) else {
            return String::new();
        };
        let size = f.metadata().map_or(0, |m| m.len());
        let start = size.saturating_sub(MAX_FILE_BYTES);
        let mut bytes = Vec::new();
        if f.seek(SeekFrom::Start(start)).is_err()
            || f.take(MAX_FILE_BYTES).read_to_end(&mut bytes).is_err()
        {
            return String::new();
        }
        let text = String::from_utf8_lossy(&bytes);
        match (start, text.find('\n')) {
            (0, _) | (_, None) => text.into_owned(),
            (_, Some(nl)) => text[nl + 1..].to_owned(),
        }
    }
}

/// A `tracing` layer that hands every event to `sink` as a [`Line`]. Events of the `log` crate (wgpu, lactea,
/// symphonia) keep their own target, without the `log.*` fields `tracing-log` adds.
pub fn layer<F: Fn(Line) + Send + Sync + 'static>(sink: F) -> Sink<F> {
    Sink(sink)
}

/// The layer of [`layer`].
pub struct Sink<F>(F);

impl<F> fmt::Debug for Sink<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sink")
    }
}

impl<S: Subscriber, F: Fn(Line) + Send + Sync + 'static> Layer<S> for Sink<F> {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut message = Message::default();
        event.record(&mut message);
        let meta = event.metadata();
        let target = message.target.as_deref().unwrap_or(meta.target());
        (self.0)(Line::now(*meta.level(), target, message.text));
    }
}

#[derive(Default)]
struct Message {
    text: String,
    /// `log.target` of an event of the `log` crate.
    target: Option<String>,
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            "message" => {
                let _ = write!(self.text, "{value:?}");
            }
            name if name.starts_with("log.") => {}
            name => {
                let _ = write!(self.text, " {name}={value:?}");
            }
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.text.push_str(value),
            "log.target" => self.target = Some(value.to_owned()),
            name if name.starts_with("log.") => {}
            name => {
                let _ = write!(self.text, " {name}={value}");
            }
        }
    }
}

/// The server for a report: `Navidrome 0.58.0, API 1.16.1, OpenSubsonic`.
pub fn server(info: &infrasonic_subsonic::ServerInfo) -> String {
    format!(
        "{} {}, API {}{}",
        info.server_type.as_deref().unwrap_or("Subsonic"),
        info.server_version.as_deref().unwrap_or_default(),
        info.version,
        if info.open_subsonic {
            ", OpenSubsonic"
        } else {
            ""
        }
    )
}

/// The report users export for the developer: when it was made, `about` (the app, the device and the settings that
/// matter, a `name: value` per line), then each section under its title. With `anonymous`, every path in it is
/// replaced ([`anonymize`]), so that it shows no file names, folders or user names.
pub fn report(about: &str, sections: &[(&str, &str)], anonymous: bool) -> String {
    let mut body = about.trim_end().to_owned();
    if anonymous {
        body.push_str("\nFile names: anonymized");
    }
    body.push('\n');
    for (title, text) in sections {
        let _ = write!(body, "\n== {title} ==\n{}\n", text.trim_end());
    }
    if anonymous {
        body = anonymize(&body);
    }
    format!(
        "infrasonic error report, {} UTC\n\n{body}",
        format_time(now_ms())
    )
}

/// `text` with each path (`/home/…`, `~/…`, `C:\…`, `\\server\…`, `content://…`, `file://…`) replaced by
/// `<path 1>`, `<path 2>` and so on, with its extension kept: `<path 1>.mp3`. The same path gets the same number, so that the report still
/// tells which lines are about the same file. A path ends at a quote, a bracket, `: ` or `, `, or after its file
/// name with an extension; without one, at those marks or the end of the line, taking the words up to there.
pub fn anonymize(text: &str) -> String {
    let mut numbers: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut rest = line;
        while let Some(start) = path_start(rest) {
            let path = path_at(&rest[start..]);
            let next = numbers.len() + 1;
            let n = *numbers.entry(path).or_insert(next);
            out.push_str(&rest[..start]);
            let _ = write!(out, "<path {n}>{}", extension(path));
            rest = &rest[start + path.len()..];
        }
        out.push_str(rest);
    }
    out
}

/// Where the first path in `line` starts: after the start or one of the marks before a path.
fn path_start(line: &str) -> Option<usize> {
    let mut before = None;
    for (i, c) in line.char_indices() {
        let free = before.is_none_or(|b: char| b.is_whitespace() || "([{<\"'=,".contains(b));
        before = Some(c);
        if !free {
            continue;
        }
        let rest = &line[i..];
        let mut chars = rest.chars();
        let (second, third) = (chars.next().and(chars.next()), chars.next());
        let starts = match c {
            '/' => second.is_some_and(|c| !c.is_whitespace()),
            '~' => second == Some('/'),
            // `\\server\share` and Windows' verbatim `\\?\C:\`.
            '\\' => second == Some('\\'),
            c if c.is_ascii_alphabetic() => {
                (second == Some(':') && matches!(third, Some('\\' | '/')))
                    || rest.starts_with("content://")
                    || rest.starts_with("file://")
            }
            _ => false,
        };
        if starts {
            return Some(i);
        }
    }
    None
}

/// The path at the start of `s`, up to where [`anonymize`] says it ends.
fn path_at(s: &str) -> &str {
    let mut end = s.len();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        let stop = "\"'`()[]{}<>|;\t\r\n".contains(c)
            || (matches!(c, ':' | ',') && next.is_none_or(char::is_whitespace));
        if stop {
            end = i;
            break;
        }
    }
    let path = s[..end].trim_end().trim_end_matches('.');
    // With spaces, it ends after the first word with an extension that no folder follows: `/a/b c.mp3 in 3 ms`,
    // `/a/St.Louis Blues/x.mp3`, but `/a/x.mp3` of `/a/x.mp3 and /b/y.mp3`.
    let words: Vec<&str> = path.split(' ').collect();
    let folders_until = words
        .iter()
        .rposition(|w| {
            w.char_indices()
                .any(|(i, c)| i > 0 && matches!(c, '/' | '\\'))
        })
        .unwrap_or(0);
    let end = words
        .iter()
        .enumerate()
        .skip(folders_until)
        .find(|(_, w)| !extension(w).is_empty())
        .map_or(path.len(), |(k, w)| {
            words[..k].iter().map(|w| w.len() + 1).sum::<usize>() + w.len()
        });
    if end == 0 { &s[..1] } else { &path[..end] }
}

/// The extension of the file `path` names, with its dot (`.mp3`), or nothing.
fn extension(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 && (2..=6).contains(&(name.len() - dot)) => {
            let ext = &name[dot..];
            if ext[1..].bytes().all(|b| b.is_ascii_alphanumeric()) {
                ext
            } else {
                ""
            }
        }
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    fn line(message: &str) -> Line {
        Line::now(Level::WARN, "test", message)
    }

    #[test]
    fn times_are_utc_dates() {
        assert_eq!(format_time(0), "1970-01-01 00:00:00.000");
        assert_eq!(format_time(951_782_400_000), "2000-02-29 00:00:00.000");
        assert_eq!(format_time(1_796_051_045_123), "2026-11-30 15:04:05.123");
    }

    #[test]
    fn the_journal_keeps_the_newest_lines() {
        let j = Journal::default();
        for i in 0..MAX_LINES + 5 {
            j.push(line(&i.to_string()));
        }
        let lines = j.lines();
        assert_eq!(lines.len(), MAX_LINES);
        assert_eq!(lines[0].message, "5");
        assert_eq!(j.generation(), (MAX_LINES + 5) as u64);
        assert!(
            j.text()
                .ends_with(&format!("WARN  test: {}\n", MAX_LINES + 4))
        );
    }

    #[test]
    fn long_messages_are_cut() {
        let l = line(&"ä".repeat(MAX_MESSAGE));
        assert!(l.message.len() <= MAX_MESSAGE + '…'.len_utf8());
        assert!(l.message.ends_with('…'));
    }

    #[test]
    fn the_file_outlives_the_journal_and_is_moved_aside_when_full() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("logs/infrasonic.log");
        Journal::with_file(&path).push(line("from the run before"));
        let j = Journal::with_file(&path);
        assert_eq!(j.file(), Some(path.clone()));
        j.push(line("this run"));
        let text = j.text();
        assert!(text.contains("from the run before") && text.contains("this run"));
        assert!(j.lines().len() == 1, "memory holds this run only");

        let filler = "x".repeat(1000);
        for i in 0..(MAX_FILE_BYTES / 1000) * 3 {
            j.push(line(&format!("{i} {filler}")));
        }
        j.push(line("the newest"));
        let size = |p: &std::path::Path| std::fs::metadata(p).map_or(0, |m| m.len());
        assert!(size(&path) <= MAX_FILE_BYTES + 2000);
        assert!(size(&dir.path().join("logs/infrasonic.log.1")) > 0);
        let text = j.text();
        assert!(!text.contains("from the run before"), "the oldest went");
        assert!(text.ends_with("the newest\n"));
        assert!(text.len() as u64 <= 2 * MAX_FILE_BYTES);
        assert!(
            text.lines().all(|l| l.starts_with("20")),
            "whole lines only"
        );
    }

    #[test]
    fn the_layer_turns_events_into_lines() {
        let journal = Arc::new(Journal::default());
        let sink = Arc::clone(&journal);
        let subscriber = tracing_subscriber::registry().with(layer(move |l| sink.push(l)));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(target: "infrasonic::http", id = 7, "could not download {}", "x");
        });
        let lines = journal.lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].level, Level::WARN);
        assert_eq!(lines[0].target, "infrasonic::http");
        assert_eq!(lines[0].message, "could not download x id=7");
        let json = serde_json::to_string(&lines[0]).expect("json");
        assert!(json.contains("\"WARN\""));
        assert_eq!(
            serde_json::from_str::<Line>(&json).ok().as_ref(),
            Some(&lines[0])
        );
    }

    #[test]
    fn events_of_the_log_crate_keep_their_target() {
        let journal = Arc::new(Journal::default());
        let sink = Arc::clone(&journal);
        let subscriber = tracing_subscriber::registry().with(layer(move |l| sink.push(l)));
        tracing::subscriber::with_default(subscriber, || {
            tracing::event!(
                target: "log",
                Level::ERROR,
                log.target = "wgpu_hal::gles::adapter",
                log.module_path = "wgpu_hal::gles::adapter",
                log.file = "src/gles/adapter.rs",
                log.line = 1416u32,
                "Fake map"
            );
        });
        let lines = journal.lines();
        assert_eq!(lines[0].target, "wgpu_hal::gles::adapter");
        assert_eq!(lines[0].message, "Fake map");
    }

    #[test]
    fn a_line_that_comes_again_is_counted() {
        let dir = tempfile::tempdir().expect("dir");
        let j = Journal::with_file(dir.path().join("infrasonic.log"));
        j.push(line("start"));
        for _ in 0..700 {
            j.push(line("Fake map"));
        }
        assert_eq!(j.lines().len(), 3);
        assert!(
            j.text().ends_with(": … the same 699 more times\n"),
            "{}",
            j.text()
        );

        j.push(line("Fake map"));
        j.push(line("then this"));
        j.push(line("Fake map"));
        j.push(line("Fake map"));
        let messages: Vec<_> = j.lines().into_iter().map(|l| l.message).collect();
        assert_eq!(
            messages,
            [
                "start",
                "Fake map",
                "… the same 700 more times",
                "then this",
                "Fake map",
                "… the same 1 more time"
            ]
        );
        assert_eq!(j.generation(), 705);
        let text = j.text();
        let file: Vec<_> = text
            .lines()
            .map(|l| l.split_once(": ").map_or(l, |(_, m)| m))
            .collect();
        assert_eq!(file, messages);
    }

    #[test]
    fn a_report_has_its_sections_under_titles() {
        let r = report(
            "App: infrasonic\n",
            &[("Log", "a\nb\n"), ("Empty", "")],
            false,
        );
        assert!(r.starts_with("infrasonic error report, 20"));
        assert!(r.contains("\n\nApp: infrasonic\n\n== Log ==\na\nb\n\n== Empty ==\n\n"));
    }

    #[test]
    fn an_anonymous_report_shows_no_paths() {
        let log = "2026-12-14 20:35:31.123 WARN  infrasonic_library::index: cannot read the tags of \
                   /Users/fiona/Music/Mr. Brown/01 Song.mp3: failed to parse Mpeg file\n";
        let r = report(
            "App: infrasonic\nSystem: macos aarch64\n",
            &[("Log", log)],
            true,
        );
        assert!(r.starts_with("infrasonic error report, 20"));
        assert!(r.contains("App: infrasonic\nSystem: macos aarch64\nFile names: anonymized\n"));
        assert!(
            r.contains("index: cannot read the tags of <path 1>.mp3: failed to parse Mpeg file\n"),
            "{r}"
        );
        assert!(!r.contains("fiona") && !r.contains("Song"));
    }

    #[test]
    fn paths_are_numbered_and_keep_their_extension() {
        let cases = [
            ("open /a/b c.flac: gone", "open <path 1>.flac: gone"),
            ("loaded /a/b c.milk in 3 ms", "loaded <path 1>.milk in 3 ms"),
            ("dir /Music/Some Folder", "dir <path 1>"),
            (
                "dir \"/Music/x\" and '~/y.ogg', ok",
                "dir \"<path 1>\" and '<path 2>.ogg', ok",
            ),
            (
                r"cannot open C:\Users\f\Music\a.opus (os error 2)",
                "cannot open <path 1>.opus (os error 2)",
            ),
            (
                "content://com.android.externalstorage.documents/tree/primary%3AMusic/document/primary%3AMusic%2FA.mp3: bad",
                "<path 1>.mp3: bad",
            ),
            (
                "file:///home/f/x.wav, /home/f/x.wav",
                "<path 1>.wav, <path 2>.wav",
            ),
            (
                "a /x.mp3 b /y.mp3 c /x.mp3",
                "a <path 1>.mp3 b <path 2>.mp3 c <path 1>.mp3",
            ),
            ("/M/St.Louis Blues/x.mp3 read", "<path 1>.mp3 read"),
            ("path=/var/lib/a.lrc", "path=<path 1>.lrc"),
            (
                r"of \\?\D:\a\testdata\local/Loose/x.mp3: bad",
                "of <path 1>.mp3: bad",
            ),
            (r"open \\nas\Music\b.flac", "open <path 1>.flac"),
            (
                "log /home/f/.local/state/infrasonic.log.",
                "log <path 1>.log.",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(anonymize(text), expected, "{text}");
        }
    }

    #[test]
    fn what_is_no_path_stays() {
        for text in [
            "https://music.example.org/rest/ping.view?u=x: 404",
            "Streaming: 320 kbit/s opus, I/O error, 1 / 2",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36",
            "2026-12-14 20:35:31.123 INFO  infrasonic_core::session: Navidrome 0.58.0, API 1.16.1",
            "preset Foo - Bar.milk ran at 30 fps",
            "/",
        ] {
            assert_eq!(anonymize(text), text);
        }
    }
}
