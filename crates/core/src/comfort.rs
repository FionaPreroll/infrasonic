// SPDX-License-Identifier: GPL-3.0-only
//! Comforts of playback that every player offers the same way: spoken-word detection with its
//! own speed, the speeds to pick from, the sleep timer and the equalizer presets. Where long
//! tracks were left is in [`crate::resume`].

/// Speeds offered in the player.
pub const SPEEDS: [f32; 9] = [0.75, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// Whether a song is spoken word: a podcast episode, an audio book, or simply long, that is at
/// least `long_minutes` minutes (15 when 0). Spoken word has a speed of its own
/// ([`crate::settings::Playback::speed_spoken`]).
pub fn is_spoken(
    media_type: Option<&str>,
    genre: Option<&str>,
    duration_secs: Option<f64>,
    long_minutes: u32,
) -> bool {
    if media_type.is_some_and(|m| m.eq_ignore_ascii_case("podcast")) {
        return true;
    }
    let genre = genre.unwrap_or_default().to_lowercase();
    let spoken = [
        "podcast",
        "audiobook",
        "audio book",
        "hörbuch",
        "hörspiel",
        "spoken",
    ];
    if spoken.iter().any(|g| genre.contains(g)) {
        return true;
    }
    let minutes = if long_minutes > 0 { long_minutes } else { 15 };
    duration_secs.is_some_and(|d| d >= f64::from(minutes) * 60.0)
}

/// "1.25×", "2×".
pub fn speed_label(speed: f32) -> String {
    let hundredths = (speed * 100.0).round() as i32;
    let text = if hundredths % 100 == 0 {
        format!("{}", hundredths / 100)
    } else if hundredths % 10 == 0 {
        format!("{:.1}", speed)
    } else {
        format!("{:.2}", speed)
    };
    format!("{text}×")
}

/// What the sleep timer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    Off,
    /// Pause at this time (milliseconds of the caller's clock), after fading out.
    At(u64),
    /// Pause when the song playing now ends.
    EndOfSong,
}

/// The sleep timer: after some minutes the volume fades out and playback pauses, or playback
/// pauses when the song ends. The player keeps the time and does what the timer says: it asks
/// [`SleepTimer::volume_at`] while the volume fades, and switches the engine's "pause after
/// this song" as [`SleepTimer::end_of_song`] and [`SleepTimer::cancel`] say.
#[derive(Debug, Clone)]
pub struct SleepTimer {
    mode: Sleep,
    fade_ms: u64,
}

impl SleepTimer {
    /// How long the volume fades out, in milliseconds, by default.
    pub const FADE_MS: u64 = 20_000;

    pub fn new(fade_ms: u64) -> Self {
        Self {
            mode: Sleep::Off,
            fade_ms,
        }
    }

    pub fn mode(&self) -> Sleep {
        self.mode
    }

    /// When the fade starts, for a timer that runs.
    pub fn fade_from(&self) -> Option<u64> {
        match self.mode {
            Sleep::At(end) => Some(end.saturating_sub(self.fade_ms)),
            _ => None,
        }
    }

    /// Pause `minutes` after `now`. Returns whether "pause after this song" goes off.
    pub fn start(&mut self, now: u64, minutes: u32) -> bool {
        let off = self.cancel();
        self.mode = Sleep::At(now + u64::from(minutes) * 60_000);
        off
    }

    /// Pause when the song ends: the player turns "pause after this song" on.
    pub fn end_of_song(&mut self) {
        self.mode = Sleep::EndOfSong;
    }

    /// Stop the timer. Returns whether "pause after this song" goes off.
    pub fn cancel(&mut self) -> bool {
        std::mem::replace(&mut self.mode, Sleep::Off) == Sleep::EndOfSong
    }

    /// Playback paused (by the engine at the end of the song, or by hand): that ends "end of
    /// song"; a timer keeps running.
    pub fn on_paused(&mut self) {
        if self.mode == Sleep::EndOfSong {
            self.mode = Sleep::Off;
        }
    }

    /// Milliseconds left of a timer, for the display.
    pub fn remaining(&self, now: u64) -> Option<u64> {
        match self.mode {
            Sleep::At(end) => Some(end.saturating_sub(now)),
            _ => None,
        }
    }

