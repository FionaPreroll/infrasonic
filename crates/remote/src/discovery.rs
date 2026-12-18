// SPDX-License-Identifier: GPL-3.0-only
//! How a TV announces itself in the local network (mDNS, `_infrasonic._tcp`) without telling
//! everyone which TV it is.
//!
//! While pairing is open the TV announces its name and the id of its key, so that a phone can
//! offer it. The rest of the time it announces a neutral name and a [`Tag`]: a random nonce and
//! a hash of the nonce and the TV's id. A phone that knows the id, one paired with the TV, can
//! tell which TV it is; to a device that only listens the announcement is a fresh random value
//! each time the TV makes it (at start, every [`crate::limits::ANNOUNCE_EVERY`] and when the
//! network changes), so it cannot be followed from network to network or day to day by it.
//!
//! The id is no secret: the TV shows its key to anyone who opens TLS to it, and the id is the
//! key's hash. A device that connects once can recognize the tag from then on. What the tag
//! keeps out of the air is the TV's name and its id, not the TV from a device that talks to it.
//!
//! Every announcement also carries the protocol versions the TV speaks, as `v=1-2`
//! ([`crate::VERSIONS`]); TVs before version 2 announce none. It lets a phone tell that one of
//! the apps needs an update before it connects, and a later change of the announcement itself
//! be told apart. It is the same for every TV with the same app, so it tells a listener no more
//! than that the app runs. Like the rest of the announcement anyone can send it: it is for
//! telling the user something, never for choosing what to speak or for leaving out a check. The
//! hello inside TLS decides ([`crate::wire`]).

use crate::phone::PairedTv;

/// Hex digits of the nonce and of the hash.
const NONCE_HEX: usize = 32;
const HASH_HEX: usize = 32;

/// What an announcement carries in place of the TV's name and id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub nonce: String,
    pub hash: String,
}

impl Tag {
    /// A new tag for the TV whose key has the id `tv`.
    pub fn new(tv: &str) -> crate::Result<Self> {
        let nonce = hex::encode(crate::random::<{ NONCE_HEX / 2 }>()?);
        let hash = hash(tv, &nonce);
        Ok(Self { nonce, hash })
    }

    /// Whether this tag is that of the TV with the id `tv`.
    pub fn is_of(&self, tv: &str) -> bool {
        well_formed(&self.nonce, NONCE_HEX)
            && well_formed(&self.hash, HASH_HEX)
            && crate::same(hash(tv, &self.nonce).as_bytes(), self.hash.as_bytes())
    }

    /// The paired TV this tag is of, if any.
    pub fn find<'a>(&self, tvs: &'a [PairedTv]) -> Option<&'a PairedTv> {
        tvs.iter().find(|t| self.is_of(&t.id))
    }
}

fn hash(tv: &str, nonce: &str) -> String {
    let input = format!("infrasonic tv tag\n{tv}\n{nonce}");
    let mut h = hex::encode(crate::sha256(input.as_bytes()));
    h.truncate(HASH_HEX);
    h
}

fn well_formed(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TV: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    #[test]
    fn only_the_tvs_id_recognizes_its_tag() {
        let tag = Tag::new(TV).expect("tag");
        assert!(tag.is_of(TV));
        assert!(!tag.is_of(OTHER));
        // Every announcement looks new.
        let again = Tag::new(TV).expect("tag");
        assert_ne!((&tag.nonce, &tag.hash), (&again.nonce, &again.hash));
        // What a stranger sends is checked, not trusted.
        let mut bad = tag.clone();
        bad.hash = tag.hash.to_uppercase();
        assert!(!bad.is_of(TV));
        bad.hash = format!("{}0", tag.hash);
        assert!(!bad.is_of(TV));
        let paired = |id: &str| PairedTv {
            id: id.into(),
            name: "TV".into(),
            phone: "p".into(),
            token: crate::wire::Secret(String::new()),
        };
        let tvs = [paired(OTHER), paired(TV)];
        assert_eq!(tag.find(&tvs).map(|t| t.id.as_str()), Some(TV));
        assert!(tag.find(&tvs[..1]).is_none());
    }
}
