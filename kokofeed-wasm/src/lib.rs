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

/// Ask a Mastodon-compatible server what it is and what it supports. Answers JSON with the
/// domain, software, version and capability flags.
#[wasm_bindgen(js_name = inspectInstance)]
pub async fn inspect_instance(input: String) -> Result<String, JsValue> {
    let fail = |e: &dyn std::fmt::Display| JsValue::from_str(&e.to_string());
    let origin = kokofeed_http::origin_from_input(&input).map_err(|e| fail(&e))?;
    let client = Client::new(WebTransport, USER_AGENT);
    let info = kokofeed_mastodon::fetch_instance(&client, &origin)
        .await
        .map_err(|e| fail(&e))?;
    Ok(serde_json::json!({
        "domain": info.domain,
        "title": info.title,
        "software": format!("{:?}", info.software),
        "version": info.version,
        "capabilities": info.capabilities,
    })
    .to_string())
}
