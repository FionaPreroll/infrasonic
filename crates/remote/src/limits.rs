// SPDX-License-Identifier: GPL-3.0-only
//! Limits for everything a peer sends, and the timing of a connection.

use std::time::Duration;

/// A frame before the TV knows the phone: `hello`, `pair` and the pairing confirmation.
pub const FRAME_BEFORE_AUTH: usize = 4 * 1024;
/// A frame from a paired phone: room for [`IDS`] ids of [`ID_LEN`] bytes.
pub const FRAME_TO_TV: usize = 512 * 1024;
/// A frame from the TV: a snapshot holds the whole queue.
pub const FRAME_TO_PHONE: usize = 16 * 1024 * 1024;

/// Song ids in one request.
pub const IDS: usize = 1000;
/// Bytes of one id (songs, presets).
pub const ID_LEN: usize = 256;
/// Songs a phone may make the TV's queue hold.
pub const QUEUE: usize = 10_000;
/// Characters of a name (phone, TV) and of a server's fields.
pub const NAME: usize = 64;
pub const URL: usize = 2048;
pub const FIELD: usize = 512;
/// Bands of the equalizer, and the presets a TV reports.
pub const EQ_BANDS: usize = infrasonic_engine::eq::BANDS.len();
pub const EQ_PRESETS: usize = 256;

/// Phones a TV keeps paired.
pub const PHONES: usize = 16;
/// Updates of a TV that wait on the phone for its app; then the phone reads no more from the TV
/// until the app caught up.
pub const UPDATES: usize = 256;

/// Connections of paired phones at once.
pub const CONNECTIONS: usize = 8;
/// Connections that have not said who they are yet.
pub const HANDSHAKES: usize = 16;
/// Of those, from one address: a stranger cannot take the places of the phones.
pub const HANDSHAKES_PER_PEER: usize = 2;

/// Wrong codes before the TV shows a new one, and before it closes pairing.
pub const WRONG_CODES_PER_CODE: u32 = 3;
pub const WRONG_CODES: u32 = 10;

/// How long a new connection waits for the oldest one without a hello to make room.
pub const MAKE_ROOM_TIME: Duration = Duration::from_millis(500);
/// From the TCP connection to `welcome` or `paired`.
pub const HANDSHAKE_TIME: Duration = Duration::from_secs(10);
/// How often a TV announces itself anew with a fresh tag ([`crate::discovery`]).
pub const ANNOUNCE_EVERY: Duration = Duration::from_secs(3600);
/// How long a pairing waits for its turn behind another one.
pub const PAIRING_WAIT: Duration = Duration::from_secs(5);
/// How long the TV waits for the phone's confirmation of the code; a pairing that stalls
/// holds up the next one no longer than this.
pub const PAIRING_CONFIRM_TIME: Duration = Duration::from_secs(4);
/// A connection that says nothing for this long is gone.
pub const IDLE_TIME: Duration = Duration::from_secs(45);
/// How often a phone says it is still there.
pub const PING_EVERY: Duration = Duration::from_secs(15);
/// How often the TV looks at the visualizer's preset.
pub const VISUALIZER_EVERY: Duration = Duration::from_millis(500);
/// Songs the TV asks its server for at once.
pub const PARALLEL_LOOKUPS: usize = 8;

/// TVs whose addresses the relay answers at once.
pub const RELAY_TVS: usize = 16;
/// Connections to the phone's relay at once; a TV's player keeps a few open.
pub const RELAY_CONNECTIONS: usize = 32;
/// The request line and headers of a request to the relay.
pub const RELAY_HEADERS: usize = 16 * 1024;
/// A form body of a request to the relay: room for a saved queue of [`QUEUE`] ids.
pub const RELAY_FORM: usize = 512 * 1024;
/// Bytes of a song file the relay reads at a time.
pub const RELAY_CHUNK: usize = 64 * 1024;
