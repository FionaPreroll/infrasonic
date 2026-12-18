// SPDX-License-Identifier: GPL-3.0-only
//! A worker of another build than the page ([`crate::protocol`]): the page reloads, so that page
//! and workers come from the same deployment again. Once per worker build and tab: should the
//! reload still bring the old page (a cache in between), the page says so instead of reloading
//! over and over. The browser test checks both (`crates/web/tests/browser.mjs`).

use crate::i18n::t;

/// Where the tab notes the worker build it reloaded for (session storage: this tab only).
const RELOADED_FOR: &str = "infrasonic.reloaded-for";

/// A worker of `build` answered that the page is of another build. Reloads the page, or returns
/// what to tell the user when it already did for this build.
pub fn newer_worker(build: &str) -> Option<String> {
    tracing::warn!(
        "a worker of build {build} does not match the page ({})",
        crate::protocol::BUILD
    );
    let window = web_sys::window()?;
    let storage = window.session_storage().ok().flatten();
    let before = storage
        .as_ref()
        .and_then(|s| s.get_item(RELOADED_FOR).ok().flatten());
    // Without storage the tab could not tell a second time from the first: it asks instead.
    if let Some(s) = &storage
        && before.as_deref() != Some(build)
        && s.set_item(RELOADED_FOR, build).is_ok()
        && window.location().reload().is_ok()
    {
        return None;
    }
    Some(t("error.stale_page"))
}
