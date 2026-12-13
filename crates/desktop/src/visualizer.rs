// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer, drawn by Lactea into textures on the window's own GPU device and shown in the page's place.

use std::sync::Arc;

use infrasonic_visualizer::Visualizer;
use slint::ComponentHandle;
use slint::wgpu_30::wgpu;
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};

use crate::ui::{App, Player};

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
