// SPDX-License-Identifier: GPL-3.0-only
//! The live wallpaper (VIS-wallpaper), on macOS: while music plays, a visualizer of its own draws into a window over
//! a whole screen, above the system's wallpaper and below the icons and windows. In silence the window is gone and
//! the system's wallpaper shows. Under a window that covers the whole screen nothing is drawn (wgpu asks the system
//! whether the window is seen). Its state is its own: nothing outside this module reaches its fields.

use std::sync::Arc;

use infrasonic_core::engine::PlayState;
use infrasonic_core::settings as shared;
use infrasonic_visualizer::{Settings as VisSettings, Visualizer};
use slint::ComponentHandle;
use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::winit_030::winit::monitor::MonitorHandle;
use slint::winit_030::winit::window::{Window, WindowAttributes};
use slint::winit_030::{invoke_from_active_event_loop, winit};

use super::{Desktop, Msg};
use crate::battery::Level;
use crate::ui::Player;

/// The wallpaper's visualizer, and its window while it shows.
#[derive(Debug)]
pub struct Wallpaper {
    visualizer: Arc<Visualizer>,
    state: State,
    /// The preset taken over from the player's own visualizer, while that shows too.
    following: Option<String>,
}

#[derive(Debug)]
enum State {
    Closed,
    /// Asked for; it comes as [`Msg::Wallpaper`].
    Opening,
    Open(Shown),
    /// The system gave none; tried again once the setting changes.
    Failed,
}

/// The wallpaper's window and the place of the screen it covers.
#[derive(Debug)]
pub struct Shown {
    window: Arc<Window>,
    place: Place,
}

type Place = (PhysicalPosition<i32>, PhysicalSize<u32>);

impl Wallpaper {
    pub(super) fn new(visualizer: Arc<Visualizer>) -> Self {
        Self {
            visualizer,
            state: State::Closed,
            following: None,
        }
    }

    pub(super) fn visualizer(&self) -> Arc<Visualizer> {
        Arc::clone(&self.visualizer)
    }

    /// The player's settings `of` the visualizer, at the wallpaper's own frame rate.
    pub(super) fn set_settings(&self, of: &VisSettings, fps: u32) {
        self.visualizer
            .set_settings(VisSettings { fps, ..of.clone() });
    }

    /// Try again after a change of the settings.
    pub(super) fn retry(&mut self) {
        if matches!(self.state, State::Failed) {
            self.state = State::Closed;
        }
    }

    /// Show the same preset as the player's visualizer while that is on screen (`current`), and hold it then; after
    /// it, go on alone, holding the preset if the player does.
    fn follow(&mut self, current: Option<String>, held: bool) {
        match current {
            Some(id) if self.following.as_ref() != Some(&id) => {
                self.visualizer.show(&id);
                self.visualizer.hold(true);
                self.following = Some(id);
            }
            Some(_) => {}
            None => {
                if self.following.take().is_some() {
                    self.visualizer.hold(held);
                }
            }
        }
    }

    /// Whether it shows the player's preset rather than one of its own.
    pub(super) fn following(&self) -> bool {
        self.following.is_some()
    }

    fn close(&mut self) {
        // The renderer first: it holds the window too, and the last holder closes it, which only works from another
        // thread while the main one is not waiting for that thread.
        self.visualizer.detach();
        self.state = State::Closed;
    }
}

/// Whether the wallpaper shows: switched on, while music plays or is about to, and on battery only where asked for.
fn wanted(v: &shared::Visualizer, state: PlayState, battery: Option<Level>) -> bool {
    v.wallpaper
        && matches!(state, PlayState::Playing | PlayState::Buffering)
        && (v.wallpaper_on_battery || battery.is_none_or(|b| b.charging))
}

/// The screen called `chosen`, or the main one where none is chosen or it is away.
fn screen(
    mut all: impl Iterator<Item = MonitorHandle>,
    main: Option<MonitorHandle>,
    chosen: &str,
) -> Option<MonitorHandle> {
    all.find(|m| !chosen.is_empty() && m.name().as_deref() == Some(chosen))
        .or(main)
}

fn place(screen: &MonitorHandle) -> Place {
    (screen.position(), screen.size())
}

/// Open the window over the screen `chosen`, below the icons.
fn open(event_loop: &ActiveEventLoop, chosen: &str) -> Result<Shown, String> {
    let screen = screen(
        event_loop.available_monitors(),
        event_loop.primary_monitor(),
        chosen,
    )
    .ok_or("no screen")?;
    let place = place(&screen);
    let window = event_loop
        .create_window(attributes(place))
        .map_err(|e| e.to_string())?;
    below_icons(&window)?;
    Ok(Shown {
        window: Arc::new(window),
        place,
    })
}

fn attributes((position, size): Place) -> WindowAttributes {
    let attributes = WindowAttributes::default()
        .with_title("infrasonic")
        .with_decorations(false)
        .with_resizable(false)
        .with_visible(false)
        .with_active(false)
        .with_position(position)
        .with_inner_size(size);
    #[cfg(target_os = "macos")]
    let attributes =
        winit::platform::macos::WindowAttributesExtMacOS::with_has_shadow(attributes, false);
    attributes
}

