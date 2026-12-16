// SPDX-License-Identifier: GPL-3.0-only
//! Demuxing and decoding with Symphonia, plus a pure Rust Opus decoder.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use opus_decoder::OpusDecoder;
use parking_lot::Mutex;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error as SymError, SeekErrorKind};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, RawValue, StandardTag, Tag};
use symphonia::core::units::{Time, TimeBase};

use crate::Error;
use crate::gain::ReplayGain;
use crate::mp4edit;

/// Opus always decodes at 48 kHz.
const OPUS_RATE: u32 = 48_000;
/// Largest Opus frame: 120 ms at 48 kHz.
const OPUS_MAX_FRAME: usize = 5760;
/// Broken packets in a row at the start after which a song counts as damaged (several seconds).
const MAX_BROKEN_AT_START: u32 = 500;

enum Codec {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(Box<OpusDecoder>),
}

/// Decodes one audio track to interleaved `f32` samples.
pub struct TrackDecoder {
    format: Box<dyn FormatReader>,
    codec: Codec,
    track_id: u32,
    time_base: Option<TimeBase>,
    rate: u32,
    channels: usize,
    duration: Option<f64>,
    buf: Vec<f32>,
    /// Frames to drop after an accurate seek.
    skip_frames: u64,
    /// MP4 edit list, in frames of the codec timeline: audible range `[start, end)`.
    edit: Option<(u64, Option<u64>)>,
    /// Position of the next decoded frame in the codec timeline (only tracked with an edit).
    frame_pos: u64,
    /// First frame to output (the edit start, or the target of a seek).
    window_start: u64,
    replay_gain: Option<ReplayGain>,
    eof: bool,
    /// Whether a packet decoded yet: broken packets are skipped, a song of only those fails.
    decoded_any: bool,
    /// Packets in a row that did not decode.
    broken_in_row: u32,
    /// Whether the demuxer said the stream is over (rather than the edit list).
    demux_ended: bool,
    /// Where the song came from, to open it again.
    origin: Origin,
}

/// Where a song came from, to open it again: with its length once all of it is there, or after
/// the demuxer reached its end (see [`TrackDecoder::seek`]).
struct Origin {
    source: Arc<Mutex<Box<dyn MediaSource>>>,
    hint: Hint,
    edit: Option<mp4edit::Edit>,
    /// Opened before its length was known (a stream still arriving, or a file cut short):
    /// Ogg cannot seek then. Once all of it is there, it is opened again with the length.
    without_len: bool,
}

impl Origin {
    /// The song opened again from the start with its length, after waiting for the rest.
    fn open(&self) -> Option<TrackDecoder> {
        {
            let mut source = self.source.lock();
            if self.without_len {
                std::io::copy(&mut *source, &mut std::io::sink()).ok()?;
            }
            source.byte_len()?;
            source.seek(SeekFrom::Start(0)).ok()?;
        }
        let format = probe(&self.hint, Shared::new(&self.source, true)).ok()?;
        let origin = Origin {
            source: Arc::clone(&self.source),
            hint: self.hint.clone(),
            edit: self.edit,
            without_len: false,
        };
        TrackDecoder::from_format(format, origin).ok()
    }
}

impl std::fmt::Debug for TrackDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrackDecoder")
            .field("track_id", &self.track_id)
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// A chunk of decoded audio.
#[derive(Debug, Clone, Copy)]
pub struct Chunk<'a> {
    /// Interleaved samples.
    pub samples: &'a [f32],
    pub rate: u32,
    pub channels: usize,
}

fn probe(hint: &Hint, source: Shared) -> Result<Box<dyn FormatReader>, SymError> {
    symphonia::default::get_probe().probe(
        hint,
        MediaSourceStream::new(Box::new(source), Default::default()),
        FormatOptions::default(),
        MetadataOptions::default(),
    )
}

/// A source Symphonia can be handed twice: a failed probe drops what it was given.
struct Shared {
    source: Arc<Mutex<Box<dyn MediaSource>>>,
    with_len: bool,
}

impl Shared {
    fn new(source: &Arc<Mutex<Box<dyn MediaSource>>>, with_len: bool) -> Self {
        Self {
            source: Arc::clone(source),
            with_len,
        }
    }
}

impl Read for Shared {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.source.lock().read(buf)
    }
}

impl Seek for Shared {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.source.lock().seek(pos)
    }
}

impl MediaSource for Shared {
    fn is_seekable(&self) -> bool {
        self.source.lock().is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.with_len
            .then(|| self.source.lock().byte_len())
            .flatten()
    }
}

