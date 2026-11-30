// SPDX-License-Identifier: GPL-3.0-only
//! What the page and the workers share for talking to JavaScript.

use infrasonic_core::diagnostics::{self, Line};
use js_sys::{Reflect, Uint8Array};
use tracing::Level;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{ReadableStreamDefaultReader, Response, console};

/// What this program logs (`info` and up) goes to `post`, for the error report, and to the
/// console.
pub fn log_to(post: fn(Line)) {
    let sink = diagnostics::layer(move |line: Line| {
        let text = JsValue::from_str(&line.to_string());
        match line.level {
            Level::ERROR => console::error_1(&text),
            Level::WARN => console::warn_1(&text),
            _ => console::log_1(&text),
        }
        post(line);
    });
    let _ = tracing_subscriber::registry()
        .with(sink.with_filter(LevelFilter::INFO))
        .try_init();
}

/// The text of a JavaScript error: its message, or what it says of itself.
pub fn err(e: JsValue) -> String {
    e.as_string()
        .or_else(|| {
            Reflect::get(&e, &"message".into())
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{e:?}"))
}

/// Wait `ms` milliseconds, in a worker.
pub async fn sleep(ms: i32) {
    let scope: web_sys::WorkerGlobalScope = js_sys::global().unchecked_into();
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = scope.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = JsFuture::from(promise).await;
}

/// Hand the body of `resp` to `take` piece by piece as it arrives, so that nothing more than a
/// piece is held unless `take` keeps it. Stops at the first error: one of reading (made by
/// `failed`) or one `take` returns, which also cancels the download.
pub async fn read_body<E>(
    resp: &Response,
    failed: impl Fn(String) -> E,
    mut take: impl FnMut(Uint8Array) -> Result<(), E>,
) -> Result<(), E> {
    let reader: ReadableStreamDefaultReader = resp
        .body()
        .ok_or_else(|| failed("no response body".into()))?
        .get_reader()
        .unchecked_into();
    loop {
        let chunk = JsFuture::from(reader.read())
            .await
            .map_err(|e| failed(err(e)))?;
        if Reflect::get(&chunk, &"done".into()).is_ok_and(|d| d.is_truthy()) {
            return Ok(());
        }
        let part = Reflect::get(&chunk, &"value".into())
            .ok()
            .and_then(|v| v.dyn_into::<Uint8Array>().ok())
            .ok_or_else(|| failed("no bytes in the response".into()))?;
        if let Err(e) = take(part) {
            let _ = reader.cancel();
            return Err(e);
        }
    }
}
