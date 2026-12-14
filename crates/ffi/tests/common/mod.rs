// SPDX-License-Identifier: GPL-3.0-only
//! What the tests of the Kotlin interface share.

use std::sync::Arc;
use std::time::Duration;

/// Run an async call the way Kotlin does: from a thread outside the runtime.
/// A minimal executor: the futures only wait for runtime tasks.
pub fn block<T>(f: impl Future<Output = T>) -> T {
    use std::pin::pin;
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park_timeout(Duration::from_millis(50));
    }
}
