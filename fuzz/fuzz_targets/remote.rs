// SPDX-License-Identifier: GPL-3.0-only
//! The phone remote's messages (`crates/remote/src/wire.rs`): what a TV reads from phones and
//! a phone from its TV, and the pairing link a phone reads from a QR code. No panics, and what
//! is read can be written again.
#![no_main]

use infrasonic_remote::Link;
use infrasonic_remote::wire::{Answer, Hello, Message, Request, Wire};
use libfuzzer_sys::fuzz_target;

fn round_trip<T: Wire>(data: &[u8]) {
    if let Ok(m) = T::decode(data) {
        let frame = m.encode().expect("what was read can be written");
        assert!(T::decode(&frame[4..]).is_ok(), "and read again");
    }
}

fuzz_target!(|data: &[u8]| {
    round_trip::<Hello>(data);
    round_trip::<Request>(data);
    round_trip::<Answer>(data);
    round_trip::<Message>(data);
    if let Some(link) = std::str::from_utf8(data).ok().and_then(Link::parse) {
        assert_eq!(Link::parse(&link.to_uri()), Some(link));
    }
});
