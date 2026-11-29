// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's parts of the page: the picture in the player bar's cover, its own page
//! (large, and full screen from there) with the controls over it, the preset sheet, the preset
//! browser and its section of the settings.

use std::collections::BTreeSet;

use infrasonic_visualizer::{Afterglow, OSCILLOSCOPE, ScopeView, WATERFALL};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use super::icons::{Icon, icon};
use super::player::BackendKind;
use super::vis::{preset_label, supported};
use super::{Route, app};
use crate::i18n::{t, tf};
use crate::presets::{
    ALL, BUILTIN, CATEGORY, FAVORITES, LIST, PresetLibrary, preset_category, top_category,
};
use crate::store::{MAX_DELAY_MS, SceneScheme, VisPrefs};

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

/// The player bar's cover (of `art`), with the visualizer in it while that is on.
pub fn bar_cover(art: Option<String>) -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let in_cover = move || {
        supported()
            && vis.prefs.with(|p| p.in_cover)
            && app.route.with(|r| *r != Route::Visualizer)
            && app.player.active.with(|a| *a != Some(BackendKind::Element))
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
            super::widgets::cover(art.clone(), 96, "thumb")
        }
    }
}

/// The visualizer button of the player bar.
pub fn bar_button() -> impl IntoView {
    let app = app();
    (supported() && BackendKind::engine_available()).then(|| {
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

/// Open the visualizer's page, or leave it.
pub fn toggle_page(app: super::App) {
    if app.route.get_untracked() == Route::Visualizer {
        back(app);
    } else {
        app.go(Route::Visualizer);
    }
}

/// Back to the page before the visualizer.
fn back(app: super::App) {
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
            {move || vis.error.get().map(|e| view! {
                <p class="vis-message">{tf("vis.unavailable", &[("e", &e)])}</p>
            })}
            {move || needs_engine().then(|| view! { <p class="vis-message">{t("vis.needs_engine")}</p> })}
            <Labels/>
            <Flash/>
            <Note/>
            <div class="vis-top">
                {move || song().map(|(title, artist, art)| view! {
                    {move || (vis.full.get() && vis.prefs.with(|p| p.cover_in_full))
                        .then(|| super::widgets::cover(art.clone(), 96, "vis-cover"))}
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

/// The lists the visualizer can play from: all, favourites, the scenes, the collection's
/// categories and the user's own lists, as (key, name).
fn playable_lists(ids: &[String], library: &PresetLibrary) -> Vec<(String, String)> {
    let categories: BTreeSet<&str> = ids.iter().filter_map(|id| top_category(id)).collect();
    [
        (ALL, "vis.all"),
        (FAVORITES, "vis.favorites"),
        (BUILTIN, "vis.builtin"),
    ]
    .iter()
    .map(|(k, n)| ((*k).to_owned(), t(n)))
    .chain(
        categories
            .into_iter()
            .map(|c| (format!("{CATEGORY}{c}"), c.to_owned())),
    )
    .chain(
        library
            .lists
            .iter()
            .map(|l| (format!("{LIST}{}", l.id), l.name.clone())),
    )
    .collect()
}

/// A new list's id: unique enough within one library.
fn new_id() -> String {
    format!(
        "{:x}",
        js_sys::Date::now() as u64 ^ (js_sys::Math::random() * 1e9) as u64
    )
}

/// "Add to list": the user's lists and a new one, for `ids`.
#[component]
fn AddToList(ids: Signal<Vec<String>>) -> impl IntoView {
    let vis = app().vis;
    let naming = RwSignal::new(false);
    let name = RwSignal::new(String::new());
    let create = move || {
        let n = name.get_untracked();
        let key = vis
            .library
            .with_untracked(|l| l.clone())
            .new_list(&n, &new_id());
        if let Some(key) = key {
            let ids = ids.get_untracked();
            vis.edit(|l| {
                if let Some(k) = l.new_list(&n, key.trim_start_matches(LIST)) {
                    l.add(&k, &ids);
                }
            });
            vis.note
                .set(Some((tf("vis.added", &[("n", &ids.len())]), None)));
        }
        naming.set(false);
        name.set(String::new());
    };
    view! {
        <select class="vis-add" on:change=move |ev| {
            let key = event_target_value(&ev);
            if key == "new" {
                naming.set(true);
            } else if !key.is_empty() {
                let ids = ids.get_untracked();
                vis.edit(|l| l.add(&key, &ids));
                vis.note.set(Some((tf("vis.added", &[("n", &ids.len())]), None)));
            }
            if let Some(t) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
                t.set_value("");
            }
        }>
            <option value="" selected=true>{t("vis.add_to_list")}</option>
            {move || vis.library.with(|l| l.lists.iter().map(|list| {
                view! { <option value=format!("{LIST}{}", list.id)>{list.name.clone()}</option> }
            }).collect_view())}
            <option value="new">{t("vis.new_list")}</option>
        </select>
        <Show when=move || naming.get()>
            <form class="row" on:submit=move |ev| { ev.prevent_default(); create(); }>
                <input placeholder=t("vis.list_name") prop:value=move || name.get()
                    on:input=move |ev| name.set(event_target_value(&ev))/>
                <button type="submit">{t("vis.create")}</button>
            </form>
        </Show>
    }
}

/// The preset sheet: the preset on screen (hold, favourite, skip, add to a list), the list that
/// plays, and the scene's settings when a scene shows.
#[component]
fn PresetSheet() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let current = move || vis.current.get();
    let shown_ids = Signal::derive(move || current().into_iter().collect::<Vec<_>>());
    let lists = move || {
        vis.ids
            .with(|ids| vis.library.with(|l| playable_lists(ids, l)))
    };
    let playing = move || vis.library.with(|l| l.playing.clone());
    view! {
        <div class="modal" on:click=move |_| vis.sheet.set(false)>
            <div class="dialog sheet" on:click=|ev| ev.stop_propagation()>
                <h2>{move || preset_label(current().as_deref())}</h2>
                <p class="muted">{move || current().map(|id| preset_category(&id).unwrap_or_else(|| t("vis.builtin"))).unwrap_or_default()}</p>
                <div class="row chips">
                    <button class="chip" class:on=move || vis.held.get() on:click=move |_| vis.hold(!vis.held.get_untracked())>
                        {icon(Icon::Lock)} {t("vis.hold_chip")}
                    </button>
                    <button
                        class="chip"
                        class:on=move || current().is_some_and(|id| vis.library.with(|l| l.favorites.contains(&id)))
                        on:click=move |_| if let Some(id) = current() { vis.toggle_favorite(&id); }
                    >
                        {icon(Icon::Star)} {t("vis.favorite")}
                    </button>
                    <button class="chip" on:click=move |_| if let Some(id) = current() { vis.skip(&id); }>
                        {icon(Icon::Ban)} {t("vis.skip")}
                    </button>
                    <AddToList ids=shown_ids/>
                </div>
                <h3>{t("vis.plays_from")}</h3>
                <div class="row">
                    <select on:change=move |ev| {
                        let key = event_target_value(&ev);
                        vis.edit(|l| l.play(&key));
                    }>
                        {move || {
                            let now = playing();
                            lists().into_iter().map(|(k, n)| {
                                let sel = k == now;
                                view! { <option value=k selected=sel>{n}</option> }
                            }).collect_view()
                        }}
                    </select>
                    <label class="check">
                        <input type="checkbox"
                            prop:checked=move || vis.library.with(|l| l.shuffled(&l.playing))
                            on:change=move |ev| {
                                let on = event_target_checked(&ev);
                                vis.edit(|l| { let k = l.playing.clone(); l.shuffle(&k, on); });
                            }/>
                        {t("vis.shuffled")}
                    </label>
                </div>
                {move || match current().as_deref() {
                    Some(OSCILLOSCOPE) => scope_settings().into_any(),
                    Some(WATERFALL) => waterfall_settings().into_any(),
                    _ => ().into_any(),
                }}
                <ul class="vis-list">
                    {move || {
                        let scenes = vis.prefs.with(|p| p.scenes_in_all);
                        let key = playing();
                        let list = vis.ids.with(|ids| vis.library.with(|l| l.playable(&key, ids, scenes)));
                        list.into_iter().take(PAGE_ROWS).map(|id| {
                            let on = current().as_deref() == Some(id.as_str());
                            let show = id.clone();
                            view! {
                                <li class="vis-row" class:picked=on>
                                    <button class="link name" on:click=move |_| vis.show(&show)>{preset_label(Some(&id))}</button>
                                    <span class="muted sub">{preset_category(&id).unwrap_or_else(|| t("vis.builtin"))}</span>
                                </li>
                            }
                        }).collect_view()
                    }}
                </ul>
                <div class="row">
                    <button class="secondary" on:click=move |_| { vis.sheet.set(false); app.go(Route::Presets); }>
                        {t("vis.manage")}
                    </button>
                    <button on:click=move |_| vis.sheet.set(false)>{t("common.close")}</button>
                </div>
            </div>
        </div>
    }
}

/// Buttons that pick one of `options` (value, label key) for a setting.
fn choice<T: PartialEq + Copy + Send + Sync + 'static>(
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

fn toggle(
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
fn schemes(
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

fn scope_settings() -> impl IntoView {
    view! {
        <h3>{t("vis.oscilloscope")}</h3>
        {choice("vis.view", vec![(ScopeView::Wave, "vis.view_wave"), (ScopeView::Stereo, "vis.view_stereo"), (ScopeView::Xy, "vis.view_xy")],
            |p| p.scope_view, |p, v| p.scope_view = v)}
        {choice("vis.afterglow", vec![(Afterglow::Off, "vis.off"), (Afterglow::Short, "vis.short"), (Afterglow::Long, "vis.long")],
            |p| p.afterglow, |p, v| p.afterglow = v)}
        {toggle("vis.grid", |p| p.grid, |p, v| p.grid = v)}
        {toggle("vis.bold", |p| p.bold, |p, v| p.bold = v)}
        {schemes(|p| p.scope_scheme, |p, v| p.scope_scheme = v)}
    }
}

fn waterfall_settings() -> impl IntoView {
    view! {
        <h3>{t("vis.waterfall")}</h3>
        {choice("vis.speed", vec![(20, "vis.slow"), (10, "vis.medium"), (5, "vis.fast")],
            |p| p.fall_seconds, |p, v| p.fall_seconds = v)}
        {toggle("vis.labels", |p| p.fall_labels, |p, v| p.fall_labels = v)}
        {schemes(|p| p.fall_scheme, |p, v| p.fall_scheme = v)}
    }
}

/// Rows shown at first in the preset browser, and added by "Show more".
const PAGE_ROWS: usize = 200;

/// The preset browser: every preset with search, category and the skipped ones, marked and put
/// into lists; and the user's lists.
pub fn browser() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let lists_tab = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());
    let only_skipped = RwSignal::new(false);
    let selecting = RwSignal::new(false);
    let selected = RwSignal::new(BTreeSet::<String>::new());
    let rows = RwSignal::new(PAGE_ROWS);
    let open_list = RwSignal::new(None::<String>);
    let found = Memo::new(move |_| {
        let q = query.get().to_lowercase();
        let cat = category.get();
        let skipped = only_skipped.get();
        vis.ids.with(|ids| {
            vis.library.with(|l| {
                ids.iter()
                    .filter(|id| skipped == l.skipped.contains(*id))
                    .filter(|id| cat.is_empty() || top_category(id) == Some(cat.as_str()))
                    .filter(|id| q.is_empty() || preset_label(Some(id)).to_lowercase().contains(&q))
                    .cloned()
                    .collect::<Vec<_>>()
            })
        })
    });
    let categories = move || {
        vis.ids.with(|ids| {
            ids.iter()
                .filter_map(|id| top_category(id).map(str::to_owned))
                .collect::<BTreeSet<_>>()
        })
    };
    let chosen = Signal::derive(move || selected.with(|s| s.iter().cloned().collect::<Vec<_>>()));
    let row = move |id: String| {
        let picked = {
            let id = id.clone();
            Signal::derive(move || selected.with(|s| s.contains(&id)))
        };
        let pick_id = StoredValue::new(id.clone());
        let pick = move |_| {
            pick_id.with_value(|id| {
                selected.update(|s| {
                    if !s.remove(id) {
                        s.insert(id.clone());
                    }
                })
            })
        };
        let fav = {
            let id = id.clone();
            move || vis.library.with(|l| l.favorites.contains(&id))
        };
        let skipped = {
            let id = id.clone();
            move || vis.library.with(|l| l.skipped.contains(&id))
        };
        let (show_id, fav_id, skip_id) = (id.clone(), id.clone(), id.clone());
        view! {
            <li class="vis-row" class:picked=picked>
                <Show when=move || selecting.get()>
                    <input type="checkbox" prop:checked=picked on:change=pick/>
                </Show>
                <button class="link name" on:click=move |_| { vis.show(&show_id); app.go(Route::Visualizer); }>
                    {preset_label(Some(&id))}
                </button>
                <span class="muted sub">{preset_category(&id).unwrap_or_default()}</span>
                <button class="icon-btn star" class:on=fav title=t("vis.favorite") on:click=move |_| { vis.toggle_favorite(&fav_id); }>
                    {icon(Icon::Star)}
                </button>
                <button
                    class="icon-btn"
                    class:on=skipped.clone()
                    title=move || t(if skipped() { "vis.unskip" } else { "vis.skip" })
                    on:click=move |_| {
                        let on = !vis.library.with_untracked(|l| l.skipped.contains(&skip_id));
                        vis.edit(|l| l.skip(&skip_id, on));
                    }
                >
                    {icon(Icon::Ban)}
                </button>
            </li>
        }
    };
    let presets_tab = move || {
        view! {
            <div class="row">
                <input type="search" id="vis-search" placeholder=t("vis.search") prop:value=move || query.get()
                    on:input=move |ev| { query.set(event_target_value(&ev)); rows.set(PAGE_ROWS); }/>
                <select on:change=move |ev| { category.set(event_target_value(&ev)); rows.set(PAGE_ROWS); }>
                    <option value="">{t("vis.all_categories")}</option>
                    {move || categories().into_iter().map(|c| { let v = c.clone(); view! { <option value=v>{c}</option> } }).collect_view()}
                </select>
                <label class="check">
                    <input type="checkbox" prop:checked=move || only_skipped.get()
                        on:change=move |ev| only_skipped.set(event_target_checked(&ev))/>
                    {t("vis.skipped_filter")}
                </label>
                <button class="secondary" class:on=move || selecting.get() on:click=move |_| {
                    selecting.update(|s| *s = !*s);
                    selected.set(BTreeSet::new());
                }>{t("vis.select")}</button>
            </div>
            <Show when=move || selected.with(|s| !s.is_empty())>
                <div class="row vis-selection">
                    <span>{move || tf("vis.selected", &[("n", &selected.with(BTreeSet::len))])}</span>
                    <AddToList ids=chosen/>
                    <button class="secondary" on:click=move |_| selected.set(BTreeSet::new())>{t("vis.clear_selection")}</button>
                </div>
            </Show>
            {move || found.with(|f| f.is_empty()).then(|| view! { <p class="muted">{t("vis.none_found")}</p> })}
            <ul class="vis-list">
                {move || found.with(|f| f.iter().take(rows.get()).cloned().map(row).collect_view())}
            </ul>
            <Show when=move || found.with(|f| f.len() > rows.get())>
                <button class="secondary" on:click=move |_| rows.update(|r| *r += PAGE_ROWS)>{t("common.more")}</button>
            </Show>
        }
    };
    view! {
        <h1>{t("vis.manage_title")}</h1>
        <div class="tabs">
            <a class:active=move || !lists_tab.get() on:click=move |_| lists_tab.set(false)>{t("vis.presets")}</a>
            <a class:active=move || lists_tab.get() on:click=move |_| lists_tab.set(true)>{t("vis.lists")}</a>
        </div>
        <Show when=move || !lists_tab.get() fallback=move || view! { <Lists open=open_list/> }>
            {presets_tab}
        </Show>
    }
}

/// The user's preset lists: play, shuffle, rename and delete them, and change what they hold.
#[component]
fn Lists(open: RwSignal<Option<String>>) -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let name = RwSignal::new(String::new());
    let create = move || {
        let n = name.get_untracked();
        vis.edit(|l| {
            l.new_list(&n, &new_id());
        });
        name.set(String::new());
    };
    let list_view = move |key: String| {
        let entries = {
            let key = key.clone();
            Memo::new(move |_| {
                vis.library
                    .with(|l| l.list(&key).map(|x| x.presets.clone()).unwrap_or_default())
            })
        };
        let k = key.clone();
        view! {
            <div class="row">
                <button class="secondary" on:click=move |_| open.set(None)>{t("vis.back")}</button>
                <button on:click={ let k = k.clone(); move |_| { vis.edit(|l| l.play(&k)); app.go(Route::Visualizer); } }>
                    {icon(Icon::Play)} {t("vis.play_list")}
                </button>
            </div>
            {move || entries.with(Vec::is_empty).then(|| view! { <p class="muted">{t("vis.list_empty")}</p> })}
            <ul class="vis-list">
                {move || {
                    let all = entries.get();
                    let n = all.len();
                    all.into_iter().enumerate().map(|(i, id)| {
                        let (k1, k2, k3) = (k.clone(), k.clone(), k.clone());
                        let id2 = id.clone();
                        view! {
                            <li class="vis-row">
                                <button class="link name" on:click={ let id = id.clone(); move |_| { vis.show(&id); app.go(Route::Visualizer); } }>
                                    {preset_label(Some(&id))}
                                </button>
                                <span class="muted sub">{preset_category(&id).unwrap_or_default()}</span>
                                <button class="icon-btn" title=t("action.up") disabled={i == 0}
                                    on:click=move |_| vis.edit(|l| l.move_preset(&k1, i, i.saturating_sub(1)))>{icon(Icon::Up)}</button>
                                <button class="icon-btn" title=t("action.down") disabled={i + 1 >= n}
                                    on:click=move |_| vis.edit(|l| l.move_preset(&k2, i, i + 1))>{icon(Icon::Down)}</button>
                                <button class="icon-btn" title=t("action.remove")
                                    on:click=move |_| vis.edit(|l| l.remove(&k3, &id2))>{icon(Icon::Remove)}</button>
                            </li>
                        }
                    }).collect_view()
                }}
            </ul>
        }
    };
    let overview = move || {
        view! {
            <form class="row" on:submit=move |ev| { ev.prevent_default(); create(); }>
                <input placeholder=t("vis.list_name") prop:value=move || name.get()
                    on:input=move |ev| name.set(event_target_value(&ev))/>
                <button type="submit">{t("vis.new_list")}</button>
            </form>
            {move || vis.library.with(|l| l.lists.is_empty()).then(|| view! { <p class="muted">{t("vis.no_lists")}</p> })}
            <ul class="vis-list">
                {move || vis.library.with(|l| l.lists.clone()).into_iter().map(|list| {
                    let key = format!("{LIST}{}", list.id);
                    let (k1, k2, k3, k4, k5) = (key.clone(), key.clone(), key.clone(), key.clone(), key.clone());
                    let list_name = list.name.clone();
                    view! {
                        <li class="vis-row">
                            <button class="link name" on:click=move |_| open.set(Some(k1.clone()))>{list.name.clone()}</button>
                            <span class="muted sub">{tf("vis.count", &[("n", &list.presets.len())])}</span>
                            <button class="icon-btn" class:on=move || vis.library.with(|l| l.playing == k2) title=t("vis.play_list")
                                on:click=move |_| vis.edit(|l| l.play(&k3))>{icon(Icon::Play)}</button>
                            <button class="icon-btn" class:on=move || vis.library.with(|l| l.shuffled(&k4)) title=t("vis.shuffled")
                                on:click={ let k = k5.clone(); move |_| vis.edit(|l| { let on = !l.shuffled(&k); l.shuffle(&k, on); }) }>
                                {icon(Icon::Shuffle)}
                            </button>
                            <button class="icon-btn" title=t("vis.rename") on:click={ let k = k5.clone(); let n = list_name.clone(); move |_| {
                                let new = web_sys::window().and_then(|w| w.prompt_with_message_and_default(&t("vis.list_name"), &n).ok().flatten());
                                if let Some(new) = new { vis.edit(|l| l.rename(&k, &new)); }
                            } }>{icon(Icon::Edit)}</button>
                            <button class="icon-btn" title=t("action.remove") on:click={ let k = k5.clone(); let n = list_name.clone(); move |_| {
                                let ok = web_sys::window().and_then(|w| w.confirm_with_message(&tf("vis.delete_list", &[("name", &n)])).ok()).unwrap_or(false);
                                if ok { vis.edit(|l| l.delete(&k)); }
                            } }>{icon(Icon::Delete)}</button>
                        </li>
                    }
                }).collect_view()}
            </ul>
        }
    };
    view! {
        {move || match open.get() {
            Some(key) if vis.library.with(|l| l.list(&key).is_some()) => list_view(key).into_any(),
            _ => overview().into_any(),
        }}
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
        {choice("vis.fps", vec![(30, "vis.fps_30"), (60, "vis.fps_60")], |p| p.fps, |p, v| p.fps = v)}
        {slider("vis.delay", (0, MAX_DELAY_MS, 10), |p| p.delay_ms, |p, v| p.delay_ms = v, |v| format!("{v} ms"))}
        <p class="hint muted">{t("vis.delay_hint")}</p>

        <h3>{t("vis.controls")}</h3>
        {slider("vis.rest", (0, 100, 5), |p| u32::from(p.rest), |p, v| p.rest = v.min(100) as u8, percent)}
        {slider("vis.touch", (0, 100, 5), |p| u32::from(p.touch), |p, v| p.touch = v.min(100) as u8, percent)}
        {slider("vis.title_bar", (0, 100, 5), |p| u32::from(p.title), |p, v| p.title = v.min(100) as u8, percent)}
        {slider("vis.shade", (0, 100, 5), |p| u32::from(p.shade), |p, v| p.shade = v.min(100) as u8, percent)}
        {slider("vis.timeout", (1, 15, 1), |p| u32::from(p.timeout), |p, v| p.timeout = v.clamp(1, 15) as u8, |v| format!("{v} s"))}
        {toggle("vis.first_touch", |p| p.first_touch_shows, |p, v| p.first_touch_shows = v)}
        {toggle("vis.cover_in_full", |p| p.cover_in_full, |p, v| p.cover_in_full = v)}

        <super::vis_store::Collections/>
    }
    .into_any()
}

/// Keys for the visualizer on its page: `,` and `.` the previous and next preset, `h` holds it,
/// `f` full screen; `v` opens the page (everywhere). True if `key` was one.
pub fn key(app: super::App, key: &str) -> bool {
    let vis = app.vis;
    if key == "v" && supported() && BackendKind::engine_available() {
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
