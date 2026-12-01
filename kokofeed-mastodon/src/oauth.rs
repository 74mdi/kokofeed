//! Mastodon OAuth: per-instance app registration, authorization code with PKCE, token
//! exchange and revocation. Randomness comes from the caller, which owns the OS generator.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use kokofeed_http::{Client, Request, Transport};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use crate::error::{http_error, MastodonError};

/// The scopes Kokofeed asks for.
pub const SCOPES: &str = "read write follow push";

/// A client id and secret issued by one instance. The secret belongs in the OS keystore.
#[derive(Clone, PartialEq, Eq)]
pub struct AppCredentials {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for AppCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppCredentials")
            .field("client_id", &self.client_id)
            .field("client_secret", &"[hidden]")
            .finish()
    }
}

/// An access token. Mastodon tokens do not expire and have no refresh token.
#[derive(Clone, PartialEq, Eq)]
pub struct Token {
    pub access_token: String,
    pub scope: String,
    pub created_at: Option<i64>,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token")
            .field("access_token", &"[hidden]")
            .field("scope", &self.scope)
            .field("created_at", &self.created_at)
            .finish()
    }
}

/// A PKCE verifier and its S256 challenge.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    /// Build a pair from 32 random bytes (43 characters once encoded, the RFC 7636 minimum).
    pub fn from_random(bytes: &[u8; 32]) -> Pkce {
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce {
            verifier,
            challenge,
        }
    }
}

impl Pkce {
    /// Rebuild a pair from a verifier saved before the browser trip.
    pub fn from_verifier(verifier: String) -> Pkce {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce {
            verifier,
            challenge,
        }
    }
}

/// An opaque anti-forgery value for the `state` parameter.
pub fn state_from_random(bytes: &[u8; 16]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn endpoint(origin: &Url, path: &str) -> Result<String, MastodonError> {
    origin
        .join(path)
        .map(String::from)
        .map_err(|_| kokofeed_http::NetError::InvalidUrl.into())
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
        .into_bytes()
}

fn form_request(url: &str, pairs: &[(&str, &str)]) -> Request {
    Request::post(url, form(pairs))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .limits(kokofeed_http::Limits::metadata())
}

#[derive(Deserialize)]
struct AppReply {
    client_id: String,
    client_secret: String,
}

/// Register Kokofeed with one instance. Call it once per instance and keep the result.
pub async fn register_app<T: Transport>(
    client: &Client<T>,
    origin: &Url,
    client_name: &str,
    redirect_uri: &str,
    website: &str,
) -> Result<AppCredentials, MastodonError> {
    let url = endpoint(origin, "/api/v1/apps")?;
    let req = form_request(
        &url,
        &[
            ("client_name", client_name),
            ("redirect_uris", redirect_uri),
            ("scopes", SCOPES),
            ("website", website),
        ],
    );
    let res = client.execute(req).await?;
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    let reply: AppReply = serde_json::from_slice(&res.body)
        .map_err(|e| MastodonError::BadResponse(format!("app registration: {e}")))?;
    if reply.client_id.is_empty() || reply.client_secret.is_empty() {
        return Err(MastodonError::BadResponse(
            "app registration returned empty credentials".to_owned(),
        ));
    }
    Ok(AppCredentials {
        client_id: reply.client_id,
        client_secret: reply.client_secret,
    })
}

/// The page the user opens to approve the app.
pub fn authorize_url(
    origin: &Url,
    creds: &AppCredentials,
    redirect_uri: &str,
    state: &str,
    pkce: &Pkce,
) -> Result<String, MastodonError> {
    let mut url = origin
        .join("/oauth/authorize")
        .map_err(|_| kokofeed_http::NetError::InvalidUrl)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &creds.client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", SCOPES)
        .append_pair("state", state)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.into())
}

/// Read the redirect the browser came back with and return the code, after checking `state`.
pub fn parse_callback(callback: &str, expected_state: &str) -> Result<String, MastodonError> {
    let url = Url::parse(callback)
        .map_err(|_| MastodonError::BadResponse("the redirect was not a URL".to_owned()))?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Err(MastodonError::StateMismatch);
    }
    if let Some(e) = error {
        return Err(MastodonError::Denied(e));
    }
    code.filter(|c| !c.is_empty()).ok_or_else(|| {
        MastodonError::BadResponse("the redirect had no authorization code".to_owned())
    })
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    created_at: Option<i64>,
}

/// Trade the authorization code for an access token.
pub async fn exchange_code<T: Transport>(
    client: &Client<T>,
    origin: &Url,
    creds: &AppCredentials,
    redirect_uri: &str,
    code: &str,
    pkce: &Pkce,
) -> Result<Token, MastodonError> {
    let url = endpoint(origin, "/oauth/token")?;
    let req = form_request(
        &url,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &creds.client_id),
            ("client_secret", &creds.client_secret),
            ("redirect_uri", redirect_uri),
            ("code", code),
            ("code_verifier", &pkce.verifier),
            ("scope", SCOPES),
        ],
    );
    let res = client.execute(req).await?;
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    let reply: TokenReply = serde_json::from_slice(&res.body)
        .map_err(|e| MastodonError::BadResponse(format!("token: {e}")))?;
    if reply.access_token.is_empty() {
        return Err(MastodonError::BadResponse("empty access token".to_owned()));
    }
    Ok(Token {
        access_token: reply.access_token,
        scope: reply.scope,
        created_at: reply.created_at,
    })
}

/// Tell the server to forget the token. Call it on sign-out.
pub async fn revoke<T: Transport>(
    client: &Client<T>,
    origin: &Url,
    creds: &AppCredentials,
    token: &Token,
) -> Result<(), MastodonError> {
    let url = endpoint(origin, "/oauth/revoke")?;
    let req = form_request(
        &url,
        &[
            ("client_id", &creds.client_id),
            ("client_secret", &creds.client_secret),
            ("token", &token.access_token),
        ],
    );
    let res = client.execute(req).await?;
    if res.is_success() {
        Ok(())
    } else {
        Err(http_error(res.status, &res.body))
    }
}
