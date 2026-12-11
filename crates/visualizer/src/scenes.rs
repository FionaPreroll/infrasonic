// SPDX-License-Identifier: GPL-3.0-only
//! The scenes, the oscilloscope and the waterfall, as Settings › Visualizer sets them in every
//! player.

use infrasonic_core::settings::{self as shared, Visualizer};

use crate::{Afterglow, OscilloscopeSettings, Scheme, ScopeView, WaterfallSettings};

/// The scenes' settings from `v`, with the colours of the cover that plays (dark, bright) for
/// the cover scheme; without a cover it is gray.
pub fn scenes(
    v: &Visualizer,
    cover: Option<([u8; 3], [u8; 3])>,
) -> (OscilloscopeSettings, WaterfallSettings) {
    let scheme = |s: shared::Scheme| match s {
        shared::Scheme::Phosphor => Scheme::Phosphor,
        shared::Scheme::Amber => Scheme::Amber,
        shared::Scheme::Ice => Scheme::Ice,
        shared::Scheme::Fire => Scheme::Fire,
        shared::Scheme::Magma => Scheme::Magma,
        shared::Scheme::Viridis => Scheme::Viridis,
        shared::Scheme::Rainbow => Scheme::Rainbow,
        shared::Scheme::Gray => Scheme::Gray,
        shared::Scheme::Cover => cover.map_or(Scheme::Gray, |(dark, bright)| Scheme::Cover {
            dark,
            bright,
        }),
    };
    let oscilloscope = OscilloscopeSettings {
        view: match v.scope_view {
            shared::ScopeView::Wave => ScopeView::Wave,
            shared::ScopeView::Stereo => ScopeView::Stereo,
            shared::ScopeView::Xy => ScopeView::Xy,
        },
        afterglow: match v.afterglow {
            shared::Afterglow::Off => Afterglow::Off,
            shared::Afterglow::Short => Afterglow::Short,
            shared::Afterglow::Long => Afterglow::Long,
        },
        grid: v.grid,
        bold: v.bold,
        scheme: scheme(v.scope_scheme),
    };
    let waterfall = WaterfallSettings {
        seconds: v.fall_seconds.clamp(1, 60) as f32,
        scheme: scheme(v.fall_scheme),
    };
    (oscilloscope, waterfall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_scheme_takes_the_cover_or_is_gray() {
        let v = Visualizer {
            scope_scheme: shared::Scheme::Cover,
            fall_scheme: shared::Scheme::Ice,
            fall_seconds: 0,
            ..Visualizer::default()
        };
        let (scope, fall) = scenes(&v, None);
        assert_eq!(
            (scope.scheme, fall.scheme, fall.seconds),
            (Scheme::Gray, Scheme::Ice, 1.0)
        );
        let cover = ([1, 2, 3], [4, 5, 6]);
        let (scope, _) = scenes(&v, Some(cover));
        assert_eq!(
            scope.scheme,
            Scheme::Cover {
                dark: [1, 2, 3],
                bright: [4, 5, 6]
            }
        );
    }
}