impl TrackDecoder {
    /// Probe the container and set up a decoder for the first audio track.
    ///
    /// `hint` is a file extension (`"mp3"`) or MIME type (`"audio/flac"`) that speeds up probing.
    pub fn open(mut source: Box<dyn MediaSource>, hint: Option<&str>) -> Result<Self, Error> {
        let edit = if source.is_seekable() {
            mp4edit::read_edit(&mut *source)
        } else {
            None
        };
        let mut h = Hint::new();
        if let Some(x) = hint {
            if x.contains('/') {
                h.mime_type(x);
            } else {
                h.with_extension(x);
            }
        }
        let with_len = source.is_seekable() && source.byte_len().is_some();
        let source = Arc::new(Mutex::new(source));
        let (format, with_len) = match probe(&h, Shared::new(&source, true)) {
            // A file cut off in its last pages (a download a server ended early): Ogg looks
            // for the last page and fails. Without a length it plays as far as the file goes.
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                source
                    .lock()
                    .seek(SeekFrom::Start(0))
                    .map_err(|e| Error::Decode(format!("cannot read the stream again: {e}")))?;
                (probe(&h, Shared::new(&source, false)), false)
            }
            r => (r, with_len),
        };
        let format =
            format.map_err(|e| Error::Decode(format!("unsupported or corrupt stream: {e}")))?;
        let origin = Origin {
            source,
            hint: h,
            edit,
            without_len: !with_len,
        };
        Self::from_format(format, origin)
    }

    fn from_format(mut format: Box<dyn FormatReader>, origin: Origin) -> Result<Self, Error> {
        let replay_gain = tags_replay_gain(&mut *format);
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| Error::Decode("no audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| Error::Decode("audio track without codec parameters".into()))?
            .clone();
        let track_id = track.id;
        let time_base = track.time_base;
        let delay = u64::from(track.delay.unwrap_or(0));
        let duration = match (track.num_frames, time_base, track.duration) {
            (_, Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()),
            (Some(n), _, _) => params.sample_rate.map(|r| n as f64 / f64::from(r)),
            _ => None,
        };
        let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2);
        let mut duration = duration;
        let edit = match (origin.edit, params.sample_rate) {
            (Some(e), Some(rate)) if e.timescale > 0 => {
                let to_frames =
                    |t: u64| (u128::from(t) * u128::from(rate) / u128::from(e.timescale)) as u64;
                let start = to_frames(e.start);
                let len = e.duration.map(to_frames);
                if let Some(l) = len {
                    duration = Some(l as f64 / f64::from(rate));
                }
                Some((start, len.map(|l| start + l)))
            }
            _ => None,
        };
        let is_opus = params.codec == CODEC_ID_OPUS;
        let (codec, rate) = if is_opus {
            if channels == 0 || channels > 2 {
                return Err(Error::Decode(format!(
                    "Opus with {channels} channels is not supported"
                )));
            }
            let dec = OpusDecoder::new(OPUS_RATE, channels)
                .map_err(|e| Error::Decode(format!("opus: {e:?}")))?;
            (Codec::Opus(Box::new(dec)), OPUS_RATE)
        } else {
            let dec = symphonia::default::get_codecs()
                .make_audio_decoder(&params, &AudioDecoderOptions::default())
                .map_err(|e| Error::Decode(format!("unsupported codec: {e}")))?;
            (Codec::Symphonia(dec), params.sample_rate.unwrap_or(44_100))
        };
        Ok(Self {
            format,
            codec,
            track_id,
            time_base,
            rate,
            channels: channels.max(1),
            duration,
            buf: Vec::new(),
            // Symphonia trims encoder delay for its own codecs; Opus pre-skip is ours to drop.
            skip_frames: if is_opus { delay } else { 0 },
            edit,
            frame_pos: 0,
            window_start: edit.map_or(0, |(s, _)| s),
            replay_gain,
            eof: false,
            decoded_any: false,
            broken_in_row: 0,
            demux_ended: false,
            origin,
        })
    }

    /// Sample rate of the decoded audio (may be refined after the first chunk).
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Channel count of the decoded audio (may be refined after the first chunk).
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Track duration in seconds, if the container knows it.
    pub fn duration(&self) -> Option<f64> {
        self.duration
    }

    /// ReplayGain values from the file's tags.
    pub fn replay_gain(&self) -> Option<ReplayGain> {
        self.replay_gain
    }

    /// Whether the end of the stream was reached.
    pub fn is_eof(&self) -> bool {
        self.eof
    }

    /// Decode the next chunk. `Ok(None)` at the end of the stream.
    pub fn next_chunk(&mut self) -> Result<Option<Chunk<'_>>, Error> {
        loop {
            if !self.decoded_any
                && (self.broken_in_row >= MAX_BROKEN_AT_START
                    || (self.eof && self.broken_in_row > 0))
            {
                // A file whose audio is gone (zeros where the packets should be) would
                // otherwise end at once without a word.
                self.eof = true;
                return Err(Error::Damaged(format!(
                    "{} audio packets in a row could not be decoded",
                    self.broken_in_row
                )));
            }
            if self.eof {
                return Ok(None);
            }
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => {
                    self.eof = true;
                    self.demux_ended = true;
                    continue;
                }
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    // Truncated file: play what we have.
                    self.eof = true;
                    self.demux_ended = true;
                    continue;
                }
                Err(SymError::ResetRequired) => {
                    self.eof = true;
                    self.demux_ended = true;
                    continue;
                }
                Err(e) => return Err(Error::Decode(format!("demux: {e}"))),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            self.buf.clear();
            match &mut self.codec {
                Codec::Symphonia(dec) => match dec.decode(&packet) {
                    Ok(audio) => {
                        self.rate = audio.spec().rate();
                        self.channels = audio.spec().channels().count().max(1);
                        audio.copy_to_vec_interleaved(&mut self.buf);
                    }
                    Err(SymError::DecodeError(e)) => {
                        tracing::debug!("skipping corrupt packet: {e}");
                        self.broken_in_row += 1;
                        continue;
                    }
                    Err(SymError::IoError(e)) => {
                        tracing::debug!("I/O error inside packet: {e}");
                        self.broken_in_row += 1;
                        continue;
                    }
                    Err(e) => return Err(Error::Decode(format!("decode: {e}"))),
                },
                Codec::Opus(dec) => {
                    let ch = self.channels;
                    self.buf.resize(OPUS_MAX_FRAME * ch, 0.0);
                    // The Opus decoder is young; never let a malformed packet take down the
                    // player. A panic is treated like a corrupt packet.
                    let buf = &mut self.buf;
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        dec.decode_float(&packet.data, buf, false)
                    }));
                    let frames = match res {
                        Ok(Ok(n)) => n,
                        Ok(Err(e)) => {
                            tracing::debug!("skipping corrupt opus packet: {e:?}");
                            self.broken_in_row += 1;
                            continue;
                        }
                        Err(_) => {
                            tracing::warn!("opus decoder panicked; resetting it");
                            dec.reset();
                            self.broken_in_row += 1;
                            continue;
                        }
                    };
                    self.buf.truncate(frames * ch);
                    let start = usize::try_from(packet.trim_start.get())
                        .unwrap_or(usize::MAX)
                        .min(frames);
                    let end = usize::try_from(packet.trim_end.get())
                        .unwrap_or(usize::MAX)
                        .min(frames - start);
                    self.buf.truncate((frames - end) * ch);
                    self.buf.drain(..start * ch);
                }
            }
            self.decoded_any = true;
            self.broken_in_row = 0;
            if let Some((_, end)) = self.edit {
                let ch = self.channels;
                let n = (self.buf.len() / ch) as u64;
                let first = self.frame_pos;
                self.frame_pos += n;
                let keep_from = self.window_start.saturating_sub(first).min(n);
                let keep_to = end.map_or(n, |e| e.saturating_sub(first).min(n));
                if keep_to <= keep_from {
                    if end.is_some_and(|e| self.frame_pos >= e) {
                        self.eof = true;
                        return Ok(None);
                    }
                    continue;
                }
                self.buf.truncate(keep_to as usize * ch);
                self.buf.drain(..keep_from as usize * ch);
            } else if self.skip_frames > 0 {
                let frames = (self.buf.len() / self.channels) as u64;
                let skip = self.skip_frames.min(frames);
                self.buf
                    .drain(..usize::try_from(skip).unwrap_or(0) * self.channels);
                self.skip_frames -= skip;
            }
            if self.buf.is_empty() {
                continue;
            }
            return Ok(Some(Chunk {
                samples: &self.buf,
                rate: self.rate,
                channels: self.channels,
            }));
        }
    }

    /// Seek to `secs`. Returns the position actually reached (sample accurate when possible).
    pub fn seek(&mut self, secs: f64) -> Result<f64, Error> {
        let secs = secs.max(0.0);
        // Symphonia's MP4 reader (0.6.1) drops its place in the file once it has read the last
        // packet: after a seek back, its next packet fails with "no atom pending read". A seek
        // after the demuxer's end therefore starts from a freshly opened song, for every format.
        if self.demux_ended
            && let Some(again) = self.origin.open()
        {
            *self = again;
        }
        // With an edit list the codec timeline starts before the audible part.
        let offset = self
            .edit
            .map_or(0.0, |(s, _)| s as f64 / f64::from(self.rate.max(1)));
        let time = Time::try_from_secs_f64(secs + offset)
            .ok_or_else(|| Error::Decode(format!("invalid seek position {secs}")))?;
        let to = SeekTo::Time {
            time,
            track_id: Some(self.track_id),
        };
        let seeked = match self.format.seek(SeekMode::Accurate, to) {
            Ok(s) => s,
            // Past the last packet, which can be a little before the length the container
            // gives (2 ms in Vorbis), or past the end of a truncated file: the song is over.
            Err(SymError::SeekError(SeekErrorKind::OutOfRange)) => {
                self.eof = true;
                return Ok(secs);
            }
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.eof = true;
                return Ok(secs);
            }
            Err(e) => {
                // Once only, as waiting for the rest of a stream that never ends would hang.
                let again = self.origin.without_len.then(|| self.origin.open());
                self.origin.without_len = false;
                return match again.flatten() {
                    Some(again) => {
                        *self = again;
                        self.seek(secs)
                    }
                    None => Err(Error::Decode(format!("seek: {e}"))),
                };
            }
        };
        match &mut self.codec {
            Codec::Symphonia(d) => d.reset(),
            Codec::Opus(d) => d.reset(),
        }
        self.eof = false;
        if self.edit.is_some() {
            let frames = |ts| match self.time_base {
                Some(tb) => (tb.calc_time_saturating(ts).as_secs_f64() * f64::from(self.rate))
                    .round() as u64,
                None => 0,
            };
            self.frame_pos = frames(seeked.actual_ts);
            self.window_start = frames(seeked.required_ts);
            self.skip_frames = 0;
            return Ok(secs);
        }
        let delta = seeked.required_ts.get() - seeked.actual_ts.get();
        self.skip_frames = 0;
        if delta > 0
            && let Some(tb) = self.time_base
        {
            let dt = tb.calc_time_saturating(seeked.required_ts).as_secs_f64()
                - tb.calc_time_saturating(seeked.actual_ts).as_secs_f64();
            self.skip_frames = (dt * f64::from(self.rate)).round().max(0.0) as u64;
        }
        Ok(secs)
    }
}

