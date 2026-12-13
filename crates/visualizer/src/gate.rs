// SPDX-License-Identifier: GPL-3.0-only
//! The gate before the graphics queue: a host that shares its device with the render thread
//! ([`crate::Visualizer::attach_textures`]) closes it while it reconfigures a surface of its own. wgpu waits for the
//! queue to run empty there, and fails if another thread submits meanwhile: the surface then keeps its old size
//! while the host draws at the new one.

use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use web_time::Instant;

#[derive(Debug, Default)]
pub(crate) struct Gate {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    closed: bool,
    /// The render thread is past the gate, drawing.
    inside: bool,
}

/// The render thread past the gate, until dropped.
pub(crate) struct Pass<'a>(&'a Gate);

impl Gate {
    /// Wait while the gate is closed, then go through.
    pub(crate) fn enter(&self) -> Pass<'_> {
        let mut s = self.state.lock();
        while s.closed {
            self.changed.wait(&mut s);
        }
        s.inside = true;
        Pass(self)
    }

    /// Close the gate and wait at most `wait` for the render thread to come out; whether it has.
    pub(crate) fn close(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let mut s = self.state.lock();
        s.closed = true;
        while s.inside {
            if self.changed.wait_until(&mut s, until).timed_out() {
                return !s.inside;
            }
        }
        true
    }

    pub(crate) fn open(&self) {
        self.state.lock().closed = false;
        self.changed.notify_all();
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        self.0.state.lock().inside = false;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_waits_for_the_render_thread_and_keeps_it_out_until_opened() {
        let gate = std::sync::Arc::new(Gate::default());
        let pass = gate.enter();
        assert!(
            !gate.close(Duration::ZERO),
            "the render thread is still inside"
        );
        drop(pass);
        assert!(gate.close(Duration::from_secs(10)));

        let (entered, has_entered) = crossbeam_channel::bounded(1);
        let thread = {
            let gate = std::sync::Arc::clone(&gate);
            std::thread::spawn(move || {
                let _pass = gate.enter();
                let _ = entered.send(());
            })
        };
        assert!(has_entered.try_recv().is_err(), "the gate is closed");
        gate.open();
        assert!(has_entered.recv_timeout(Duration::from_secs(10)).is_ok());
        thread.join().expect("render thread");
    }
}
