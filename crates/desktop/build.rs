// SPDX-License-Identifier: GPL-3.0-only
//! The window's components (`ui/`) on the shared design tokens (`ui/tokens.slint`, which `design/tokens.py` writes),
//! with the German texts that `texts/texts.py` writes to `lang/`; and the visualizer's starter presets, the ones the
//! Android app ships, built in (`starter.rs`). What comes from the other players is copied to `assets/` by
//! `scripts/desktop-assets.sh`, so that the crate on crates.io holds it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The starter presets and their notice.
const STARTER: &str = "assets/visualizer";

fn main() {
    starter_presets();
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("lang")
        // A text is looked up by its English alone, as in the other players (texts/desktop.toml).
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // The names of the components, by which the tests find the window's controls (`ui_tests/controls.rs`).
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        panic!("{e}");
    }
}

/// `starter.rs` in `OUT_DIR`: every file under [`STARTER`] by its path there, and a stamp of them all.
fn starter_presets() {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.expect("a directory entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, files);
            } else {
                files.push(path);
            }
        }
    }
    let root = std::fs::canonicalize(STARTER).expect("the starter presets");
    println!("cargo:rerun-if-changed={STARTER}");
    let mut files = Vec::new();
    walk(&root, &mut files);
    // FNV-1a over the paths and contents: a new set of presets replaces the one unpacked before.
    let mut stamp: u64 = 0xcbf2_9ce4_8422_2325;
    let mut code = String::from("pub const STARTER: &[(&str, &[u8])] = &[\n");
    for path in &files {
        let name = path
            .strip_prefix(&root)
            .expect("under the root")
            .to_str()
            .expect("a UTF-8 path")
            .replace('\\', "/");
        let bytes = std::fs::read(path).expect("a starter preset");
        for b in name.bytes().chain(bytes) {
            stamp = (stamp ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        let _ = writeln!(
            code,
            "    ({name:?}, include_bytes!({:?})),",
            path.display().to_string()
        );
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let _ = writeln!(
        code,
        "];\npub const STARTER_STAMP: &str = \"{stamp:016x}\";"
    );
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("starter.rs"), code).expect("starter.rs");
}
