// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer in the player bar's cover and on its own page (large, and full screen from
//! there), with the controls and gestures over the picture.

use infrasonic_visualizer::WATERFALL;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use super::sheet::PresetSheet;
use super::{preset_label, supported};
use crate::i18n::t;
use crate::store::VisPrefs;
use crate::ui::icons::{Icon, icon};
use crate::ui::player::BackendKind;
use crate::ui::{App, Route, app};

/// Run `f` after `ms` milliseconds.
fn later(ms: i32, f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(f);
    if let Some(w) = web_sys::window() {
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms);
    }
}

/// Where the canvas goes on the page: it moves into this element while it is shown.
#[component]
pub fn VisHost(#[prop(into)] class: String) -> impl IntoView {
    let app = app();
    let node = NodeRef::<leptos::html::Div>::new();
    let el = StoredValue::new_local(None::<web_sys::Element>);
    Effect::new(move |_| {
        if let Some(div) = node.get() {
            let e: web_sys::Element = div.into();
            app.vis.mount(app, &e);
            el.set_value(Some(e));
        }
    });
    on_cleanup(move || {
        if let Some(e) = el.get_value() {
            app.vis.unmount(app, &e);
        }
    });
    view! { <div class=class node_ref=node></div> }
}

/// Whether the visualizer has something to show: the browser can render it and the engine plays
/// (or will). The browser's audio element, as on iPhone and iPad, gives it no audio.
fn available(app: App) -> bool {
    let p = app.player;
    supported()
        && BackendKind::engine_available()
        && p.active.get().unwrap_or_else(|| p.preferred.get()) == BackendKind::Engine
}

/// The player bar's cover (of `art`), with the visualizer in it while that is on.
pub fn bar_cover(art: Option<String>) -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let in_cover = move || {
        available(app)
            && vis.prefs.with(|p| p.in_cover)
            && app.route.with(|r| *r != Route::Visualizer)
    };
    move || {
        if in_cover() {
            view! {
                <button class="thumb vis-thumb" title=t("vis.larger") on:click=move |_| app.go(Route::Visualizer)>
                    <VisHost class="vis-host"/>
                </button>
            }
            .into_any()
        } else {
            // as large as the player's own page shows it
            crate::ui::widgets::cover(art.clone(), 512, "thumb")
        }
    }
}

/// The visualizer button of the player bar.
pub fn bar_button() -> impl IntoView {
    let app = app();
    move || {
        available(app).then(|| {
            view! {
                <button
                    class="icon-btn"
                    class:on=move || app.route.with(|r| *r == Route::Visualizer)
                    title=t("vis.open")
                    on:click=move |_| toggle_page(app)
                >
                    {icon(Icon::Visualizer)}
                </button>
            }
        })
    }
}

/// Open the visualizer's page, or leave it.
pub fn toggle_page(app: App) {
    if app.route.get_untracked() == Route::Visualizer {
        back(app);
    } else {
        app.go(Route::Visualizer);
    }
}

/// Back to the page before this one (the visualizer, the player).
pub fn back(app: App) {
    let w = web_sys::window();
    match w.as_ref().and_then(|w| w.history().ok()) {
        Some(h) if h.length().unwrap_or(0) > 1 => {
            let _ = h.back();
        }
        _ => app.go(Route::Albums("newest".into())),
    }
}

