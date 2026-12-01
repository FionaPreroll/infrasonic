// SPDX-License-Identifier: GPL-3.0-only
//! The phone remote's messages (`crates/remote/src/wire.rs`): what a TV reads from phones and
//! a phone from its TV, the pairing link a phone reads from a QR code, and the range a TV asks
//! the phone's relay for. No panics, what is read can be written again, and a range lies within
//! the file.
#![no_main]

use infrasonic_remote::Link;
use infrasonic_remote::relay::byte_range;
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
    if let Some((len, header)) = data.split_first_chunk::<4>() {
        let len = u64::from(u32::from_le_bytes(*len));
        if let Some(Ok((first, last))) = std::str::from_utf8(header)
            .ok()
            .and_then(|h| byte_range(h, len))
        {
            assert!(first <= last && last < len, "{first}-{last} of {len}");
        }
    }
});
