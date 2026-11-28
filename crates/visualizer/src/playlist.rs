// SPDX-License-Identifier: GPL-3.0-only
//! The presets of the collections the visualizer reads.

use std::path::{Path, PathBuf};

/// Preset collections: each a directory with `presets/` (`.milk` files, subfolders too) and `textures/`. A preset is
/// known by its path below `presets/`, such as `Fractal/Name.milk`, so that favourites and lists outlast an update of
/// the collection. Later collections win when two hold a preset or a texture of the same name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Collections {
    roots: Vec<PathBuf>,
    /// Preset ids and their files, sorted by id.
    presets: Vec<(String, PathBuf)>,
}

/// Presets one collection may hold: the bundles hold about 9,000.
const MAX_PRESETS: usize = 50_000;
/// Directory levels searched below `presets/` (the bundles use one level of categories).
const MAX_DEPTH: usize = 4;
/// Largest preset file read; the largest of the Cream of the Crop collection has 120 KB.
pub(crate) const MAX_PRESET_BYTES: u64 = 1 << 20;

impl Collections {
    /// Find the presets of `roots` now; directories that do not exist are skipped.
    pub fn scan(roots: &[PathBuf]) -> Self {
        let mut presets = Vec::new();
        for root in roots.iter().rev() {
            find_presets(&root.join("presets"), "", 0, &mut presets);
        }
        // stable: of two with the same id, the one of the later collection stays
        presets.sort_by(|a, b| a.0.cmp(&b.0));
        presets.dedup_by(|a, b| a.0 == b.0);
        presets.truncate(MAX_PRESETS);
        Self {
            roots: roots.to_vec(),
            presets,
        }
    }

    /// Ids of the presets, sorted.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.presets.iter().map(|(id, _)| id.as_str())
    }

    pub fn len(&self) -> usize {
        self.presets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    /// The file of preset `id`.
    pub(crate) fn path(&self, id: &str) -> Option<&Path> {
        let i = self
            .presets
            .binary_search_by(|(p, _)| p.as_str().cmp(id))
            .ok()?;
        Some(&self.presets[i].1)
    }

    /// Collections that hold presets of these ids, for the tests.
    #[cfg(test)]
    pub(crate) fn of(ids: &[&str]) -> Self {
        let mut presets: Vec<_> = ids
            .iter()
            .map(|id| ((*id).to_owned(), PathBuf::from(id)))
            .collect();
        presets.sort();
        Self {
            roots: Vec::new(),
            presets,
        }
    }

    /// Texture directories, the one that wins first.
    pub fn texture_dirs(&self) -> Vec<PathBuf> {
        self.roots
            .iter()
            .rev()
            .map(|r| r.join("textures"))
            .filter(|d| d.is_dir())
            .collect()
    }
}

/// Add the presets in `dir` to `out`, with ids that start with `prefix`.
fn find_presets(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if out.len() >= MAX_PRESETS {
            return;
        }
        // no symlinks: a collection is a plain directory tree the app wrote itself
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        let id = format!("{prefix}{}", e.file_name().to_string_lossy());
        if kind.is_dir() && depth < MAX_DEPTH {
            find_presets(&path, &format!("{id}/"), depth + 1, out);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("milk"))
            && e.metadata().is_ok_and(|m| m.len() <= MAX_PRESET_BYTES)
        {
            out.push((id, path));
        }
    }
}

/// Display name of a preset: the file name without `.milk`.
pub(crate) fn preset_name(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path, bytes: usize) {
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, vec![b'x'; bytes]).expect("write");
    }

    #[test]
    fn finds_presets_in_category_folders_of_every_collection() {
        let a = tempfile::tempdir().expect("tmp");
        let b = tempfile::tempdir().expect("tmp");
        touch(&a.path().join("presets/one.milk"), 10);
        touch(&a.path().join("presets/Fractal/two.MILK"), 10);
        touch(&a.path().join("presets/Dancer/three.milk"), 10);
        touch(&a.path().join("presets/notes.txt"), 10);
        touch(&b.path().join("presets/Dancer/three.milk"), 20);
        touch(
            &b.path().join("presets/huge.milk"),
            MAX_PRESET_BYTES as usize + 1,
        );
        std::fs::create_dir_all(b.path().join("textures")).expect("mkdir");
        let c = Collections::scan(&[a.path().into(), b.path().into(), "/nonexistent".into()]);
        let ids: Vec<&str> = c.ids().collect();
        assert_eq!(ids, ["Dancer/three.milk", "Fractal/two.MILK", "one.milk"]);
        // the later collection wins
        assert_eq!(
            c.path("Dancer/three.milk"),
            Some(b.path().join("presets/Dancer/three.milk").as_path())
        );
        assert_eq!(c.path("Dancer/four.milk"), None);
        // only b has textures; the last collection comes first
        assert_eq!(c.texture_dirs(), vec![b.path().join("textures")]);
    }
}
