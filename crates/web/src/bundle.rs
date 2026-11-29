// SPDX-License-Identifier: GPL-3.0-only
//! The full preset collection as the player's own site offers it (`scripts/web.sh` puts the
//! release's archive and its index next to the player), and the checks an archive passes before
//! the visualizer reads it from the browser's storage: the collection's size and SHA-256 from
//! the index, and every file in it against the collection's own `manifest.json`, as the Android
//! app checks them. An archive the user picks without a manifest only has to hold presets.

use std::collections::HashMap;
use std::sync::Arc;

use infrasonic_visualizer::{Archive, Collections};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Where the site keeps the collection's index.
pub const INDEX: &str = "visualizer/lactea-presets.json";
/// The largest archive kept, and the most its files may unpack to.
pub const MAX_ARCHIVE: u64 = 128 << 20;
const MAX_EXPANDED: u64 = 512 << 20;
/// The largest manifest read.
const MAX_MANIFEST: u64 = 16 << 20;

/// The collection's index, `lactea-presets.json`, as the Lactea fork's release has it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BundleIndex {
    pub version: u32,
    pub archive: String,
    pub sha256: String,
    pub bytes: u64,
    pub presets: u32,
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl BundleIndex {
    /// The index in `json`, if it is one of schema 1 that names its own archive.
    pub fn parse(json: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Raw {
            schema: u32,
            #[serde(flatten)]
            index: BundleIndex,
        }
        let raw: Raw = serde_json::from_str(json).ok()?;
        let i = raw.index;
        (raw.schema == 1
            && i.version > 0
            && is_sha256(&i.sha256)
            && (1..=MAX_ARCHIVE).contains(&i.bytes)
            && i.archive == format!("lactea-presets-{}.zip", i.version))
        .then_some(i)
    }

    /// The archive's address on the site.
    pub fn url(&self) -> String {
        format!("visualizer/{}", self.archive)
    }

    /// Its size in megabytes, with one decimal.
    pub fn megabytes(&self) -> String {
        format!("{:.1}", self.bytes as f64 / (1024.0 * 1024.0))
    }
}

/// SHA-256 of what was fed, as lower-case hex.
pub fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// A path that stays inside a collection: `presets/…`, `textures/…` or `NOTICE.md`.
fn safe(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    path.len() <= 1024
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && parts
            .iter()
            .all(|p| !p.is_empty() && *p != "." && *p != "..")
        && (matches!(parts[0], "presets" | "textures") && parts.len() >= 2 || path == "NOTICE.md")
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    version: u32,
    presets: Vec<Listed>,
    textures: Vec<Listed>,
    notice: Listed,
}

#[derive(Deserialize)]
struct Listed {
    path: String,
    bytes: u64,
    sha256: String,
}

/// Check `archive` and say how many presets it holds. With a `manifest.json` (a collection of
/// the Lactea fork, of `version` if given) every file must be listed there with its size and
/// SHA-256 and nothing else may be in it; without one it only has to hold presets.
pub fn check(archive: &Arc<Archive>, version: Option<u32>) -> Result<usize, String> {
    let names: Vec<&str> = archive.names().collect();
    let Some(at) = names.iter().position(|n| *n == "manifest.json") else {
        if version.is_some() {
            return Err("no manifest".into());
        }
        return presets(archive);
    };
    let text = archive.read(at, MAX_MANIFEST)?;
    let m: Manifest = serde_json::from_slice(&text).map_err(|e| format!("manifest: {e}"))?;
    if m.schema != 1 || version.is_some_and(|v| v != m.version) {
        return Err("manifest of another collection".into());
    }
    let mut expected = HashMap::new();
    for l in m.presets.iter().chain(&m.textures).chain([&m.notice]) {
        if !safe(&l.path) || !is_sha256(&l.sha256) || expected.insert(l.path.as_str(), l).is_some()
        {
            return Err(format!("invalid manifest entry {}", l.path));
        }
    }
    if expected.len() > infrasonic_visualizer::archive::MAX_ENTRIES {
        return Err("too many files".into());
    }
    let mut total = 0u64;
    let mut seen = 0;
    for (i, name) in names.iter().enumerate() {
        if name.ends_with('/') || *name == "manifest.json" {
            continue;
        }
        let l = expected
            .get(name)
            .ok_or_else(|| format!("unexpected file {name}"))?;
        total += l.bytes;
        if total > MAX_EXPANDED {
            return Err("collection larger than allowed".into());
        }
        let bytes = archive.read(i, l.bytes)?;
        let mut h = Sha256::new();
        h.update(&bytes);
        if bytes.len() as u64 != l.bytes || hex(h) != l.sha256 {
            return Err(format!("{name} does not match the manifest"));
        }
        seen += 1;
    }
    if seen != expected.len() {
        return Err("files missing from the collection".into());
    }
    presets(archive)
}

