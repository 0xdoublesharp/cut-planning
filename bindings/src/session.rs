//! Per-instance owners for the JS pull API. Explicit close and GC both drop the planner.
use super::request::Session;
#[cfg(not(target_arch = "wasm32"))]
use napi_derive::napi;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// One active sheet stream, never shared between JS callers.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
#[cfg_attr(not(target_arch = "wasm32"), napi)]
pub struct SheetCursor {
    session: Option<Session>,
    summary: String,
}

impl SheetCursor {
    fn open(input: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let (session, summary) = Session::open(input)?;
        Ok(Self { session: Some(session), summary })
    }

    fn read(&mut self) -> Result<String, Box<dyn std::error::Error>> {
        self.session.as_mut().ok_or("closed sheet cursor")?.pull()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[napi]
impl SheetCursor {
    /// Prepare the selected layout once.
    #[napi(constructor)]
    pub fn new(input: String) -> napi::Result<Self> {
        Self::open(&input).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    /// Metadata for the selected layout.
    #[napi]
    pub fn summary(&self) -> String {
        self.summary.clone()
    }

    /// Serialize only the next sheet.
    #[napi]
    pub fn pull(&mut self) -> napi::Result<String> {
        self.read().map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    /// Release memory immediately on completion, cancellation or a consumer error.
    #[napi]
    pub fn close(&mut self) {
        self.session = None;
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl SheetCursor {
    /// Prepare the selected layout once.
    #[wasm_bindgen(constructor)]
    pub fn new(input: &str) -> Result<SheetCursor, JsError> {
        Self::open(input).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Metadata for the selected layout.
    pub fn summary(&self) -> String {
        self.summary.clone()
    }

    /// Serialize only the next sheet. The wrapper calls wasm-bindgen's free on exit.
    pub fn pull(&mut self) -> Result<String, JsError> {
        self.read().map_err(|e| JsError::new(&e.to_string()))
    }
}
