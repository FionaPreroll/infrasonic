// SPDX-License-Identifier: GPL-3.0-only
//! The phone as a remote for infrasonic on a TV.
//!
//! The TV is the player: it streams from the Subsonic server itself and renders the visualizer
//! from what it plays. A phone sends it commands and song ids and shows what the TV reports.
//! The TV is the one source of truth: every phone gets a full snapshot when it connects, and
//! after that the changes.
//!
//! # Protocol
//!
//! TCP with TLS 1.3. The TV has an Ed25519 key of its own and presents it as a raw public key
//! ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)), so there are no certificates. Every
//! message is a frame: a 4-byte big-endian length and that many bytes of JSON ([`wire`]).
//!
//! **Pairing**, once per phone: the TV opens pairing and shows a six-digit code
//! ([`Receiver::open_pairing`]). The phone connects without knowing the TV's key yet and runs
//! SPAKE2 with the code. Both sides then prove that they hold the same key over this very TLS
//! connection (a MAC over a TLS exporter), so someone in the middle gets one guess per code,
//! not an offline search. On success the TV hands the phone an id and a random token and keeps
//! only the token's hash; the phone keeps the TV's key and accepts no other from then on
//! ([`PairedTv`]). Three wrong codes make a new code, ten close pairing until the TV opens it
//! again.
//!
//! **Connecting**: the phone checks the TV's key, says `hello` with its id and token, and gets
//! a `welcome` with the snapshot. From then on it sends [`Request`]s and receives
//! [`Message`]s. Song ids are all the phone sends of the library: the TV asks its server for
//! the songs. Credentials leave the phone only when the user hands the TV a server
//! ([`ServerHandover`]): an API key or a salted token, never a password.
//!
//! **Relay**: when the TV cannot reach the server, e.g. one only the phone reaches through a
//! tailnet, the phone passes the TV's Subsonic requests on ([`relay`]).
//!
//! Everything a peer sends has limits ([`limits`]): frame sizes (4 KiB before a phone is
//! known), the number and length of ids, connections, time. The TV takes connections only from
//! home-network addresses, gives one address only [`limits::HANDSHAKES_PER_PEER`] places before
//! it said who it is, makes the oldest of them leave when all are taken, and lets pairings take
//! turns, one at a time per address, with [`limits::PAIRING_CONFIRM_TIME`] for the
//! confirmation. A stranger in the WLAN cannot keep a paired phone out that way. Pairing it can
//! still hinder: with addresses of its own it can hold the turns, and wrong codes close pairing
//! ([`limits::WRONG_CODES`]), which guards the code against guessing; the TV then opens it anew.
//!
//! **Discovery**: the TV announces its name and id only while pairing is open; otherwise a
//! [`Tag`] without either ([`discovery`]). It keeps a device that only listens from telling
//! which TV it is; one that connects learns the TV's key, and with it its id, from TLS.

pub mod discovery;
mod identity;
pub mod limits;
mod link;
#[cfg(test)]
mod lying_tv_tests;
mod pairing;
mod phone;
pub mod relay;
#[cfg(test)]
mod relay_tests;
mod store;
#[cfg(test)]
mod tests;
mod tls;
mod tv;
pub mod wire;

pub use discovery::Tag;
pub use link::Link;
pub use pairing::Code;
pub use phone::{Connection, PairedTv, Update, connect, pair};
pub use relay::{Relay, Upstream};
pub use store::{load_json, save_json};
pub use tv::{Host, PairedPhone, Receiver};
pub use wire::{
    Command, Credential, EqualizerCommand, EqualizerPreset, EqualizerState, LibraryHandover,
    Message, Refusal, Request, ServerHandover, VisualizerCommand, VisualizerState,
};

/// Raised when the version changes in a way older apps cannot read. The engine's
/// [`Event`](infrasonic_engine::Event) and [`Snapshot`](infrasonic_engine::Snapshot) are part
/// of the protocol (`tests/wire.rs` pins their JSON).
pub const PROTOCOL_VERSION: u32 = 1;

/// What can go wrong between phone and TV.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network: {0}")]
    Io(#[from] std::io::Error),
    #[error("TLS: {0}")]
    Tls(#[from] rustls::Error),
    #[error("the other side sent something unreadable: {0}")]
    Protocol(String),
    #[error("the TV said no: {0}")]
    Refused(Refusal),
    #[error("no answer in time")]
    Timeout,
    #[error("the connection is closed")]
    Closed,
    #[error("{0}")]
    Invalid(String),
}

impl From<tokio::time::error::Elapsed> for Error {
    fn from(_: tokio::time::error::Elapsed) -> Self {
        Self::Timeout
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Random bytes from the system.
fn random<const N: usize>() -> Result<[u8; N]> {
    use aws_lc_rs::rand::SecureRandom as _;
    let mut b = [0u8; N];
    aws_lc_rs::rand::SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| Error::Invalid("no random numbers".into()))?;
    Ok(b)
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, data);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

/// `a == b` in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}