    /// The share of the volume to play at `now`: 1 until the fade, then falling to 0 at the
    /// end. After it `None`: the player pauses and puts the volume back, and the timer is off.
    pub fn volume_at(&mut self, now: u64) -> Option<f32> {
        let Sleep::At(end) = self.mode else {
            return Some(1.0);
        };
        if now > end {
            self.mode = Sleep::Off;
            return None;
        }
        let left = (end - now) as f32 / self.fade_ms.max(1) as f32;
        Some(left.min(1.0))
    }
}

/// The bands of the engine's equalizer and the range of each gain.
pub const EQ_BANDS: usize = 10;
pub const EQ_MAX_DB: f32 = 12.0;

/// The built-in equalizer presets: an id (the players show their names by it) and the gains in
/// dB from 31 Hz to 16 kHz, without preamp.
pub const EQ_PRESETS: [(&str, [f32; EQ_BANDS]); 13] = [
    ("flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("bass", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    (
        "less_bass",
        [-6.0, -5.0, -3.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    ("treble", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0]),
    (
        "loudness",
        [5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 1.0, 3.0, 4.0],
    ),
    (
        "vocal",
        [-2.0, -2.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -1.0],
    ),
    (
        "speech",
        [-6.0, -4.0, -2.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -2.0],
    ),
    ("rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0]),
    (
        "pop",
        [-1.0, 0.0, 2.0, 3.0, 3.0, 1.0, 0.0, -1.0, -1.0, -1.0],
    ),
    ("jazz", [3.0, 2.0, 1.0, 2.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0]),
    (
        "classical",
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -2.0, -3.0, -3.0, -5.0],
    ),
    (
        "electronic",
        [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 1.0, 4.0, 5.0],
    ),
    (
        "acoustic",
        [3.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 1.0],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_word_is_found_by_type_genre_or_length() {
        assert!(is_spoken(Some("podcast"), None, Some(300.0), 15));
        assert!(is_spoken(None, Some("Hörbuch"), Some(200.0), 15));
        assert!(is_spoken(Some("music"), None, Some(16.0 * 60.0), 15));
        assert!(!is_spoken(
            Some("music"),
            Some("Rock"),
            Some(14.0 * 60.0),
            15
        ));
        assert!(
            is_spoken(None, None, Some(20.0 * 60.0), 0),
            "resume off still knows long tracks"
        );
        assert!(!is_spoken(None, None, None, 15));
    }

    #[test]
    fn speeds_read_as_people_say_them() {
        let labels: Vec<String> = [1.0, 2.0, 1.25, 1.5, 0.75].map(speed_label).into();
        assert_eq!(labels, ["1×", "2×", "1.25×", "1.5×", "0.75×"]);
    }

    #[test]
    fn the_sleep_timer_fades_out_then_pauses() {
        let mut t = SleepTimer::new(20_000);
        assert!(!t.start(1_000, 1));
        assert_eq!(t.mode(), Sleep::At(61_000));
        assert_eq!(t.fade_from(), Some(41_000));
        assert_eq!(t.remaining(31_000), Some(30_000));
        assert_eq!(t.volume_at(31_000), Some(1.0));
        assert_eq!(t.volume_at(51_000), Some(0.5));
        assert_eq!(t.volume_at(61_000), Some(0.0));
        assert_eq!(t.volume_at(61_001), None);
        assert_eq!(t.mode(), Sleep::Off);
        assert_eq!(t.volume_at(70_000), Some(1.0), "off: full volume");
    }

    #[test]
    fn end_of_song_ends_with_a_pause_or_when_replaced() {
        let mut t = SleepTimer::new(1_000);
        t.end_of_song();
        t.on_paused();
        assert_eq!(t.mode(), Sleep::Off);
        t.end_of_song();
        assert!(t.start(0, 10), "a timer turns pause after this song off");
        t.on_paused();
        assert_eq!(
            t.mode(),
            Sleep::At(600_000),
            "a timer keeps running over a pause"
        );
        assert!(!t.cancel());
        t.end_of_song();
        assert!(t.cancel());
    }

    #[test]
    fn presets_stay_in_range() {
        for (id, gains) in EQ_PRESETS {
            assert!(gains.iter().all(|g| g.abs() <= EQ_MAX_DB), "{id}");
        }
        assert_eq!(EQ_PRESETS[0].0, "flat");
    }
}