#[cfg(target_os = "macos")]
use crate::macos::below_icons;

#[cfg(not(target_os = "macos"))]
fn below_icons(_: &winit::window::Window) -> Result<(), String> {
    Err("not on this system".into())
}

impl Desktop {
    /// Show or close the wallpaper as what plays, the settings, the battery and the screens ask for.
    pub(super) fn follow_wallpaper(&mut self, playing: PlayState) {
        let v = &self.config.visualizer;
        let (Some(wallpaper), Some(vis)) = (&mut self.wallpaper, &self.vis) else {
            return;
        };
        let wanted = wanted(v, playing, vis.battery());
        match &wallpaper.state {
            State::Closed if wanted => {
                let (to, chosen) = (self.to.clone(), v.wallpaper_screen.clone());
                let asked = invoke_from_active_event_loop(move |event_loop| {
                    let _ = to.send(Msg::Wallpaper(open(event_loop, &chosen)));
                });
                wallpaper.state = match asked {
                    Ok(()) => State::Opening,
                    Err(e) => {
                        tracing::warn!("no live wallpaper: {e}");
                        State::Failed
                    }
                };
            }
            State::Open(shown) => {
                let window = &shown.window;
                let now = screen(
                    window.available_monitors(),
                    window.primary_monitor(),
                    &v.wallpaper_screen,
                );
                // On another screen, or one that changed: opened anew at the next tick.
                if !wanted || now.map(|s| place(&s)) != Some(shown.place) {
                    wallpaper.close();
                }
            }
            _ => {}
        }
        wallpaper.follow(vis.on_screen(), vis.visualizer().held());
    }

    /// The window asked for is there: draw into it.
    pub(super) fn wallpaper_opened(&mut self, opened: Result<Shown, String>) {
        let Some(wallpaper) = &mut self.wallpaper else {
            return;
        };
        wallpaper.state = match opened {
            Ok(shown) => {
                let (_, size) = shown.place;
                wallpaper
                    .visualizer
                    .attach(Arc::clone(&shown.window), size.width, size.height);
                State::Open(shown)
            }
            Err(e) => {
                tracing::warn!("no live wallpaper: {e}");
                State::Failed
            }
        };
    }

    /// The window was asked to close: whether the player goes on without it, for the live wallpaper. Then its own
    /// visualizer rests.
    pub fn close_window(&mut self) -> bool {
        let v = &self.config.visualizer;
        if self.wallpaper.is_none() || !v.wallpaper || !v.wallpaper_keeps_running {
            return false;
        }
        if let (Some(app), Some(vis)) = (self.ui(), &self.vis) {
            app.global::<Player>().set_visualizer(false);
            vis.visualizer().detach();
            // It lies on the graphics device of the window that goes.
            app.set_picture(slint::Image::default());
        }
        true
    }

    /// Bring the window back after [`Self::close_window`].
    pub(super) fn show_window(&self) {
        if let Some(app) = self.ui()
            && !app.window().is_visible()
            && let Err(e) = app.show()
        {
            tracing::warn!("the window does not come back: {e}");
        }
    }

    /// The player ends: so does the wallpaper.
    pub fn close_wallpaper(&mut self) {
        if let Some(wallpaper) = &mut self.wallpaper {
            wallpaper.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use infrasonic_core::engine::scope::Scope;

    use super::*;

    #[test]
    fn it_shows_while_music_plays_and_on_battery_where_asked_for() {
        let on = shared::Visualizer {
            wallpaper: true,
            ..Default::default()
        };
        let battery = |charging| {
            Some(Level {
                percent: 60,
                charging,
            })
        };
        assert!(wanted(&on, PlayState::Playing, None));
        assert!(wanted(&on, PlayState::Buffering, battery(true)));
        assert!(!wanted(&on, PlayState::Paused, None));
        assert!(!wanted(&on, PlayState::Stopped, None));
        assert!(!wanted(&on, PlayState::Playing, battery(false)));
        let also_on_battery = shared::Visualizer {
            wallpaper_on_battery: true,
            ..on
        };
        assert!(wanted(&also_on_battery, PlayState::Playing, battery(false)));
        assert!(!wanted(
            &shared::Visualizer::default(),
            PlayState::Playing,
            None
        ));
    }

    #[test]
    fn it_shows_the_players_preset_while_that_is_on_screen() {
        let mut wallpaper = Wallpaper::new(Arc::new(Visualizer::new(Scope::new())));
        wallpaper.follow(None, false);
        assert!(!wallpaper.following() && !wallpaper.visualizer.held());
        wallpaper.follow(Some("a.milk".into()), false);
        assert!(wallpaper.following() && wallpaper.visualizer.held());
        wallpaper.follow(None, false);
        assert!(!wallpaper.following() && !wallpaper.visualizer.held());
        wallpaper.follow(Some("a.milk".into()), true);
        wallpaper.follow(None, true);
        assert!(wallpaper.visualizer.held(), "held in the player");
    }
}