/// ReplayGain values from the container's tags.
fn tags_replay_gain(format: &mut dyn FormatReader) -> Option<ReplayGain> {
    let mut md = format.metadata();
    let mut pairs: Vec<(String, String)> = Vec::new();
    // Tags from ID3 before the stream and from the container end up in separate revisions.
    loop {
        if let Some(rev) = md.current() {
            let tags = rev
                .media
                .tags
                .iter()
                .chain(rev.per_track.iter().flat_map(|t| t.metadata.tags.iter()));
            pairs.extend(tags.filter_map(tag_pair));
        }
        if md.pop().is_none() {
            break;
        }
    }
    ReplayGain::from_tags(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
}

fn tag_pair(tag: &Tag) -> Option<(String, String)> {
    let std = match &tag.std {
        Some(StandardTag::ReplayGainTrackGain(v)) => Some(("replaygain_track_gain", v)),
        Some(StandardTag::ReplayGainTrackPeak(v)) => Some(("replaygain_track_peak", v)),
        Some(StandardTag::ReplayGainAlbumGain(v)) => Some(("replaygain_album_gain", v)),
        Some(StandardTag::ReplayGainAlbumPeak(v)) => Some(("replaygain_album_peak", v)),
        _ => None,
    };
    if let Some((k, v)) = std {
        return Some((k.to_string(), v.to_string()));
    }
    let value = match &tag.raw.value {
        RawValue::String(s) => s.to_string(),
        RawValue::StringList(l) => l.first()?.clone(),
        RawValue::SignedInt(i) => i.to_string(),
        RawValue::Float(f) => f.to_string(),
        _ => return None,
    };
    // MP4 freeform keys look like `----:com.apple.iTunes:REPLAYGAIN_TRACK_GAIN`.
    let key = tag.raw.key.rsplit(':').next().unwrap_or(&tag.raw.key);
    Some((key.to_string(), value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A download the server ended early: fewer bytes than the length it announced.
    struct CutShort(Cursor<Vec<u8>>, u64);

    impl Read for CutShort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Seek for CutShort {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }

    impl MediaSource for CutShort {
        fn is_seekable(&self) -> bool {
            true
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.1)
        }
    }

    /// A stream that arrives bit by bit without announcing its length, as a server sends a
    /// song it converts while it sends.
    fn arriving(name: &str) -> crate::source::StreamReader {
        let bytes = std::fs::read(format!(
            "{}/../../testdata/music/The Codec Quartet/Formats Live (2025)/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("read");
        let (writer, reader) = crate::source::stream_pair(None);
        std::thread::spawn(move || {
            for chunk in bytes.chunks(4096) {
                writer.push(chunk);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            writer.finish();
        });
        reader
    }

    #[test]
    fn a_stream_without_its_length_plays_and_seeks() {
        for (name, ext) in [
            ("03 - Opus Song.opus", "opus"),
            ("02 - Vorbis Song.ogg", "ogg"),
            ("01 - MP3 Song.mp3", "mp3"),
        ] {
            let mut dec = TrackDecoder::open(Box::new(arriving(name)), Some(ext)).expect("open");
            assert!(dec.next_chunk().expect("decode").is_some(), "{name}");
            let at = dec.seek(3.0).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!((at - 3.0).abs() < 0.1, "{name}: {at}");
            let mut frames = 0;
            let mut rate = 0;
            while let Some(c) = dec.next_chunk().expect("decode") {
                frames += c.samples.len() / c.channels;
                rate = c.rate as usize;
            }
            // The songs are five seconds long: two are left.
            assert!(
                frames > rate * 3 / 2 && frames < rate * 5 / 2,
                "{name}: {frames}"
            );
        }
    }

    #[test]
    fn an_ogg_song_cut_short_plays_as_far_as_it_goes() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/music/The Codec Quartet/Formats Live (2025)/03 - Opus Song.opus"
        ))
        .expect("read");
        let announced = bytes.len() as u64 + 100_000;
        let source = CutShort(Cursor::new(bytes), announced);
        let mut dec = TrackDecoder::open(Box::new(source), Some("opus")).expect("open");
        let mut frames = 0;
        while let Some(c) = dec.next_chunk().expect("decode") {
            frames += c.samples.len() / c.channels;
        }
        // The song is five seconds long.
        assert!(frames > 4 * OPUS_RATE as usize, "{frames} frames");
    }

    #[test]
    fn seeks_back_after_the_last_packet() {
        for (name, ext) in [
            ("04 - AAC Song.m4a", "m4a"),
            ("01 - MP3 Song.mp3", "mp3"),
            ("02 - Vorbis Song.ogg", "ogg"),
            ("03 - Opus Song.opus", "opus"),
        ] {
            let bytes = std::fs::read(format!(
                "{}/../../testdata/music/The Codec Quartet/Formats Live (2025)/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .expect("read");
            let mut dec =
                TrackDecoder::open(Box::new(Cursor::new(bytes)), Some(ext)).expect("open");
            while dec.next_chunk().expect("decode").is_some() {}
            // As when the decoder ran ahead to the end and the listener jumps back.
            let at = dec.seek(3.0).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!((at - 3.0).abs() < 0.1, "{name}: {at}");
            let mut frames = 0;
            let mut rate = 0;
            while let Some(c) = dec.next_chunk().unwrap_or_else(|e| panic!("{name}: {e}")) {
                frames += c.samples.len() / c.channels;
                rate = c.rate as usize;
            }
            // The songs are five seconds long: two are left.
            assert!(
                frames > rate * 3 / 2 && frames < rate * 5 / 2,
                "{name}: {frames}"
            );
        }
    }

    #[test]
    fn a_song_whose_audio_is_gone_fails_instead_of_ending_silently() {
        let mut bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/music/The Codec Quartet/Formats Live (2025)/04 - AAC Song.m4a"
        ))
        .expect("read");
        // As in a copy that never finished: the header is there, the audio data is zeros.
        let mdat = bytes.windows(4).position(|w| w == b"mdat").expect("mdat");
        let size = u32::from_be_bytes(bytes[mdat - 4..mdat].try_into().expect("size")) as usize;
        bytes[mdat + 4..mdat - 4 + size].fill(0);
        let mut dec = TrackDecoder::open(Box::new(Cursor::new(bytes)), Some("m4a")).expect("open");
        let err = dec.next_chunk().expect_err("a damaged song");
        assert!(err.to_string().contains("damaged"), "{err}");
    }
}
