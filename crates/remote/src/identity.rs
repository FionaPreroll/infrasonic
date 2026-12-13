// SPDX-License-Identifier: GPL-3.0-only
//! The TV's key, which phones pin when they pair.

use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::sign::CertifiedKey;

use crate::{Error, Result};

/// The TV's Ed25519 key.
pub struct Identity {
    key: Arc<CertifiedKey>,
    id: String,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("id", &self.id).finish()
    }
}

impl Identity {
    /// The key in `path`, or a new one written there.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if let Ok(pkcs8) = std::fs::read(path) {
            match Self::from_pkcs8(pkcs8) {
                Ok(i) => return Ok(i),
                Err(e) => tracing::warn!("a new key for the TV, {} is no key: {e}", path.display()),
            }
        }
        let pkcs8 = aws_lc_rs::signature::Ed25519KeyPair::generate_pkcs8(
            &aws_lc_rs::rand::SystemRandom::new(),
        )
        .map_err(|_| Error::Invalid("cannot make a key".into()))?;
        crate::store::write_private(path, pkcs8.as_ref())?;
        Self::from_pkcs8(pkcs8.as_ref().to_vec())
    }

    fn from_pkcs8(pkcs8: Vec<u8>) -> Result<Self> {
        let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8));
        let key = infrasonic_subsonic::crypto_provider()
            .key_provider
            .load_private_key(der)?;
        let spki = key
            .public_key()
            .ok_or_else(|| Error::Invalid("the key has no public key".into()))?
            .as_ref()
            .to_vec();
        Ok(Self {
            id: key_id(&spki),
            key: Arc::new(CertifiedKey::new(vec![CertificateDer::from(spki)], key)),
        })
    }

    /// SHA-256 of the public key (hex): what a phone pins.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn certified_key(&self) -> Arc<CertifiedKey> {
        self.key.clone()
    }
}

/// The id of a public key (SubjectPublicKeyInfo, DER).
pub(crate) fn key_id(spki: &[u8]) -> String {
    hex::encode(crate::sha256(spki))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_kept_and_replaced_when_broken() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("tv.key");
        let a = Identity::load_or_create(&path).expect("new");
        let b = Identity::load_or_create(&path).expect("again");
        assert_eq!(a.id(), b.id());
        assert_eq!(a.id().len(), 64);
        std::fs::write(&path, b"no key").expect("write");
        let c = Identity::load_or_create(&path).expect("replaced");
        assert_ne!(a.id(), c.id());
    }
}
