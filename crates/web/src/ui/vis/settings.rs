// SPDX-License-Identifier: GPL-3.0-only
//! Settings › Visualizer, and the controls of the preset sheet.

use leptos::prelude::*;

use super::collections::Collections;
use super::supported;
use crate::i18n::{t, tf};
use crate::store::{MAX_PICTURE_DELAY_MS, SceneScheme, VisPrefs};
use crate::ui::app;
use crate::ui::settings::{Entry, block, entry, hint, no_hint, range, segmented, select, switch};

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

/// Read a visualizer setting, as a control asks for it.
fn read<T: 'static>(f: fn(&VisPrefs) -> T) -> impl Fn() -> T + Copy + Send + Sync + 'static {
    let vis = app().vis;
    move || vis.prefs.with(f)
}

fn switch_entry(
    label: &'static str,
    get: fn(&VisPrefs) -> bool,
    set: fn(&mut VisPrefs, bool),
) -> Entry {
    entry(t(label), no_hint, move |l| {
        let vis = app().vis;
        switch(l, read(get), move |v| vis.set(|p| set(p, v)))
    })
}

/// A slider for a number setting, with its value shown by `show`.
fn slider_entry(
    label: &'static str,
    (min, max, step): (u32, u32, u32),
    get: fn(&VisPrefs) -> u32,
    set: fn(&mut VisPrefs, u32),
    show: fn(f64) -> String,
) -> Entry {
    entry(t(label), no_hint, move |l| {
        let vis = app().vis;
        range(
            l,
            (f64::from(min), f64::from(max), f64::from(step)),
            move || f64::from(vis.prefs.with(get)),
            move |v| vis.set(|p| set(p, v.round() as u32)),
            show,
        )
    })
}

fn percent(v: f64) -> String {
    format!("{v:.0} %")
}

/// Settings › Visualizer.
pub fn settings() -> Vec<Entry> {
    if !supported() {
        return vec![entry(t("vis.title"), hint("vis.unsupported"), |_| {
            ().into_any()
        })];
    }
    let seconds = [0u32, 10, 15, 20, 30, 45, 60, 90, 120];
    vec![
        entry(t("vis.on_start"), no_hint, |l| {
            let vis = app().vis;
            select(
                l,
                "vis-start",
                [
                    ("last", "vis.open_last"),
                    ("cover", "vis.open_cover"),
                    ("visualizer", "vis.open_in_cover"),
                ]
                .map(|(v, k)| (v.to_string(), t(k)))
                .to_vec(),
                read(|p| p.on_start.clone()),
                move |v| vis.set(|p| p.on_start = v),
            )
        }),
        switch_entry("vis.keep_on", |p| p.keep_on, |p, v| p.keep_on = v),
        switch_entry(
            "vis.scenes_in_all",
            |p| p.scenes_in_all,
            |p, v| p.scenes_in_all = v,
        ),
        entry(t("vis.change"), no_hint, move |l| {
            let vis = app().vis;
            select(
                l,
                "vis-seconds",
                seconds
                    .map(|s| {
                        let label = if s == 0 {
                            t("vis.by_hand")
                        } else {
                            tf("vis.every", &[("n", &s)])
                        };
                        (s.to_string(), label)
                    })
                    .to_vec(),
                read(|p| p.seconds.to_string()),
                move |v| {
                    if let Ok(v) = v.parse() {
                        vis.set(|p| p.seconds = v);
                    }
                },
            )
        }),
        slider_entry(
            "vis.blend",
            (0, 50, 5),
            |p| p.blend,
            |p, v| p.blend = v,
            |v| format!("{:.1} s", v / 10.0),
        ),
        switch_entry(
            "vis.new_on_song",
            |p| p.new_on_song,
            |p, v| p.new_on_song = v,
        ),
        entry(t("vis.hd"), hint("vis.hd_hint"), |l| {
            let vis = app().vis;
            switch(l, read(|p| p.hd), move |v| {
                vis.set(|p| p.hd = v);
                vis.refit();
            })
        }),
        entry(
            t("vis.fps"),
            || {
                let vis = app().vis;
                (move || (vis.prefs.with(|p| p.fps) == 0).then(|| view! {
                    <span class="hint">{t("vis.fps_auto_hint")}</span>
                    <button class="link" on:click=move |_| vis.remeasure()>{t("vis.remeasure")}</button>
                }))
                .into_any()
            },
            |l| {
                let vis = app().vis;
                segmented(
                    l,
                    [
                        (0, "vis.fps_auto"),
                        (15, "vis.fps_15"),
                        (20, "vis.fps_20"),
                        (30, "vis.fps_30"),
                        (60, "vis.fps_60"),
                    ]
                    .map(|(v, k)| (v, t(k)))
                    .to_vec(),
                    read(|p| p.fps),
                    move |v| vis.set(|p| p.fps = v),
                )
            },
        ),
        entry(t("vis.delay"), hint("vis.delay_hint"), |l| {
            let vis = app().vis;
            range(
                l,
                (0.0, f64::from(MAX_PICTURE_DELAY_MS), 10.0),
                move || f64::from(vis.prefs.with(|p| p.delay_ms)),
                move |v| vis.set(|p| p.delay_ms = v.round() as u32),
                |v| format!("{v:.0} ms"),
            )
        }),
        slider_entry(
            "vis.rest",
            (0, 100, 5),
            |p| u32::from(p.rest),
            |p, v| p.rest = v.min(100) as u8,
            percent,
        ),
        slider_entry(
            "vis.touch",
            (0, 100, 5),
            |p| u32::from(p.touch),
            |p, v| p.touch = v.min(100) as u8,
            percent,
        ),
        slider_entry(
            "vis.title_bar",
            (0, 100, 5),
            |p| u32::from(p.title),
            |p, v| p.title = v.min(100) as u8,
            percent,
        ),
        slider_entry(
            "vis.shade",
            (0, 100, 5),
            |p| u32::from(p.shade),
            |p, v| p.shade = v.min(100) as u8,
            percent,
        ),
        slider_entry(
            "vis.timeout",
            (1, 15, 1),
            |p| u32::from(p.timeout),
            |p, v| p.timeout = v.clamp(1, 15) as u8,
            |v| format!("{v:.0} s"),
        ),
        switch_entry(
            "vis.first_touch",
            |p| p.first_touch_shows,
            |p, v| p.first_touch_shows = v,
        ),
        switch_entry(
            "vis.cover_in_full",
            |p| p.cover_in_full,
            |p, v| p.cover_in_full = v,
        ),
        block(t("vis.collections"), || view! { <Collections/> }.into_any()),
    ]
}
