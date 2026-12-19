// SPDX-License-Identifier: GPL-3.0-only
//! Settings (SET-order, SET-search): the groups the web player has beside the page, with a
//! field that finds any setting by its name, and a group's settings as rows of name and control.

use infrasonic_core::settings::{self as shared, Group, Language, ReplayGainSetting, Theme};
use infrasonic_engine::{Equalizer, eq};
use leptos::prelude::*;

use super::icons::{Icon, icon};
use super::player::BackendKind;
use super::{Route, app};
use crate::i18n::t;
use crate::store::{Profile, Settings};

/// What the build tells about itself (`scripts/web.sh` sets commit and date; "–" without git).
pub struct Build {
    pub version: &'static str,
    pub commit: &'static str,
    pub date: &'static str,
}

pub const BUILD: Build = Build {
    version: env!("CARGO_PKG_VERSION"),
    commit: match option_env!("INFRASONIC_COMMIT") {
        Some(v) => v,
        None => "–",
    },
    date: match option_env!("INFRASONIC_DATE") {
        Some(v) => v,
        None => "–",
    },
};

/// The groups of SET-order the web player has: no offline storage, local music or devices in
/// a browser.
const GROUPS: [Group; 6] = [
    Group::Playback,
    Group::Visualizer,
    Group::Appearance,
    Group::Servers,
    Group::Troubleshooting,
    Group::About,
];

/// The group's name in the URL.
pub fn slug(g: Group) -> &'static str {
    match g {
        Group::Playback => "playback",
        Group::Visualizer => "visualizer",
        Group::Appearance => "appearance",
        Group::Offline => "offline",
        Group::Local => "local",
        Group::Servers => "servers",
        Group::Devices => "devices",
        Group::Troubleshooting => "troubleshooting",
        Group::About => "about",
    }
}

pub fn group_of(slug_: &str) -> Option<Group> {
    GROUPS.into_iter().find(|g| slug(*g) == slug_)
}

fn group_name(g: Group) -> String {
    t(match g {
        Group::Playback => "settings.playback",
        Group::Visualizer => "vis.title",
        Group::Appearance => "settings.look",
        Group::Offline => "settings.offline",
        Group::Local => "settings.local",
        Group::Servers => "settings.servers",
        Group::Devices => "settings.devices",
        Group::Troubleshooting => "settings.troubleshooting",
        Group::About => "settings.about",
    })
}

/// One setting: the name search looks for, and how it shows.
pub struct Entry {
    label: String,
    view: ViewFn,
}

/// A row: name and hint on the left, the control on the right. The control gets the name, for
/// screen readers.
pub fn entry(
    label: String,
    hint: impl Fn() -> AnyView + Send + Sync + 'static,
    control: impl Fn(&str) -> AnyView + Send + Sync + 'static,
) -> Entry {
    let name = label.clone();
    Entry {
        label,
        view: ViewFn::from(move || {
            view! {
                <div class="setting">
                    <div class="what">
                        <span class="name">{name.clone()}</span>
                        {hint()}
                    </div>
                    <div class="control">{control(&name)}</div>
                </div>
            }
            .into_any()
        }),
    }
}

/// Something larger than a row (a list, the navigation, the equalizer), under its name.
pub fn block(label: String, body: impl Fn() -> AnyView + Send + Sync + 'static) -> Entry {
    let name = label.clone();
    Entry {
        label,
        view: ViewFn::from(move || {
            view! {
                <div class="setting-block">
                    <h2>{name.clone()}</h2>
                    {body()}
                </div>
            }
            .into_any()
        }),
    }
}

pub fn no_hint() -> AnyView {
    ().into_any()
}

