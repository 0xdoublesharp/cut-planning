//! Shared JSON contract for native Node and WebAssembly front ends.
// napi's generated registration constructor sets its own unsafe_code lint.
// Keep the bridge strict and forbid unsafe code in the request handler.
#![deny(unsafe_code)]
#![warn(missing_docs)]

mod request;
#[cfg(any(feature = "optimize", feature = "irregular"))]
mod session;
#[cfg(feature = "two-d")]
mod two_d_input;
use request::dispatch;

/// Execute one JSON request for the Node wrapper.
#[cfg(not(target_arch = "wasm32"))]
#[napi_derive::napi]
pub fn plan_json(input: String) -> napi::Result<String> {
    dispatch(&input).map_err(|e| napi::Error::from_reason(e.to_string()))
}

/// Execute one JSON request for the WebAssembly wrapper.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = planJson)]
pub fn plan_json(input: &str) -> Result<String, wasm_bindgen::JsError> {
    dispatch(input).map_err(|e| wasm_bindgen::JsError::new(&e.to_string()))
}
