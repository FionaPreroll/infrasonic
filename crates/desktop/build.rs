// SPDX-License-Identifier: GPL-3.0-only
//! The window's components (`ui/`) on the shared design tokens (`design/tokens.slint`), with the German texts that
//! `texts/texts.py` writes to `lang/`.

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_include_paths(vec![std::path::PathBuf::from("../../design")])
        .with_bundled_translations("lang")
        // A text is looked up by its English alone, as in the other players (texts/desktop.toml).
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        panic!("{e}");
    }
}
