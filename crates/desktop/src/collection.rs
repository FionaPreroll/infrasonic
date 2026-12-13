// SPDX-License-Identifier: GPL-3.0-only
//! The full preset collection of the Lactea fork's releases: its index, and the archive downloaded and checked
//! against it, as the Android app loads them.

use std::io::Write;
use std::path::{Path, PathBuf};

use infrasonic_visualizer::bundle::{BundleIndex, hex};
use sha2::{Digest, Sha256};

/// The releases the collections come from.
const RELEASES: &str = "https://github.com/FionaPreroll/lactea/releases";
/// The largest index read, in bytes.
const MAX_INDEX: usize = 64 * 1024;

/// The file collection `version` is kept in.
pub fn file_name(version: u32) -> String {
    format!("lactea-presets-{version}.zip")
}

/// The version of the collection kept in `dir`, the newest where there are several; 0 for none.
pub fn installed(dir: &Path) -> u32 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let name = e.ok()?.file_name();
            let version = name
                .to_str()?
                .strip_prefix("lactea-presets-")?
                .strip_suffix(".zip")?;
            version.parse::<u32>().ok().filter(|v| *v > 0)
        })
        .max()
        .unwrap_or(0)
}

/// The index of the newest collection.
pub async fn latest() -> Result<BundleIndex, String> {
    infrasonic_subsonic::ensure_crypto_provider();
    let mut response = reqwest::Client::new()
        .get(format!("{RELEASES}/latest/download/lactea-presets.json"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    let mut json = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        json.extend_from_slice(&chunk);
        if json.len() > MAX_INDEX {
            return Err("the index is too large".into());
        }
    }
    let json = String::from_utf8(json).map_err(|e| e.to_string())?;
    BundleIndex::parse(&json).ok_or_else(|| "no collection in the index".into())
}

/// Download the collection `index` names to `to`: exactly its size, with its SHA-256. `progress` hears the percent
/// done.
pub async fn download(index: &BundleIndex, to: &Path, progress: impl Fn(u8)) -> Result<(), String> {
    infrasonic_subsonic::ensure_crypto_provider();
    let url = format!(
        "{RELEASES}/download/presets-v{}/{}",
        index.version, index.archive
    );
    let mut response = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut shown = None;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        total += chunk.len() as u64;
        if total > index.bytes {
            return Err("the download is larger than the index says".into());
        }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        let percent = u8::try_from(total * 100 / index.bytes).unwrap_or(100);
        if shown != Some(percent) {
            shown = Some(percent);
            progress(percent);
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    if total != index.bytes || hex(hash) != index.sha256 {
        return Err("the download is not the collection the index names".into());
    }
    Ok(())
}

/// Where the collection `version` is kept in `dir`, and the file it downloads to first.
pub fn paths(dir: &Path, version: u32) -> (PathBuf, PathBuf) {
    let file = dir.join(file_name(version));
    let part = file.with_extension("zip.part");
    (file, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_collection_kept_counts() {
        let dir = tempfile::tempdir().expect("tmp");
        assert_eq!(installed(dir.path()), 0);
        for name in [
            "lactea-presets-2.zip",
            "lactea-presets-10.zip",
            "lactea-presets-11.zip.part",
            "lactea-presets-x.zip",
            "presets.json",
        ] {
            std::fs::write(dir.path().join(name), b"").expect("written");
        }
        assert_eq!(installed(dir.path()), 10);
        assert_eq!(
            paths(dir.path(), 3).1,
            dir.path().join("lactea-presets-3.zip.part")
        );
    }
}