fn presets(archive: &Arc<Archive>) -> Result<usize, String> {
    match Collections::archives(vec![Arc::clone(archive)]).len() {
        0 => Err("no presets in the archive".into()),
        n => Ok(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a ZIP archive that stores `files` uncompressed.
    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut dir = Vec::new();
        for (name, data) in files {
            let crc = crc32(data);
            let header = out.len() as u32;
            let fields = |central: bool| {
                let mut f = Vec::new();
                if central {
                    f.extend(20u16.to_le_bytes());
                }
                f.extend(20u16.to_le_bytes());
                f.extend([0; 8]);
                f.extend(crc.to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend((name.len() as u16).to_le_bytes());
                f.extend(0u16.to_le_bytes());
                f
            };
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend(fields(false));
            out.extend(name.as_bytes());
            out.extend(*data);
            dir.extend(0x0201_4b50u32.to_le_bytes());
            dir.extend(fields(true));
            dir.extend([0; 10]);
            dir.extend(header.to_le_bytes());
            dir.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        let n = files.len() as u16;
        out.extend(&dir);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0; 4]);
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn sha(b: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(b);
        hex(h)
    }

    fn manifest(files: &[(&str, &[u8])], version: u32) -> String {
        let entry = |(p, b): &(&str, &[u8])| {
            format!(
                "{{\"path\":\"{p}\",\"bytes\":{},\"sha256\":\"{}\"}}",
                b.len(),
                sha(b)
            )
        };
        let pick = |prefix: &str| {
            files
                .iter()
                .filter(|(p, _)| p.starts_with(prefix))
                .map(entry)
                .collect::<Vec<_>>()
                .join(",")
        };
        let notice = files
            .iter()
            .find(|(p, _)| *p == "NOTICE.md")
            .map(entry)
            .unwrap_or_default();
        format!(
            "{{\"schema\":1,\"version\":{version},\"presets\":[{}],\"textures\":[{}],\"notice\":{notice}}}",
            pick("presets/"),
            pick("textures/")
        )
    }

    fn open(files: &[(&str, &[u8])]) -> Arc<Archive> {
        Arc::new(Archive::open(Box::new(stored_zip(files))).expect("archive"))
    }

    #[test]
    fn the_index_names_its_own_archive() {
        let ok = r#"{"archive":"lactea-presets-1.zip","bytes":31454222,"expanded_bytes":112416346,"presets":9192,
            "schema":1,"sha256":"70363295b2bb2d50fa40f0e526bd3120c80718acd5d1d333520c447f476b0b22","textures":43,
            "url":"https://github.com/FionaPreroll/lactea/releases/download/presets-v1/lactea-presets-1.zip","version":1}"#;
        let i = BundleIndex::parse(ok).expect("index");
        assert_eq!(
            (i.url(), i.megabytes()),
            ("visualizer/lactea-presets-1.zip".into(), "30.0".into())
        );
        for bad in [
            ok.replace("\"schema\":1", "\"schema\":2"),
            ok.replace("lactea-presets-1.zip\",\"bytes", "../x.zip\",\"bytes"),
            ok.replace("70363295", "XX363295"),
            ok.replace("31454222", "0"),
        ] {
            assert_eq!(BundleIndex::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_collection_matches_its_manifest_file_by_file() {
        let files: Vec<(&str, &[u8])> = vec![
            ("NOTICE.md", b"notes"),
            ("presets/A/one.milk", b"[preset00]\n"),
            ("presets/B/two.milk", b"[preset00]\nzoom=1\n"),
            ("textures/x.png", b"png"),
        ];
        let m = manifest(&files, 3);
        let mut all = files.clone();
        all.push(("manifest.json", m.as_bytes()));
        assert_eq!(check(&open(&all), Some(3)), Ok(2));
        assert_eq!(check(&open(&all), None), Ok(2));
        assert!(check(&open(&all), Some(4)).is_err(), "another version");
        // a changed, an extra and a missing file
        let mut changed = all.clone();
        changed[1].1 = b"[preset00]\nzoom=2";
        assert!(check(&open(&changed), None).is_err());
        let mut extra = all.clone();
        extra.push(("presets/C/three.milk", b"x"));
        assert!(check(&open(&extra), None).is_err());
        let missing: Vec<_> = all
            .iter()
            .filter(|f| f.0 != "textures/x.png")
            .cloned()
            .collect();
        assert!(check(&open(&missing), None).is_err());
        let evil = manifest(&[("presets/../../x.milk", b"x")], 3);
        assert!(check(&open(&[("manifest.json", evil.as_bytes())]), None).is_err());
    }

    #[test]
    fn an_archive_of_its_own_needs_presets_only() {
        assert_eq!(
            check(&open(&[("mine.milk", b"x"), ("readme.txt", b"y")]), None),
            Ok(1)
        );
        assert!(check(&open(&[("readme.txt", b"y")]), None).is_err());
        assert!(
            check(&open(&[("mine.milk", b"x")]), Some(1)).is_err(),
            "the full collection needs its manifest"
        );
    }
}
