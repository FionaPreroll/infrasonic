// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer worker program (loaded by `www/visualizer.js`).

fn main() {
    #[cfg(target_arch = "wasm32")]
    infrasonic_web::vis_worker::start();
}
