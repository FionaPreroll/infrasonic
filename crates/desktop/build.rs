// SPDX-License-Identifier: GPL-3.0-only
//! The window's components (`ui/`) on the shared design tokens (`design/tokens.slint`).

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_include_paths(vec![std::path::PathBuf::from("../../design")]);
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        panic!("{e}");
    }
}
