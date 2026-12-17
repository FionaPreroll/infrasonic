// SPDX-License-Identifier: GPL-3.0-only
//! Servers: a profile filled in on the settings page, checked against its server, and what went wrong told for
//! the field that caused it.

use infrasonic_core::Profile;
use infrasonic_core::config::AuthMethod;
use infrasonic_subsonic as ss;

/// The form for adding or changing a server, as filled in.
#[derive(Debug, Clone, Default)]
pub struct Form {
    /// The profile being changed; none for a new one.
    pub editing: Option<String>,
    pub name: String,
    pub url: String,
    pub api_key: bool,
    pub user: String,
    /// Empty while changing a profile: the password stays as it is.
    pub password: String,
    pub key: String,
    pub self_signed: bool,
    pub plain: bool,
    /// The certificate (SHA-256, hex) that an earlier check of this address saw and showed: a
    /// new profile trusts this one, so that another one on saving fails instead of being pinned.
    pub seen: Option<String>,
}

/// Where a check went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Address,
    Login,
    Certificate,
    /// The server answered, but not as a Subsonic server does.
    Other,
}

/// A form whose server answered: the profile to keep, the password to keep apart from it, and the server's name
/// and version.
#[derive(Debug, Clone)]
pub struct Checked {
    pub name: String,
    pub profile: Profile,
    pub password: Option<String>,
    pub server: String,
    /// The certificate was trusted on first use in this check: it has not been shown yet.
    pub first_use: bool,
}

/// `ab12cd…` → `AB:12:CD:…`, as certificate viewers show fingerprints.
pub fn grouped_fingerprint(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).to_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

impl Form {
    /// The form for the profile `name`.
    pub fn of(name: &str, p: &Profile) -> Self {
        Self {
            editing: Some(name.to_string()),
            name: name.to_string(),
            url: p.url.clone(),
            api_key: p.auth == AuthMethod::ApiKey,
            user: p.username.clone(),
            password: String::new(),
            key: p.api_key.clone().unwrap_or_default(),
            self_signed: p.certificate.is_some(),
            plain: p.auth == AuthMethod::Plain,
            seen: None,
        }
    }

    /// Ask the server, with the password of `kept` (the profile being changed) where none is filled in.
    pub async fn check(self, kept: Option<Profile>) -> Result<Checked, (Field, String)> {
        let url = self.url.trim().trim_end_matches('/').to_string();
        let password = match (&kept, self.password.is_empty()) {
            (Some(p), true) => match infrasonic_core::config::resolve_auth(&self.name, p) {
                Ok(ss::Auth::Token { password, .. } | ss::Auth::Plain { password, .. }) => password,
                _ => String::new(),
            },
            _ => self.password.clone(),
        };
        let username = self.user.trim().to_string();
        let auth = if self.api_key {
            ss::Auth::ApiKey {
                key: self.key.trim().to_string(),
            }
        } else if self.plain {
            ss::Auth::Plain {
                username,
                password: password.clone(),
            }
        } else {
            ss::Auth::Token {
                username,
                password: password.clone(),
            }
        };
        let mut builder = ss::Client::builder(&url, auth).client_name("infrasonic");
        // The certificate the profile trusts already, or the one an earlier check showed, or on
        // first use the one the server shows.
        let pin = (kept.as_ref().and_then(|p| p.certificate.clone())).or(self.seen.clone());
        let first_use = self.self_signed && pin.is_none();
        if self.self_signed {
            builder = builder.trust_own_certificate(pin.as_deref());
        }
        let client = builder.build().map_err(|e| failed(&e))?;
        let info = client.connect().await.map_err(|e| failed(&e))?;
        let name = match self.name.trim() {
            "" => url::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| url.clone()),
            n => n.to_string(),
        };
        let server = [info.server_type.clone(), info.server_version.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        Ok(Checked {
            name,
            profile: Profile {
                url,
                username: if self.api_key {
                    String::new()
                } else {
                    self.user.trim().to_string()
                },
                api_key: self.api_key.then(|| self.key.trim().to_string()),
                auth: if self.api_key {
                    AuthMethod::ApiKey
                } else if self.plain {
                    AuthMethod::Plain
                } else {
                    AuthMethod::Token
                },
                certificate: self.self_signed.then(|| client.certificate()).flatten(),
                password_command: kept.and_then(|p| p.password_command),
                password: None,
            },
            password: (!self.api_key).then_some(password),
            server: if server.is_empty() {
                format!("Subsonic {}", info.version)
            } else {
                server
            },
            first_use,
        })
    }
}