pub fn hint(key: &'static str) -> impl Fn() -> AnyView + Send + Sync + 'static {
    move || view! { <span class="hint">{t(key)}</span> }.into_any()
}

// --- controls ----------------------------------------------------------------------------

pub fn switch(
    label: &str,
    get: impl Fn() -> bool + Copy + Send + Sync + 'static,
    set: impl Fn(bool) + Copy + 'static,
) -> AnyView {
    view! {
        <button
            class="switch"
            role="switch"
            aria-label=label.to_string()
            class:on=get
            aria-checked=move || get().to_string()
            on:click=move |_| set(!get())
        >
            <span class="knob"></span>
        </button>
    }
    .into_any()
}

pub fn select(
    label: &str,
    id: &'static str,
    options: Vec<(String, String)>,
    get: impl Fn() -> String + Copy + Send + Sync + 'static,
    set: impl Fn(String) + Copy + 'static,
) -> AnyView {
    view! {
        <select id=id aria-label=label.to_string() on:change=move |ev| set(event_target_value(&ev))>
            {options.into_iter().map(|(v, l)| {
                let v2 = v.clone();
                view! { <option value=v selected=move || get() == v2>{l}</option> }
            }).collect_view()}
        </select>
    }
    .into_any()
}

/// Buttons side by side, one of them on.
pub fn segmented<T: PartialEq + Copy + Send + Sync + 'static>(
    label: &str,
    options: Vec<(T, String)>,
    get: impl Fn() -> T + Copy + Send + Sync + 'static,
    set: impl Fn(T) + Copy + 'static,
) -> AnyView {
    view! {
        <div class="segmented" role="radiogroup" aria-label=label.to_string()>
            {options.into_iter().map(|(v, l)| view! {
                <button
                    role="radio"
                    class:on=move || get() == v
                    aria-checked=move || (get() == v).to_string()
                    on:click=move |_| set(v)
                >
                    {l}
                </button>
            }).collect_view()}
        </div>
    }
    .into_any()
}

/// A slider with its value beside it.
pub fn range(
    label: &str,
    (min, max, step): (f64, f64, f64),
    get: impl Fn() -> f64 + Copy + Send + Sync + 'static,
    set: impl Fn(f64) + Copy + 'static,
    show: fn(f64) -> String,
) -> AnyView {
    view! {
        <span class="range">
            <input
                type="range"
                aria-label=label.to_string()
                min=min
                max=max
                step=step
                style:--fill=move || format!("{:.1}%", (get() - min) / (max - min) * 100.0)
                prop:value=get
                on:input=move |ev| {
                    if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                        set(v);
                    }
                }
            />
            <span class="value">{move || show(get())}</span>
        </span>
    }
    .into_any()
}

/// Change the settings and keep them.
fn update(f: impl FnOnce(&mut Settings)) {
    app().settings.update(|s| {
        f(s);
        s.save();
    });
}

/// Reads a setting, as a control asks for it.
fn read<T>(f: impl Fn(&Settings) -> T + Copy + Send + Sync + 'static) -> impl Fn() -> T + Copy {
    let app = app();
    move || app.settings.with(f)
}

// --- the page ----------------------------------------------------------------------------