/// The visualizer's page: the picture, large or in full screen, with the controls over it.
pub fn page() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let p = app.player;
    let root = NodeRef::<leptos::html::Div>::new();
    // The controls show fully after a touch (in full screen) for the timeout, then rest.
    let awake = RwSignal::new(true);
    let touches = RwSignal::new(0u32);
    // A moving mouse wakes them at most four times a second.
    let woken = StoredValue::new(0.0);
    let wake = move || {
        let now = js_sys::Date::now();
        if awake.get_untracked() && now - woken.get_value() < 250.0 {
            return;
        }
        woken.set_value(now);
        awake.set(true);
        touches.update(|n| *n = n.wrapping_add(1));
    };
    Effect::new(move |_| {
        let n = touches.get();
        if awake.get() && vis.full.get() {
            let secs = vis.prefs.with_untracked(|p| p.timeout).max(1);
            later(i32::from(secs) * 1000, move || {
                if touches.get_untracked() == n {
                    let _ = awake.try_set(false);
                }
            });
        }
    });
    on_cleanup(move || {
        if vis.full.get_untracked() {
            vis.set_full(None, false);
        }
        vis.sheet.set(false);
    });
    let full_toggle = move || {
        let el: Option<web_sys::Element> = root.get_untracked().map(Into::into);
        vis.set_full(el.as_ref(), !vis.full.get_untracked());
    };
    // How much the controls show: in full screen as the settings say, else fully.
    let alpha = move |part: fn(&VisPrefs) -> u8| {
        move || {
            if !vis.full.get() {
                return 1.0;
            }
            let touch = vis
                .prefs
                .with(|p| if awake.get() { p.touch } else { p.rest });
            f64::from(touch) / 100.0 * f64::from(vis.prefs.with(part)) / 100.0
        }
    };
    let buttons = alpha(|_| 100);
    let title = alpha(|p| p.title);
    let shade = move || {
        if vis.full.get() {
            f64::from(vis.prefs.with(|p| p.shade)) / 100.0 * buttons()
        } else {
            0.0
        }
    };
    // A click on controls that do not show only shows them.
    let blocked = move || {
        vis.full.get() && !awake.get() && vis.prefs.with(|p| p.first_touch_shows && p.rest == 0)
    };
    let song = move || {
        p.snapshot.with(|s| {
            s.current.as_ref().map(|c| {
                (
                    c.track.title.clone(),
                    c.track.artist.clone(),
                    c.track.cover_art.clone(),
                )
            })
        })
    };
    let needs_engine = move || p.active.with(|a| *a == Some(BackendKind::Element));
    view! {
        <div
            class="vis-page"
            class:full=move || vis.full.get()
            class:blocked=blocked
            style:--vis-alpha=move || format!("{:.2}", buttons())
            style:--vis-title=move || format!("{:.2}", title())
            style:--vis-shade=move || format!("{:.2}", shade())
            node_ref=root
            on:pointermove=move |_| wake()
            on:keydown=move |_| wake()
        >
            {move || (!supported()).then(|| view! { <p class="vis-message">{t("vis.unsupported")}</p> })}
            {move || supported().then(|| view! { <VisHost class="vis-host"/> })}
            <Gestures awake=awake wake=Callback::new(move |_| wake())/>
            <div class="vis-shade"></div>
            // One place on screen for what keeps the picture away, and for the note that Auto
            // measures; each with a class of its own, so that the browser test tells them apart.
            {move || vis.error.get().map(|e| view! {
                <p class="vis-message vis-error">{e}</p>
            })}
            {move || (vis.error.with(Option::is_none) && vis.measuring.get())
                .then(|| view! { <p class="vis-message vis-measuring">{t("vis.measuring")}</p> })}
            {move || needs_engine().then(|| view! { <p class="vis-message">{t("vis.needs_engine")}</p> })}
            <Labels/>
            <Flash/>
            <Note/>
            <div class="vis-top">
                {move || song().map(|(title, artist, art)| view! {
                    {move || (vis.full.get() && vis.prefs.with(|p| p.cover_in_full))
                        .then(|| crate::ui::widgets::cover(art.clone(), 96, "vis-cover"))}
                    <div class="vis-song">
                        <span class="title">{title}</span>
                        <span class="artist">{artist}</span>
                    </div>
                })}
            </div>
            <button class="vis-arrow left icon-btn" title=t("vis.previous") on:click=move |_| { vis.previous(); wake(); }>
                {icon(Icon::ChevronLeft)}
            </button>
            <button class="vis-arrow right icon-btn" title=t("vis.next") on:click=move |_| { vis.next(); wake(); }>
                {icon(Icon::ChevronRight)}
            </button>
            <div class="vis-bar">
                <button
                    class="icon-btn"
                    title=t("vis.skip")
                    disabled=move || vis.current.with(Option::is_none)
                    on:click=move |_| if let Some(id) = vis.current.get_untracked() { vis.skip(&id) }
                >
                    {icon(Icon::Ban)}
                </button>
                <button class="vis-name" title=t("vis.presets_open") on:click=move |_| vis.sheet.set(true)>
                    {move || vis.held.get().then(|| icon(Icon::Lock))}
                    <span>{move || preset_label(vis.current.get().as_deref())}</span>
                    {icon(Icon::ChevronDown)}
                </button>
                <button
                    class="icon-btn star"
                    class:on=move || vis.current.with(|c| c.as_ref().is_some_and(|id| vis.library.with(|l| l.favorites.contains(id))))
                    title=t("vis.favorite")
                    disabled=move || vis.current.with(Option::is_none)
                    on:click=move |_| if let Some(id) = vis.current.get_untracked() { vis.toggle_favorite(&id); }
                >
                    {icon(Icon::Star)}
                </button>
                <button
                    class="icon-btn"
                    title=t("vis.smaller")
                    on:click=move |_| {
                        vis.set(|p| p.in_cover = true);
                        back(app);
                    }
                >
                    {icon(Icon::Minimize)}
                </button>
                <button
                    class="icon-btn"
                    title=move || t(if vis.full.get() { "vis.full_exit" } else { "vis.full" })
                    on:click=move |_| full_toggle()
                >
                    {move || icon(if vis.full.get() { Icon::Shrink } else { Icon::Expand })}
                </button>
                <button
                    class="icon-btn"
                    title=t("vis.close")
                    on:click=move |_| {
                        vis.set(|p| p.in_cover = false);
                        back(app);
                    }
                >
                    {icon(Icon::Close)}
                </button>
            </div>
            <Show when=move || vis.sheet.get()>
                <PresetSheet/>
            </Show>
        </div>
    }
}

