// SPDX-License-Identifier: GPL-3.0-only
//! Pairing with a six-digit code: SPAKE2, then a MAC over the TLS connection from each side.
//!
//! SPAKE2 gives both sides the same key only if they used the same code, and tells someone in
//! the middle nothing they could test codes against offline. The MACs bind that key to the
//! TLS connection they travel on: if someone in the middle runs two TLS connections, the
//! exporters differ and the MACs fail.

use aws_lc_rs::hmac;
use spake2::{Ed25519Group, Identity as SpakeId, Password, Spake2};

use crate::{Error, Result};

const PHONE: &[u8] = b"infrasonic phone";
const TV: &[u8] = b"infrasonic tv";

/// The code the TV shows: six digits.
#[derive(Clone, PartialEq, Eq)]
pub struct Code(String);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Code(******)")
    }
}

impl Code {
    pub(crate) fn random() -> Result<Self> {
        // Below the largest multiple of 10⁶ that fits, so that every code is as likely.
        const LIMIT: u32 = u32::MAX - u32::MAX % 1_000_000;
        loop {
            let n = u32::from_be_bytes(crate::random()?);
            if n < LIMIT {
                return Ok(Self(format!("{:06}", n % 1_000_000)));
            }
        }
    }

    /// A code as the user typed it: six digits, spaces allowed.
    pub fn parse(s: &str) -> Option<Self> {
        let digits: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(Self(digits))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The phone's half of the exchange, waiting for the TV's message.
pub(crate) struct PhoneSide(Spake2<Ed25519Group>);

impl PhoneSide {
    /// Start with `code`; the message goes to the TV.
    pub(crate) fn start(code: &Code) -> (Self, Vec<u8>) {
        let (s, msg) = Spake2::<Ed25519Group>::start_a(
            &Password::new(code.0.as_bytes()),
            &SpakeId::new(PHONE),
            &SpakeId::new(TV),
        );
        (Self(s), msg)
    }

    pub(crate) fn finish(self, tv_message: &[u8]) -> Result<Proof> {
        Proof::new(self.0.finish(tv_message))
    }
}

/// The TV's answer to a phone's message, and the proof both will compare.
pub(crate) fn tv_side(code: &Code, phone_message: &[u8]) -> Result<(Vec<u8>, Proof)> {
    let (s, msg) = Spake2::<Ed25519Group>::start_b(
        &Password::new(code.0.as_bytes()),
        &SpakeId::new(PHONE),
        &SpakeId::new(TV),
    );
    Ok((msg, Proof::new(s.finish(phone_message))?))
}

/// The shared key of a finished exchange.
pub(crate) struct Proof(hmac::Key);

impl Proof {
    fn new(key: Result<Vec<u8>, spake2::Error>) -> Result<Self> {
        let key = key.map_err(|e| Error::Protocol(format!("pairing: {e:?}")))?;
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, &key)))
    }

    fn mac(&self, who: &[u8], exporter: &[u8; 32]) -> Vec<u8> {
        let mut ctx = hmac::Context::with_key(&self.0);
        ctx.update(who);
        ctx.update(exporter);
        ctx.sign().as_ref().to_vec()
    }

    fn verify(&self, who: &[u8], exporter: &[u8; 32], mac: &[u8]) -> bool {
        let mut data = who.to_vec();
        data.extend_from_slice(exporter);
        hmac::verify(&self.0, &data, mac).is_ok()
    }

    pub(crate) fn phone_mac(&self, exporter: &[u8; 32]) -> Vec<u8> {
        self.mac(PHONE, exporter)
    }

    pub(crate) fn tv_mac(&self, exporter: &[u8; 32]) -> Vec<u8> {
        self.mac(TV, exporter)
    }

    pub(crate) fn phone_is(&self, exporter: &[u8; 32], mac: &[u8]) -> bool {
        self.verify(PHONE, exporter, mac)
    }

    pub(crate) fn tv_is(&self, exporter: &[u8; 32], mac: &[u8]) -> bool {
        self.verify(TV, exporter, mac)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_six_digits() {
        for _ in 0..100 {
            let c = Code::random().expect("code");
            assert!(Code::parse(c.as_str()).is_some());
        }
        assert_eq!(Code::parse(" 123 456 ").map(|c| c.0), Some("123456".into()));
        assert!(Code::parse("12345").is_none());
        assert!(Code::parse("12345x").is_none());
        assert!(!format!("{:?}", Code::parse("123456")).contains("123"));
    }

    #[test]
    fn the_same_code_makes_the_same_proof_and_another_code_does_not() {
        let code = Code::parse("123456").expect("code");
        let exporter = [7u8; 32];
        let (phone, msg) = PhoneSide::start(&code);
        let (answer, tv) = tv_side(&code, &msg).expect("tv");
        let phone = phone.finish(&answer).expect("phone");
        assert!(tv.phone_is(&exporter, &phone.phone_mac(&exporter)));
        assert!(phone.tv_is(&exporter, &tv.tv_mac(&exporter)));
        // A MAC for one side is no MAC for the other, nor for another connection.
        assert!(!tv.phone_is(&exporter, &tv.tv_mac(&exporter)));
        assert!(!tv.phone_is(&[8u8; 32], &phone.phone_mac(&exporter)));

        let (phone, msg) = PhoneSide::start(&Code::parse("654321").expect("code"));
        let (answer, tv) = tv_side(&code, &msg).expect("tv");
        let phone = phone.finish(&answer).expect("phone");
        assert!(!tv.phone_is(&exporter, &phone.phone_mac(&exporter)));
    }

    #[test]
    fn a_broken_message_is_an_error() {
        let code = Code::parse("123456").expect("code");
        assert!(tv_side(&code, b"").is_err());
        assert!(tv_side(&code, &[0xff; 33]).is_err());
    }
}