pub fn page(group: Option<Group>) -> impl IntoView {
    let current = group.unwrap_or(Group::Playback);
    let query = RwSignal::new(String::new());
    let found = move || {
        let q = query.get().trim().to_lowercase();
        if q.is_empty() {
            return view! {
                <h1>{group_name(current)}</h1>
                {entries(current).into_iter().map(|e| e.view.run()).collect_view()}
            }
            .into_any();
        }
        let groups: Vec<_> = GROUPS
            .into_iter()
            .filter_map(|g| {
                let hits: Vec<Entry> = entries(g)
                    .into_iter()
                    .filter(|e| e.label.to_lowercase().contains(&q))
                    .collect();
                (!hits.is_empty()).then_some((g, hits))
            })
            .collect();
        if groups.is_empty() {
            return view! { <p class="empty">{t("settings.nothing_found")}</p> }.into_any();
        }
        groups
            .into_iter()
            .map(|(g, hits)| {
                view! {
                    <h2 class="found-in">{group_name(g)}</h2>
                    {hits.into_iter().map(|e| e.view.run()).collect_view()}
                }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <div class="settings-page">
            <nav class="groups" aria-label=t("nav.settings")>
                <label class="field">
                    {icon(Icon::Search)}
                    <input
                        type="search"
                        placeholder=t("settings.search")
                        aria-label=t("settings.search")
                        prop:value=move || query.get()
                        on:input=move |ev| query.set(event_target_value(&ev))
                    />
                </label>
                {GROUPS.map(|g| view! {
                    <a
                        href=Route::Settings(Some(g)).hash()
                        class:active=move || g == current && query.with(|q| q.trim().is_empty())
                        on:click=move |_| query.set(String::new())
                    >
                        {group_name(g)}
                    </a>
                }).collect_view()}
            </nav>
            <section class="group">{found}</section>
        </div>
    }
}

fn entries(g: Group) -> Vec<Entry> {
    match g {
        Group::Playback => playback(),
        Group::Visualizer => super::vis::settings(),
        Group::Appearance => appearance(),
        Group::Servers => servers(),
        Group::Troubleshooting => troubleshooting(),
        Group::About => about(),
        Group::Offline | Group::Local | Group::Devices => Vec::new(),
    }
}

fn opts(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(v, k)| ((*v).to_string(), t(k)))
        .collect()
}

// --- playback ----------------------------------------------------------------------------

/// Under what only the engine does, while the browser's audio element plays.
fn engine_only() -> AnyView {
    let app = app();
    (move || {
        (app.player.active.get() == Some(BackendKind::Element))
            .then(|| view! { <span class="hint">{t("settings.engine_only")}</span> })
    })
    .into_any()
}

fn playback() -> Vec<Entry> {
    let app = app();
    let backend_now = move || match app.player.active.get() {
        Some(BackendKind::Engine) => t("settings.backend_engine"),
        Some(BackendKind::Element) => t("settings.backend_element"),
        None => "–".into(),
    };
    let bitrates: Vec<(String, String)> = shared::choices::BIT_RATES
        .iter()
        .map(|&b| match b {
            0 => (b.to_string(), t("settings.original")),
            b => (b.to_string(), format!("{b} kbit/s")),
        })
        .collect();
    vec![
        entry(
            t("settings.backend"),
            move || {
                view! {
                    <span class="hint">{t("settings.backend_hint")} " " {t("settings.backend_now")} " " {backend_now}</span>
                    {(!BackendKind::engine_available())
                        .then(|| view! { <span class="hint warn">{t("settings.engine_needs_https")}</span> })}
                }
                .into_any()
            },
            |l| {
                select(
                    l,
                    "backend",
                    opts(&[
                        ("auto", "settings.auto"),
                        ("engine", "settings.backend_engine"),
                        ("element", "settings.backend_element"),
                    ]),
                    read(|s| s.backend.clone()),
                    |v| update(|s| s.backend = v),
                )
            },
        ),
        entry(t("settings.bitrate"), no_hint, move |l| {
            select(
                l,
                "bitrate",
                bitrates.clone(),
                read(|s| s.shared.playback.max_bit_rate.to_string()),
                |v| update(|s| s.shared.playback.max_bit_rate = v.parse().unwrap_or(0)),
            )
        }),
        entry(t("settings.format"), hint("settings.format_hint"), |l| {
            select(
                l,
                "format",
                shared::choices::FORMATS
                    .iter()
                    .map(|&f| match f {
                        "" => (String::new(), t("settings.original")),
                        "opus" => (f.into(), "Opus".into()),
                        f => (f.into(), f.to_uppercase()),
                    })
                    .collect(),
                read(|s| s.shared.playback.format.clone()),
                |v| update(|s| s.shared.playback.format = v),
            )
        }),
        entry(t("settings.replay_gain"), hint("settings.rg_hint"), |l| {
            let modes = [
                (ReplayGainSetting::Auto, "auto", "settings.auto"),
                (ReplayGainSetting::Track, "track", "settings.rg_track"),
                (ReplayGainSetting::Album, "album", "settings.rg_album"),
                (ReplayGainSetting::Off, "off", "settings.off"),
            ];
            select(
                l,
                "replay-gain",
                modes.iter().map(|(_, v, k)| ((*v).into(), t(k))).collect(),
                read(move |s| {
                    let m = s.shared.playback.replay_gain;
                    modes
                        .iter()
                        .find(|x| x.0 == m)
                        .map_or("off", |x| x.1)
                        .to_string()
                }),
                move |v| {
                    let m = modes
                        .iter()
                        .find(|x| x.1 == v)
                        .map_or(ReplayGainSetting::Off, |x| x.0);
                    update(|s| s.shared.playback.replay_gain = m);
                },
            )
        }),
        entry(
            t("settings.rg_preamp"),
            hint("settings.rg_preamp_hint"),
            |l| {
                range(
                    l,
                    (
                        *shared::GAIN_DB.start() as f64,
                        *shared::GAIN_DB.end() as f64,
                        f64::from(shared::choices::GAIN_STEP_DB),
                    ),
                    read(|s| f64::from(s.shared.playback.replay_gain_preamp)),
                    |v| update(|s| s.shared.playback.replay_gain_preamp = v as f32),
                    |v| format!("{v:+.1} dB"),
                )
            },
        ),
        entry(t("settings.rg_clip"), hint("settings.rg_clip_hint"), |l| {
            switch(l, read(|s| s.shared.playback.prevent_clipping), |v| {
                update(|s| s.shared.playback.prevent_clipping = v)
            })
        }),
        entry(
            t("settings.crossfade"),
            || {
                view! { <span class="hint">{t("settings.crossfade_hint")}</span> {engine_only()} }
                    .into_any()
            },
            |l| {
                range(
                    l,
                    (0.0, *shared::CROSSFADE_SECS.end() as f64, 0.5),
                    read(|s| f64::from(s.shared.playback.crossfade_secs)),
                    |v| update(|s| s.shared.playback.crossfade_secs = v as f32),
                    |v| {
                        if v == 0.0 {
                            t("settings.off")
                        } else {
                            format!("{v:.1} s")
                        }
                    },
                )
            },
        ),
        entry(t("settings.speed"), engine_only, |l| {
            range(
                l,
                (
                    *shared::SPEED.start() as f64,
                    *shared::SPEED.end() as f64,
                    0.05,
                ),
                read(|s| f64::from(s.shared.playback.speed_music)),
                |v| update(|s| s.shared.playback.speed_music = v as f32),
                |v| format!("{v:.2}×"),
            )
        }),
        equalizer(),
        entry(t("settings.sync_queue"), no_hint, |l| {
            switch(l, read(|s| s.shared.playback.sync_queue), |v| {
                update(|s| s.shared.playback.sync_queue = v)
            })
        }),
        entry(t("settings.scrobble"), no_hint, |l| {
            switch(l, read(|s| s.shared.playback.scrobble), |v| {
                update(|s| s.shared.playback.scrobble = v)
            })
        }),
    ]
}

/// "31 Hz", "1 kHz", "16 kHz".
/// A band's name, short under its slider and in full for screen readers.
fn band_name(hz: f32) -> (String, String) {
    if hz >= 1000.0 {
        (format!("{}k", hz / 1000.0), format!("{} kHz", hz / 1000.0))
    } else {
        (format!("{hz}"), format!("{hz} Hz"))
    }
}

/// PLAY-eq: on or off, the preamp and ten bands, heard at once.
fn equalizer() -> Entry {
    let on = read(|s| s.equalizer_on);
    let max = f64::from(eq::MAX_GAIN_DB);
    let db = |v: f64| format!("{v:+.1}");
    let band = move |(name, label): (String, String), i: Option<usize>| {
        let get =
            read(move |s| f64::from(i.map_or(s.equalizer.preamp_db, |i| s.equalizer.gains_db[i])));
        let set = move |v: f64| {
            update(|s| match i {
                Some(i) => s.equalizer.gains_db[i] = v as f32,
                None => s.equalizer.preamp_db = v as f32,
            });
        };
        view! {
            <div class="band">
                <span class="freq">{name}</span>
                {range(&label, (-max, max, 0.5), get, set, db)}
            </div>
        }
    };
    block(t("settings.equalizer"), move || {
        view! {
            <div class="setting" id="equalizer">
                <div class="what">
                    <span class="name">{t("settings.equalizer_on")}</span>
                    <span class="hint">{t("settings.equalizer_hint")}</span>
                    {engine_only()}
                </div>
                <div class="control">
                    {switch(&t("settings.equalizer"), on, |v| update(|s| s.equalizer_on = v))}
                </div>
            </div>
            <Show when=on>
                <div class="eq">
                    {band((t("settings.preamp"), t("settings.preamp")), None)}
                    {eq::BANDS.iter().enumerate().map(|(i, hz)| band(band_name(*hz), Some(i))).collect_view()}
                </div>
                <button class="reset" on:click=|_| update(|s| s.equalizer = Equalizer::default())>
                    {t("settings.equalizer_flat")}
                </button>
            </Show>
        }
        .into_any()
    })
}

// --- appearance --------------------------------------------------------------------------

fn appearance() -> Vec<Entry> {
    vec![
        entry(t("settings.theme"), no_hint, |l| {
            segmented(
                l,
                vec![
                    (Theme::System, t("settings.system")),
                    (Theme::Light, t("settings.light")),
                    (Theme::Dark, t("settings.dark")),
                    (Theme::Black, t("settings.black")),
                ],
                read(|s| s.shared.appearance.theme),
                |v| update(|s| s.shared.appearance.theme = v),
            )
        }),
        entry(t("settings.language"), no_hint, |l| {
            select(
                l,
                "language",
                vec![
                    ("auto".into(), t("settings.as_system")),
                    ("en".into(), "English".into()),
                    ("de".into(), "Deutsch".into()),
                ],
                read(|s| s.shared.appearance.language.code().to_string()),
                |v| {
                    let lang = match v.as_str() {
                        "en" => Language::En,
                        "de" => Language::De,
                        _ => Language::Auto,
                    };
                    update(|s| s.shared.appearance.language = lang);
                    // The texts are chosen once at the start.
                    if let Some(w) = web_sys::window() {
                        let _ = w.location().reload();
                    }
                },
            )
        }),
        block(t("settings.navigation"), || {
            view! {
                <p class="hint">{t("settings.navigation_hint")}</p>
                {super::nav::editor()}
            }
            .into_any()
        }),
    ]
}

// --- servers, troubleshooting, about -----------------------------------------------------

fn servers() -> Vec<Entry> {
    let app = app();
    let profiles = move || {
        let current = app.profiles.with(|p| p.current().map(Profile::key));
        app.profiles
            .get()
            .list
            .into_iter()
            .map(|p| {
                let key = p.key();
                let is_current = current.as_deref() == Some(key.as_str());
                let p2 = p.clone();
                view! {
                    <li class:current=is_current>
                        <div class="what">
                            <button class="link name" disabled=is_current on:click=move |_| {
                                app.player.send(infrasonic_engine::Command::Clear);
                                app.login(p2.clone());
                            }>{format!("{} · {}", p.name, p.username)}</button>
                            <span class="hint">{p.url.clone()}</span>
                        </div>
                        <button
                            class="icon-btn"
                            title=t("action.remove")
                            aria-label=t("action.remove")
                            disabled=is_current
                            on:click=move |_| {
                                app.profiles.update(|ps| {
                                    ps.remove(&key);
                                    ps.save();
                                });
                            }
                        >
                            {icon(Icon::Remove)}
                        </button>
                    </li>
                }
            })
            .collect_view()
    };
    let logout = move |_| {
        app.profiles.update(|ps| {
            if let Some(k) = ps.current().map(Profile::key) {
                ps.remove(&k);
            }
            ps.save();
        });
        app.logout();
    };
    let server = move || {
        app.info.get().map(|i| {
            format!(
                "{} {} · API {}{}",
                i.server_type.unwrap_or_else(|| "Subsonic".into()),
                i.server_version.unwrap_or_default(),
                i.version,
                if i.open_subsonic {
                    " · OpenSubsonic"
                } else {
                    ""
                }
            )
        })
    };
    vec![block(t("settings.servers"), move || {
        view! {
            <p class="hint">{server}</p>
            <ul class="profiles">{profiles}</ul>
            <div class="row">
                <button on:click=move |_| app.go(Route::Login)>{t("settings.add_server")}</button>
                <button on:click=logout>{t("settings.logout")}</button>
            </div>
        }
        .into_any()
    })]
}

fn troubleshooting() -> Vec<Entry> {
    vec![
        entry(
            t("settings.error_report_title"),
            hint("settings.error_report_hint"),
            |_| {
                let app = app();
                view! {
                    <button on:click=move |_| super::report::export(app)>{t("settings.error_report")}</button>
                }
                .into_any()
            },
        ),
        entry(
            t("settings.anonymize"),
            hint("settings.anonymize_hint"),
            |l| {
                switch(
                    l,
                    read(|s| s.shared.troubleshooting.anonymize_file_names),
                    |v| update(|s| s.shared.troubleshooting.anonymize_file_names = v),
                )
            },
        ),
    ]
}

fn about() -> Vec<Entry> {
    let fact = |key: &'static str, value: String| {
        entry(t(key), no_hint, move |_| {
            view! { <span class="fact">{value.clone()}</span> }.into_any()
        })
    };
    vec![
        fact("about.version", BUILD.version.into()),
        fact("about.commit", BUILD.commit.into()),
        fact("about.date", BUILD.date.into()),
        fact("about.licence", "GPL-3.0-only".into()),
        entry(t("about.source"), no_hint, |_| {
            view! {
                <a class="fact" href="https://github.com/FionaPreroll/infrasonic" target="_blank" rel="noopener">
                    "GitHub"
                </a>
            }
            .into_any()
        }),
        entry(t("help.title"), no_hint, |_| {
            let app = app();
            view! { <button on:click=move |_| app.help.set(true)>{t("about.show_keys")}</button> }
                .into_any()
        }),
    ]
}
