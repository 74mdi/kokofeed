//! The browser build. Everything here is compiled for `wasm32` only, so the other targets
//! see an empty crate and the workspace still builds everywhere.

#![cfg(target_arch = "wasm32")]

mod transport;

use kokofeed_http::Client;
use wasm_bindgen::prelude::*;

use crate::transport::WebTransport;

const USER_AGENT: &str = "Kokofeed/0.0.1 (+https://github.com/74mdi/kokofeed)";

/// The version of this build, so the page can show which core it loaded.
#[wasm_bindgen]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Look up a Bluesky handle or DID. Answers JSON: `{"did", "handle", "pds"}`.
#[wasm_bindgen(js_name = resolveIdentity)]
pub async fn resolve_identity(input: String) -> Result<String, JsValue> {
    let client = Client::new(WebTransport, USER_AGENT);
    let identity = kokofeed_atproto::resolve_identity(&client, &input)
        .await
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(serde_json::json!({
        "did": identity.did,
        "handle": identity.handle,
        "pds": identity.pds,
    })
    .to_string())
}