/// The gestures on the picture: a click shows or hides the controls (full screen), a double
/// click makes the preset a favourite or no longer, a long press holds it or lets it go, and a
/// swipe to the left or right goes to the next or previous one.
#[component]
fn Gestures(awake: RwSignal<bool>, wake: Callback<()>) -> impl IntoView {
    let vis = app().vis;
    // Where the pointer went down, when, and whether a long press already fired.
    let down = StoredValue::new(None::<(f64, f64, u32)>);
    let presses = StoredValue::new(0u32);
    let long = StoredValue::new(false);
    let on_down = move |ev: web_sys::PointerEvent| {
        let n = presses.get_value().wrapping_add(1);
        presses.set_value(n);
        long.set_value(false);
        down.set_value(Some((
            f64::from(ev.client_x()),
            f64::from(ev.client_y()),
            n,
        )));
        later(600, move || {
            if down.get_value().is_some_and(|d| d.2 == n) {
                long.set_value(true);
                let on = !vis.held.get_untracked();
                vis.hold(on);
                vis.note.set(Some((
                    t(if on { "vis.held" } else { "vis.released" }),
                    None,
                )));
                wake.run(());
            }
        });
    };
    let on_move = move |ev: web_sys::PointerEvent| {
        if let Some((x, y, _)) = down.get_value()
            && (f64::from(ev.client_x()) - x).hypot(f64::from(ev.client_y()) - y) > 12.0
        {
            // moved: no long press
            presses.update_value(|n| *n = n.wrapping_add(1));
            down.set_value(Some((x, y, u32::MAX)));
        }
    };
    let on_up = move |ev: web_sys::PointerEvent| {
        let Some((x, y, _)) = down.get_value() else {
            return;
        };
        down.set_value(None);
        let (dx, dy) = (f64::from(ev.client_x()) - x, f64::from(ev.client_y()) - y);
        if dx.abs() > 60.0 && dx.abs() > 2.0 * dy.abs() {
            long.set_value(true);
            if dx < 0.0 {
                vis.next()
            } else {
                vis.previous()
            }
            wake.run(());
        }
    };
    view! {
        <div
            class="vis-touch"
            on:pointerdown=on_down
            on:pointermove=on_move
            on:pointerup=on_up
            on:pointercancel=move |_| down.set_value(None)
            on:click=move |_| {
                if long.get_value() {
                    return;
                }
                if vis.full.get_untracked() && awake.get_untracked() {
                    awake.set(false);
                } else {
                    wake.run(());
                }
            }
            on:dblclick=move |_| vis.favorite_shown()
        ></div>
    }
}

