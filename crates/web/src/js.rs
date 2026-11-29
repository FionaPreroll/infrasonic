// SPDX-License-Identifier: GPL-3.0-only
//! What the page and the workers share for talking to JavaScript.

use js_sys::Reflect;
use wasm_bindgen::JsValue;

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
