// SPDX-License-Identifier: GPL-3.0-only
//! TLS 1.3 with the TV's raw public key, pinned by the phone.

use std::sync::Arc;

use parking_lot::Mutex;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::server::AlwaysResolvesServerRawPublicKeys;
use rustls::{
    CertificateError, ClientConfig, ConnectionCommon, DigitallySignedStruct, ServerConfig,
    SignatureScheme,
};

use crate::Result;
use crate::identity::{Identity, key_id};

const EXPORTER_LABEL: &[u8] = b"EXPORTER-infrasonic-pairing";

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub(crate) fn server_config(identity: &Identity) -> Result<Arc<ServerConfig>> {
    let config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
            identity.certified_key(),
        )));
    Ok(Arc::new(config))
}

/// A client that accepts the TV whose key has the id `pinned`, or while pairing (`None`) any
/// key, which it then remembers ([`PinnedKey::seen`]).
pub(crate) fn client_config(pinned: Option<String>) -> Result<(Arc<ClientConfig>, Arc<PinnedKey>)> {
    let verifier = Arc::new(PinnedKey {
        pinned,
        seen: Mutex::new(None),
        algorithms: provider().signature_verification_algorithms,
    });
    let config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    Ok((Arc::new(config), verifier))
}

/// 32 bytes both ends of this TLS connection, and only they, can compute.
pub(crate) fn exporter<D>(conn: &ConnectionCommon<D>) -> Result<[u8; 32]> {
    Ok(conn.export_keying_material([0u8; 32], EXPORTER_LABEL, None)?)
}

#[derive(Debug)]
pub(crate) struct PinnedKey {
    pinned: Option<String>,
    seen: Mutex<Option<String>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PinnedKey {
    /// Id of the key the TV presented.
    pub(crate) fn seen(&self) -> Option<String> {
        self.seen.lock().clone()
    }
}

impl ServerCertVerifier for PinnedKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let id = key_id(end_entity.as_ref());
        if self.pinned.as_ref().is_some_and(|p| *p != id) {
            return Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        *self.seen.lock() = Some(id);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not offered".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}
