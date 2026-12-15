// SPDX-License-Identifier: GPL-3.0-only
//! The laptop's battery, for the full-screen visualizer (VIS-battery) and its saving energy while the battery runs
//! low (VIS-power): read every half minute on a thread of its own, as long as there is one.

use std::time::Duration;

use starship_battery::{Manager, State};
use tokio::sync::mpsc::UnboundedSender;

use crate::desktop::Msg;

/// How often the battery is read.
const EVERY: Duration = Duration::from_secs(30);
/// Below this many percent the battery runs low: full screen shows it (as chosen) and the visualizer saves energy.
pub const LOW: u8 = 20;

/// The batteries together: how full, in percent, and whether the laptop is on power.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub charging: bool,
}

impl Level {
    /// Running on a battery that is low.
    pub fn low(self) -> bool {
        !self.charging && self.percent < LOW
    }
}

/// Send the battery as [`Msg::Battery`] now and whenever it changes; nothing where there is none.
pub fn watch(to: UnboundedSender<Msg>) {
    let spawned = std::thread::Builder::new()
        .name("battery".into())
        .spawn(move || {
            let manager = match Manager::new() {
                Ok(m) => m,
                Err(e) => {
                    tracing::debug!("no battery: {e}");
                    return;
                }
            };
            let mut last = None;
            loop {
                let now = read(&manager);
                if now.is_none() && last.is_none() {
                    // A desktop computer: nothing to follow.
                    return;
                }
                if now != last {
                    if to.send(Msg::Battery(now)).is_err() {
                        return;
                    }
                    last = now;
                }
                std::thread::sleep(EVERY);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("the battery is not followed: {e}");
    }
}

fn read(manager: &Manager) -> Option<Level> {
    let batteries: Vec<_> = manager
        .batteries()
        .ok()?
        .filter_map(|b| b.inspect_err(|e| tracing::debug!("battery: {e}")).ok())
        .collect();
    let charges: Vec<(f32, State)> = batteries
        .iter()
        .map(|b| (b.state_of_charge().value, b.state()))
        .collect();
    level(&charges)
}

/// The level of batteries by their charge (0 to 1) and state: their mean, charging unless one discharges.
fn level(charges: &[(f32, State)]) -> Option<Level> {
    if charges.is_empty() {
        return None;
    }
    let mean = charges.iter().map(|(c, _)| c).sum::<f32>() / charges.len() as f32;
    Some(Level {
        percent: (mean.clamp(0.0, 1.0) * 100.0).round() as u8,
        charging: !charges.iter().any(|(_, s)| *s == State::Discharging),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batteries_make_one_level() {
        assert_eq!(level(&[]), None);
        let one = level(&[(0.184, State::Discharging)]).expect("a level");
        assert_eq!(
            one,
            Level {
                percent: 18,
                charging: false
            }
        );
        assert!(one.low());
        let two = level(&[(0.1, State::Charging), (0.2, State::Full)]).expect("a level");
        assert_eq!(
            two,
            Level {
                percent: 15,
                charging: true
            }
        );
        assert!(!two.low());
        assert!(!level(&[(0.5, State::Discharging)]).expect("a level").low());
    }
}
