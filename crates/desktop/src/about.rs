// SPDX-License-Identifier: GPL-3.0-only
//! What the build tells about itself, and whether the release desktop-latest holds a newer one.
//!
//! CI builds the packages of desktop-latest with `INFRASONIC_BUILD` (the number of commits), `INFRASONIC_COMMIT` and
//! `INFRASONIC_COMMIT_DATE`, and puts a `version.json` with the build and commit beside them. A build without them
//! (from source) has nothing to compare and looks for no update.

use std::ffi::OsStr;

use serde::Deserialize;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: Option<&str> = option_env!("INFRASONIC_BUILD");
pub const COMMIT: Option<&str> = option_env!("INFRASONIC_COMMIT");
pub const DATE: Option<&str> = option_env!("INFRASONIC_COMMIT_DATE");

/// The `version.json` of desktop-latest, and the page to download the packages from.
const LATEST: &str =
    "https://github.com/FionaPreroll/infrasonic/releases/download/desktop-latest/version.json";
pub const RELEASE_PAGE: &str =
    "https://github.com/FionaPreroll/infrasonic/releases/tag/desktop-latest";

/// The largest `version.json` read, in bytes.
const MAX_JSON: usize = 4 * 1024;

/// The build of desktop-latest.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub build: u64,
    pub commit: String,
}

/// This build's number, where CI made it.
pub fn build() -> Option<u64> {
    BUILD?.parse().ok()
}

/// The release a `version.json` describes, or `None` if it describes none.
pub fn parse(json: &[u8]) -> Option<Release> {
    if json.len() > MAX_JSON {
        return None;
    }
    let r: Release = serde_json::from_slice(json).ok()?;
    let hex = (7..=40).contains(&r.commit.len()) && r.commit.bytes().all(|b| b.is_ascii_hexdigit());
    (r.build > 0 && hex).then_some(r)
}

/// The build of desktop-latest.
pub async fn latest() -> Result<Release, String> {
    infrasonic_subsonic::ensure_crypto_provider();
    let mut response = reqwest::Client::new()
        .get(LATEST)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    let mut json = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        json.extend_from_slice(&chunk);
        if json.len() > MAX_JSON {
            break;
        }
    }
    parse(&json).ok_or_else(|| "no build in version.json".into())
}

/// Open a web page or a folder the way the system opens it.
pub fn open(target: impl AsRef<OsStr>) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(program).arg(target).spawn() {
        tracing::warn!("cannot start {program}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_json_is_read_with_limits() {
        assert_eq!(
            parse(br#"{"build": 1234, "commit": "b06b23bbd8c715104256773c5822b98764c38094"}"#),
            Some(Release {
                build: 1234,
                commit: "b06b23bbd8c715104256773c5822b98764c38094".into()
            })
        );
        assert_eq!(parse(br#"{"build": 0, "commit": "b06b23b"}"#), None);
        assert_eq!(parse(br#"{"build": 3, "commit": "<b>hi</b>"}"#), None);
        assert_eq!(parse(b"not json"), None);
        let long = format!(
            r#"{{"build": 3, "commit": "b06b23b", "x": "{}"}}"#,
            "a".repeat(MAX_JSON)
        );
        assert_eq!(parse(long.as_bytes()), None);
    }
}
