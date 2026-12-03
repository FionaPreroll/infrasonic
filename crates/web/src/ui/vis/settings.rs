// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's section of the settings page, and the controls it shares with the preset
//! sheet.

use leptos::prelude::*;

use super::collections::Collections;
use super::supported;
use crate::i18n::{t, tf};
use crate::store::{MAX_PICTURE_DELAY_MS, SceneScheme, VisPrefs};
use crate::ui::app;

/// Buttons that pick one of `options` (value, label key) for a setting.
pub fn choice<T: PartialEq + Copy + Send + Sync + 'static>(
    label: &'static str,
    options: Vec<(T, &'static str)>,
    get: fn(&VisPrefs) -> T,
    set: fn(&mut VisPrefs, T),
) -> impl IntoView {
    let vis = app().vis;
    view! {
        <div class="vis-choice">
            <span class="muted">{t(label)}</span>
            {options.into_iter().map(|(v, key)| view! {
                <button class="chip" class:on=move || vis.prefs.with(|p| get(p) == v) on:click=move |_| vis.set(|p| set(p, v))>
                    {t(key)}
                </button>
            }).collect_view()}
        </div>
    }
}

pub fn toggle(
    label: &'static str,
    get: fn(&VisPrefs) -> bool,
    set: fn(&mut VisPrefs, bool),
) -> impl IntoView {
    let vis = app().vis;
    view! {
        <label class="check">
            <input type="checkbox" prop:checked=move || vis.prefs.with(get)
                on:change=move |ev| { let on = event_target_checked(&ev); vis.set(|p| set(p, on)); }/>
            {t(label)}
        </label>
    }
}

/// The colour schemes, each as a strip of its colours.
pub fn schemes(
    get: fn(&VisPrefs) -> SceneScheme,
    set: fn(&mut VisPrefs, SceneScheme),
) -> impl IntoView {
    let vis = app().vis;
    view! {
        <div class="vis-choice">
            <span class="muted">{t("vis.colours")}</span>
            {SceneScheme::ALL.into_iter().map(|s| {
                let strip = move || {
                    let table = infrasonic_visualizer::scheme_colours(s.scheme(vis.cover.get()));
                    let stops: Vec<String> = table.chunks(4).step_by(32).chain(table.chunks(4).last())
                        .map(|c| format!("rgb({},{},{})", c[0], c[1], c[2])).collect();
                    format!("linear-gradient(90deg,{})", stops.join(","))
                };
                view! {
                    <button class="chip scheme" class:on=move || vis.prefs.with(|p| get(p) == s)
                        on:click=move |_| vis.set(|p| set(p, s))>
                        <span class="strip" style:background=strip></span>{t(s.label())}
                    </button>
                }
            }).collect_view()}
        </div>
    }
}

/// A slider for a number setting, with its value shown by `show`.
fn slider(
    label: &'static str,
    range: (u32, u32, u32),
    get: fn(&VisPrefs) -> u32,
    set: fn(&mut VisPrefs, u32),
    show: fn(u32) -> String,
) -> impl IntoView {
    let vis = app().vis;
    let (min, max, step) = range;
    view! {
        <label class="vis-slider">
            <span>{t(label)}</span>
            <input
                type="range"
                min=min
                max=max
                step=step
                prop:value=move || vis.prefs.with(get)
                on:input=move |ev| {
                    if let Ok(v) = event_target_value(&ev).parse::<u32>() {
                        vis.set(|p| set(p, v));
                    }
                }
            />
            <span class="muted">{move || show(vis.prefs.with(get))}</span>
        </label>
    }
}

fn percent(v: u32) -> String {
    format!("{v} %")
}

