// SPDX-License-Identifier: GPL-3.0-only
//! The hostile Subsonic server of `infrasonic_e2e::hostile`, for browsers and devices:
//!
//!     cargo run -p infrasonic-e2e --bin hostile-server -- [127.0.0.1:4040]
//!
//! It prints one address per scenario and runs until stopped.

use infrasonic_e2e::hostile::{self, Scenario};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:0".into());
    let server = hostile::start_on(&addr).await?;
    for scenario in Scenario::ALL {
        println!("{:<14} {}", scenario.name(), server.url(scenario));
    }
    tokio::signal::ctrl_c().await
}