/// The star in the middle of the picture after a double click: filled for a new favourite,
/// hollow for one no more.
#[component]
fn Flash() -> impl IntoView {
    let vis = app().vis;
    view! {
        {move || {
            let (on, n) = vis.flash.get();
            (n > 0).then(|| view! {
                <div class="vis-flash" class:on=on data-n=n>{icon(Icon::Star)}</div>
            })
        }}
    }
}

/// A note over the picture for a few seconds, with "Undo" after skipping a preset.
#[component]
fn Note() -> impl IntoView {
    let vis = app().vis;
    Effect::new(move |_| {
        if let Some(n) = vis.note.get() {
            later(4000, move || {
                if vis.note.get_untracked().as_ref() == Some(&n) {
                    vis.note.set(None);
                }
            });
        }
    });
    view! {
        {move || vis.note.get().map(|(text, undo)| view! {
            <div class="vis-note">
                <span>{text}</span>
                {undo.map(|id| view! {
                    <button class="link" on:click=move |_| {
                        vis.edit(|l| l.skip(&id, false));
                        vis.show(&id);
                        vis.note.set(None);
                    }>{t("vis.undo")}</button>
                })}
            </div>
        })}
    }
}

/// The frequencies along the waterfall: across the top when it stands upright, up its left side
/// when it lies across (wider than high).
#[component]
fn Labels() -> impl IntoView {
    let vis = app().vis;
    const HZ: [u32; 8] = [50, 100, 200, 500, 1000, 2000, 5000, 10_000];
    let shown = move || {
        vis.current.with(|c| c.as_deref() == Some(WATERFALL)) && vis.prefs.with(|p| p.fall_labels)
    };
    view! {
        <Show when=shown>
            <div class="vis-labels">
                {HZ.iter().map(|&hz| {
                    // 20 Hz to 20 kHz on a logarithmic scale
                    let at = (f64::from(hz) / 20.0).ln() / 1000f64.ln() * 100.0;
                    let text = if hz >= 1000 { format!("{}k", hz / 1000) } else { hz.to_string() };
                    view! { <span style:--at=format!("{at:.1}%")>{text}</span> }
                }).collect_view()}
            </div>
        </Show>
    }
}

/// Keys for the visualizer on its page: `,` and `.` the previous and next preset, `h` holds it,
/// `f` full screen; `v` opens the page (everywhere). True if `key` was one.
pub fn key(app: App, key: &str) -> bool {
    let vis = app.vis;
    if key == "v" && untrack(|| available(app)) {
        toggle_page(app);
        return true;
    }
    if app.route.get_untracked() != Route::Visualizer {
        return false;
    }
    match key {
        "," => vis.previous(),
        "." => vis.next(),
        "h" => vis.hold(!vis.held.get_untracked()),
        "f" => {
            let el = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(".vis-page").ok().flatten());
            vis.set_full(el.as_ref(), !vis.full.get_untracked());
        }
        _ => return false,
    }
    true
}