/// The visualizer's part of the settings page.
pub fn settings() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    if !supported() {
        return view! {
            <h2>{t("vis.title")}</h2>
            <p class="hint muted">{t("vis.unsupported")}</p>
        }
        .into_any();
    }
    let on_start = move || vis.prefs.with(|p| p.on_start.clone());
    let seconds = [0u32, 10, 15, 20, 30, 45, 60, 90, 120];
    view! {
        <h2>{t("vis.title")}</h2>
        <label for="vis-start">{t("vis.on_start")}</label>
        <select id="vis-start" on:change=move |ev| { let v = event_target_value(&ev); vis.set(|p| p.on_start = v); }>
            {[("last", "vis.open_last"), ("cover", "vis.open_cover"), ("visualizer", "vis.open_in_cover")].map(|(v, k)| view! {
                <option value=v selected=move || on_start() == v>{t(k)}</option>
            }).collect_view()}
        </select>
        {toggle("vis.keep_on", |p| p.keep_on, |p, v| p.keep_on = v)}
        {toggle("vis.scenes_in_all", |p| p.scenes_in_all, |p, v| p.scenes_in_all = v)}

        <h3>{t("vis.changing")}</h3>
        <label for="vis-seconds">{t("vis.change")}</label>
        <select id="vis-seconds" on:change=move |ev| if let Ok(v) = event_target_value(&ev).parse() { vis.set(|p| p.seconds = v); }>
            {seconds.map(|s| view! {
                <option value=s selected=move || vis.prefs.with(|p| p.seconds == s)>
                    {if s == 0 { t("vis.by_hand") } else { tf("vis.every", &[("n", &s)]) }}
                </option>
            }).collect_view()}
        </select>
        {slider("vis.blend", (0, 50, 5), |p| p.blend, |p, v| p.blend = v, |v| format!("{:.1} s", f64::from(v) / 10.0))}
        {toggle("vis.new_on_song", |p| p.new_on_song, |p, v| p.new_on_song = v)}

        <h3>{t("vis.performance")}</h3>
        <label class="check">
            <input type="checkbox" prop:checked=move || vis.prefs.with(|p| p.hd)
                on:change=move |ev| { let on = event_target_checked(&ev); vis.set(|p| p.hd = on); vis.refit(); }/>
            {t("vis.hd")}
        </label>
        <p class="hint muted">{t("vis.hd_hint")}</p>
        {choice("vis.fps", vec![(0, "vis.fps_auto"), (15, "vis.fps_15"), (20, "vis.fps_20"), (30, "vis.fps_30"), (60, "vis.fps_60")], |p| p.fps, |p, v| p.fps = v)}
        {move || (vis.prefs.with(|p| p.fps) == 0).then(|| view! {
            <p class="hint muted">{t("vis.fps_auto_hint")}</p>
            <button class="chip" on:click=move |_| vis.remeasure()>{t("vis.remeasure")}</button>
        })}
        {slider("vis.delay", (0, MAX_PICTURE_DELAY_MS, 10), |p| p.delay_ms, |p, v| p.delay_ms = v, |v| format!("{v} ms"))}
        <p class="hint muted">{t("vis.delay_hint")}</p>

        <h3>{t("vis.controls")}</h3>
        {slider("vis.rest", (0, 100, 5), |p| u32::from(p.rest), |p, v| p.rest = v.min(100) as u8, percent)}
        {slider("vis.touch", (0, 100, 5), |p| u32::from(p.touch), |p, v| p.touch = v.min(100) as u8, percent)}
        {slider("vis.title_bar", (0, 100, 5), |p| u32::from(p.title), |p, v| p.title = v.min(100) as u8, percent)}
        {slider("vis.shade", (0, 100, 5), |p| u32::from(p.shade), |p, v| p.shade = v.min(100) as u8, percent)}
        {slider("vis.timeout", (1, 15, 1), |p| u32::from(p.timeout), |p, v| p.timeout = v.clamp(1, 15) as u8, |v| format!("{v} s"))}
        {toggle("vis.first_touch", |p| p.first_touch_shows, |p, v| p.first_touch_shows = v)}
        {toggle("vis.cover_in_full", |p| p.cover_in_full, |p, v| p.cover_in_full = v)}

        <Collections/>
    }
    .into_any()
}
