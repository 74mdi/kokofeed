//! The browser build. Everything here is compiled for `wasm32` only, so the other targets
//! see an empty crate and the workspace still builds everywhere.

#![cfg(target_arch = "wasm32")]

mod transport;

use kokofeed_atproto::{DpopKey, LoginRandom, OAuthClient, PendingLogin};
use kokofeed_design::{Preset, Shape, Theme};
use kokofeed_http::Client;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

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

mod app;
pub use app::Kokofeed;

/// A theme file for the look the app shows: a preset, an accent or none, and a corner shape.
#[wasm_bindgen(js_name = themeFile)]
pub fn theme_file(
    preset: String,
    accent: Option<String>,
    shape: String,
) -> Result<String, JsValue> {
    let chosen = Preset::ALL
        .into_iter()
        .find(|p| p.key() == preset)
        .unwrap_or(Preset::Dark);
    let theme = kokofeed_design::compose(chosen, accent.as_deref(), Shape::from_key(&shape))
        .map_err(|e| fail(&e))?;
    theme.to_json().map_err(|e| fail(&e))
}

/// Checks a theme file and answers it as JSON. The message on failure says what was wrong.
#[wasm_bindgen(js_name = themeFromFile)]
pub fn theme_from_file(text: &str) -> Result<String, JsValue> {
    let theme = Theme::from_json(text).map_err(|e| fail(&e))?;
    serde_json::to_string(&theme).map_err(|e| fail(&e))
}

fn fail(e: &dyn std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Fill a buffer from the browser's secure random generator.
fn random_bytes<const N: usize>() -> Result<[u8; N], JsValue> {
    let crypto = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("crypto"))?;
    let fill = js_sys::Reflect::get(&crypto, &JsValue::from_str("getRandomValues"))?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| JsValue::from_str("this browser has no secure random generator"))?;
    let array = js_sys::Uint8Array::new_with_length(N as u32);
    fill.call1(&crypto, &array)?;
    let mut out = [0u8; N];
    array.copy_to(&mut out);
    Ok(out)
}

fn jti_source() -> impl FnMut() -> String {
    || {
        let bytes = random_bytes::<16>().unwrap_or([0; 16]);
        kokofeed_atproto::new_jti(&bytes)
    }
}

fn app(client_id: String, redirect_uri: String) -> OAuthClient {
    OAuthClient {
        client_id,
        redirect_uri,
    }
}

/// Start a Bluesky sign-in. Answers JSON: `{"url", "pending", "dpopSeed"}`. Open `url`, and keep
/// `pending` and `dpopSeed` (a list of numbers) until the browser comes back.
#[wasm_bindgen(js_name = beginBlueskyLogin)]
pub async fn begin_bluesky_login(
    input: String,
    client_id: String,
    redirect_uri: String,
) -> Result<String, JsValue> {
    let seed = random_bytes::<32>()?;
    let key = DpopKey::from_random(&seed).map_err(|e| fail(&e))?;
    let random = LoginRandom {
        pkce_verifier: random_bytes::<32>()?,
        state: random_bytes::<16>()?,
    };
    let client = Client::new(WebTransport, USER_AGENT);
    let (url, pending) = kokofeed_atproto::begin_login(
        &client,
        &app(client_id, redirect_uri),
        &input,
        &key,
        &random,
        &mut jti_source(),
    )
    .await
    .map_err(|e| fail(&e))?;
    Ok(
        serde_json::json!({ "url": url, "pending": pending, "dpopSeed": seed.to_vec() })
            .to_string(),
    )
}

/// Finish a Bluesky sign-in from the address the browser came back to. Answers JSON:
/// `{"session", "dpopKey"}`, both secret: save them only in the encrypted store.
#[wasm_bindgen(js_name = finishBlueskyLogin)]
pub async fn finish_bluesky_login(
    pending_json: String,
    callback_url: String,
    dpop_seed: Vec<u8>,
    client_id: String,
    redirect_uri: String,
) -> Result<String, JsValue> {
    let pending: PendingLogin = serde_json::from_str(&pending_json).map_err(|e| fail(&e))?;
    let seed: [u8; 32] = dpop_seed
        .try_into()
        .map_err(|_| JsValue::from_str("the saved key has the wrong length"))?;
    let key = DpopKey::from_random(&seed).map_err(|e| fail(&e))?;
    let client = Client::new(WebTransport, USER_AGENT);
    let session = kokofeed_atproto::finish_login(
        &client,
        &app(client_id, redirect_uri),
        &pending,
        &callback_url,
        &key,
        &mut jti_source(),
    )
    .await
    .map_err(|e| fail(&e))?;
    Ok(serde_json::json!({ "session": session, "dpopKey": key.private_bytes() }).to_string())
}

/// Start a Mastodon sign-in on one instance: registers the app there, then answers JSON
/// `{"url", "origin", "clientId", "clientSecret", "verifier", "state"}`. Keep all but `url`
/// until the browser comes back. The client secret belongs in the encrypted store.
#[wasm_bindgen(js_name = beginMastodonLogin)]
pub async fn begin_mastodon_login(
    instance: String,
    redirect_uri: String,
    website: String,
) -> Result<String, JsValue> {
    let origin = kokofeed_http::origin_from_input(&instance).map_err(|e| fail(&e))?;
    let client = Client::new(WebTransport, USER_AGENT);
    let creds =
        kokofeed_mastodon::register_app(&client, &origin, "Kokofeed", &redirect_uri, &website)
            .await
            .map_err(|e| fail(&e))?;
    let pkce = kokofeed_mastodon::Pkce::from_random(&random_bytes::<32>()?);
    let state = kokofeed_mastodon::state_from_random(&random_bytes::<16>()?);
    let url = kokofeed_mastodon::authorize_url(&origin, &creds, &redirect_uri, &state, &pkce)
        .map_err(|e| fail(&e))?;
    Ok(serde_json::json!({
        "url": url,
        "origin": origin.as_str(),
        "clientId": creds.client_id,
        "clientSecret": creds.client_secret,
        "verifier": pkce.verifier,
        "state": state,
    })
    .to_string())
}

/// Finish a Mastodon sign-in. Answers JSON `{"accessToken", "scope"}`; the token is secret.
#[wasm_bindgen(js_name = finishMastodonLogin)]
pub async fn finish_mastodon_login(
    origin: String,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    callback_url: String,
    verifier: String,
    state: String,
) -> Result<String, JsValue> {
    let origin = kokofeed_http::origin_from_input(&origin).map_err(|e| fail(&e))?;
    let code = kokofeed_mastodon::parse_callback(&callback_url, &state).map_err(|e| fail(&e))?;
    let pkce = kokofeed_mastodon::Pkce::from_verifier(verifier);
    let creds = kokofeed_mastodon::AppCredentials {
        client_id,
        client_secret,
    };
    let client = Client::new(WebTransport, USER_AGENT);
    let token =
        kokofeed_mastodon::exchange_code(&client, &origin, &creds, &redirect_uri, &code, &pkce)
            .await
            .map_err(|e| fail(&e))?;
    Ok(serde_json::json!({ "accessToken": token.access_token, "scope": token.scope }).to_string())
}
