// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer, drawn by Lactea into textures on the window's own GPU device and shown in the page's place, with
//! the starter presets built in.

use std::path::Path;
use std::sync::Arc;

use infrasonic_visualizer::Visualizer;
use slint::ComponentHandle;
use slint::wgpu_30::wgpu;
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};

use crate::ui::{App, Player};

mod starter {
    include!(concat!(env!("OUT_DIR"), "/starter.rs"));
}

/// Put the starter presets, the ones the Android app ships, into `dir`: once, and again when the player brings
/// others.
pub fn unpack_starter(dir: &Path) -> std::io::Result<()> {
    let stamp = dir.join("stamp");
    if std::fs::read_to_string(&stamp).is_ok_and(|s| s == starter::STARTER_STAMP) {
        return Ok(());
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    for (name, bytes) in starter::STARTER {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
    }
    std::fs::write(stamp, starter::STARTER_STAMP)
}

/// Render the visualizer into textures on the window's device, as large as its area, while it shows; each frame
/// replaces the picture.
pub fn attach(app: &App, visualizer: &Arc<Visualizer>) {
    hold_queue_while_resizing(app, visualizer);
    let weak = app.as_weak();
    let vis = Arc::clone(visualizer);
    let mut gpu: Option<(wgpu::Device, wgpu::Queue)> = None;
    let mut attached: Option<(u32, u32)> = None;
    let notified = app.window().set_rendering_notifier(move |state, api| {
        if let (
            slint::RenderingState::RenderingSetup,
            slint::GraphicsAPI::WGPU30 { device, queue, .. },
        ) = (&state, api)
        {
            gpu = Some((device.clone(), queue.clone()));
        }
        if !matches!(state, slint::RenderingState::BeforeRendering) {
            return;
        }
        // The window's surface has its new size by now.
        vis.release_queue();
        let (Some(app), Some((device, queue))) = (weak.upgrade(), &gpu) else {
            return;
        };
        let scale = app.window().scale_factor();
        let size = (
            (app.get_picture_width() * scale) as u32,
            (app.get_picture_height() * scale) as u32,
        );
        let wanted =
            (app.global::<Player>().get_visualizer() && size.0 > 0 && size.1 > 0).then_some(size);
        if wanted == attached {
            return;
        }
        match (wanted, attached) {
            (None, _) => vis.detach(),
            (Some((w, h)), Some(_)) => vis.resize(w, h),
            (Some((w, h)), None) => {
                let to = weak.clone();
                vis.attach_textures(device.clone(), queue.clone(), w, h, move |frame| {
                    let to = to.clone();
                    // The texture goes to the UI thread, which shows it at its next frame.
                    let _ = slint::invoke_from_event_loop(move || {
                        if let (Some(app), Ok(picture)) =
                            (to.upgrade(), slint::Image::try_from(frame))
                        {
                            app.set_picture(picture);
                        }
                    });
                });
            }
        }
        attached = wanted;
    });
    if let Err(e) = notified {
        tracing::warn!("no visualizer: {e}");
    }
}

/// Keep the visualizer off the queue while the window resizes. Slint reconfigures the window's surface right after
/// the event, and wgpu waits there for the queue the two share to run empty: a frame the visualizer submits
/// meanwhile fails the surface's new size, which the window then draws at regardless ("attachments have differing
/// sizes"). The visualizer goes on once the window draws, or else after the event.
fn hold_queue_while_resizing(app: &App, visualizer: &Arc<Visualizer>) {
    let vis = Arc::clone(visualizer);
    app.window().on_winit_window_event(move |_, event| {
        use winit::event::WindowEvent as E;
        if matches!(event, E::Resized(_) | E::ScaleFactorChanged { .. }) {
            vis.hold_queue();
            let vis = Arc::clone(&vis);
            let _ = slint::invoke_from_event_loop(move || vis.release_queue());
        }
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests {
    use infrasonic_visualizer::Collections;

    use super::*;

    #[test]
    fn the_starter_presets_are_unpacked_once_and_anew_when_they_change() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("starter");
        unpack_starter(&dir).expect("unpacked");
        let presets = Collections::new(std::slice::from_ref(&dir), Vec::new());
        let shipped = starter::STARTER
            .iter()
            .filter(|(name, _)| name.ends_with(".milk"))
            .count();
        assert!(shipped > 0);
        assert_eq!(presets.len(), shipped);

        // Kept as they are while the stamp is the same.
        let extra = dir.join("presets/extra.milk");
        std::fs::write(&extra, "[preset00]").expect("written");
        unpack_starter(&dir).expect("unpacked");
        assert!(extra.exists());

        // Others replace them.
        std::fs::write(dir.join("stamp"), "older").expect("written");
        unpack_starter(&dir).expect("unpacked");
        assert!(!extra.exists());
        assert_eq!(
            Collections::new(&[dir], Vec::new()).len(),
            shipped,
            "the presets of this build"
        );
    }
}