/// The field that `e` is about, and the error in words for the log.
fn failed(e: &ss::Error) -> (Field, String) {
    let field = match e {
        ss::Error::Url(_) => Field::Address,
        ss::Error::Tls(_) => Field::Certificate,
        ss::Error::Http(h) if mentions_certificate(h) => Field::Certificate,
        ss::Error::Http(h) if h.status().is_some_and(|s| s.as_u16() == 401) => Field::Login,
        ss::Error::Http(_) => Field::Address,
        e if e.is_auth_error() => Field::Login,
        _ => Field::Other,
    };
    (field, e.to_string())
}

/// Whether a request failed for the server's certificate.
fn mentions_certificate(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut source = Some(e);
    while let Some(e) = source {
        if e.to_string().to_lowercase().contains("certificate") {
            return true;
        }
        source = e.source();
    }
    false
}

/// What the server is called beside its address in the list: the address and user.
pub fn address(p: &Profile) -> String {
    crate::desktop::join(&[p.url.clone(), p.username.clone()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_show_as_certificate_viewers_do() {
        assert_eq!(grouped_fingerprint("ab12cd"), "AB:12:CD");
        assert_eq!(grouped_fingerprint(""), "");
    }

    #[tokio::test]
    async fn a_wrong_address_is_the_address() {
        let form = Form {
            url: "not a url".into(),
            user: "me".into(),
            password: "pw".into(),
            ..Form::default()
        };
        let (field, _) = form.check(None).await.expect_err("no server");
        assert_eq!(field, Field::Address);
        let form = Form {
            url: "http://127.0.0.1:9".into(),
            user: "me".into(),
            password: "pw".into(),
            ..Form::default()
        };
        let (field, _) = form.check(None).await.expect_err("nobody listens");
        assert_eq!(field, Field::Address);
    }

    /// An HTTPS server on localhost with the certificate `testdata/tls/<name>` that answers every
    /// request with a successful `ping`.
    async fn tls_server(name: &str) -> String {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let tls = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/tls");
        ss::ensure_crypto_provider();
        let cert = CertificateDer::from_pem_file(format!("{tls}/{name}.crt")).expect("cert");
        let key = PrivateKeyDer::from_pem_file(format!("{tls}/{name}.key")).expect("key");
        let provider = std::sync::Arc::new(ss::crypto_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("server config");
        let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut tls) = acceptor.accept(tcp).await else {
                        return;
                    };
                    let _ = tls.read(&mut [0u8; 4096]).await;
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
                    let answer = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = tls.write_all(answer.as_bytes()).await;
                    let _ = tls.shutdown().await;
                });
            }
        });
        format!("https://localhost:{port}")
    }

    /// Saving a new profile pins the certificate the check showed, not whatever answers then.
    #[tokio::test]
    async fn saving_trusts_the_certificate_the_check_showed() {
        let form = Form {
            url: tls_server("server").await,
            api_key: true,
            key: "k".into(),
            self_signed: true,
            ..Form::default()
        };
        let shown = form.clone().check(None).await.expect("first use");
        assert!(shown.first_use, "the first check shows the certificate");
        let seen = shown.profile.certificate.clone().expect("a certificate");

        let saved = Form {
            seen: Some(seen.clone()),
            ..form.clone()
        };
        let saved = saved.check(None).await.expect("the same server");
        assert!(!saved.first_use);
        assert_eq!(saved.profile.certificate.as_ref(), Some(&seen));

        // Someone else answers when saving: refused, nothing pinned.
        let other = Form {
            url: tls_server("other").await,
            seen: Some(seen),
            ..form
        };
        let (field, _) = other.check(None).await.expect_err("another certificate");
        assert_eq!(field, Field::Certificate);
    }

    #[test]
    fn a_profile_fills_the_form_without_its_password() {
        let p = Profile {
            url: "https://music.example.org".into(),
            username: "fiona".into(),
            password: Some("secret".into()),
            certificate: Some("ab:cd".into()),
            ..Profile::default()
        };
        let f = Form::of("home", &p);
        assert_eq!(f.editing.as_deref(), Some("home"));
        assert!(f.password.is_empty() && f.self_signed && !f.api_key);
        assert_eq!(address(&p), "https://music.example.org · fiona");
    }
}
