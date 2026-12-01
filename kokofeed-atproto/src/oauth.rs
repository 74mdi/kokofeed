//! AT Protocol OAuth for a public client: PAR, PKCE S256, DPoP with server nonces, the
//! issuer check on the redirect, token exchange, rotating refresh and revoke.
//!
//! Nothing here keeps state. [`begin_login`] returns a [`PendingLogin`] the caller stores
//! until the browser comes back, and every call that changes tokens returns the new
//! [`Session`] for the caller to save. Randomness is supplied by the caller.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use kokofeed_http::{Client, Request, Response, Transport};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::discovery::{discover_auth_server, AuthServer};
use crate::dpop::{DpopKey, ProofParams};
use crate::error::{http_error, AtprotoError};
use crate::identity::resolve_identity;

/// Who the app is to the authorization server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthClient {
    /// The URL of the client metadata document, for example
    /// `https://kokofeed.pages.dev/oauth/client-metadata-web.json`.
    pub client_id: String,
    /// Where the browser is sent back to. Must match the metadata document.
    pub redirect_uri: String,
}

/// Random values for one login, from the OS generator.
#[derive(Debug, Clone, Copy)]
pub struct LoginRandom {
    pub pkce_verifier: [u8; 32],
    pub state: [u8; 16],
}

/// Everything to remember between sending the person to the browser and their return.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingLogin {
    pub did: String,
    pub handle: Option<String>,
    pub pds: String,
    pub issuer: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub state: String,
    pub verifier: String,
    pub scope: String,
    pub auth_nonce: Option<String>,
}

impl std::fmt::Debug for PendingLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingLogin")
            .field("did", &self.did)
            .field("issuer", &self.issuer)
            .field("verifier", &"[hidden]")
            .finish()
    }
}

/// A signed-in account's tokens. Save it in the OS keystore; it is never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub did: String,
    pub handle: Option<String>,
    pub pds: String,
    pub issuer: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    /// When the access token stops working, in milliseconds since the Unix epoch.
    pub expires_at_ms: i64,
    pub scope: String,
    pub auth_nonce: Option<String>,
    pub pds_nonce: Option<String>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("did", &self.did)
            .field("pds", &self.pds)
            .field("access_token", &"[hidden]")
            .field("refresh_token", &"[hidden]")
            .finish()
    }
}

/// Makes proof identifiers. The caller backs it with the OS generator.
pub trait JtiSource {
    fn next_jti(&mut self) -> String;
}

impl JtiSource for Box<dyn JtiSource + Send> {
    fn next_jti(&mut self) -> String {
        (**self).next_jti()
    }
}

impl<F: FnMut() -> String> JtiSource for F {
    fn next_jti(&mut self) -> String {
        self()
    }
}

/// The scope to ask for. The narrowest set the server offers that this app can work with.
pub fn scope_for(server: &AuthServer) -> String {
    if server
        .scopes_supported
        .iter()
        .any(|s| s == "transition:generic")
    {
        "atproto transition:generic".to_owned()
    } else {
        "atproto".to_owned()
    }
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
        .into_bytes()
}

pub(crate) fn is_nonce_error(res: &Response) -> bool {
    (res.status == 400 || res.status == 401)
        && (serde_json::from_slice::<serde_json::Value>(&res.body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_owned)))
            .as_deref()
            == Some("use_dpop_nonce")
            || res
                .header("www-authenticate")
                .is_some_and(|h| h.contains("use_dpop_nonce")))
        && res.header("dpop-nonce").is_some()
}

/// POST a form with a DPoP proof. A server that wants a nonce says so once; the request is
/// repeated with it. The newest nonce the server sent is left in `nonce`.
pub(crate) async fn dpop_form_post<T: Transport>(
    client: &Client<T>,
    key: &DpopKey,
    url: &str,
    pairs: &[(&str, &str)],
    nonce: &mut Option<String>,
    jtis: &mut impl JtiSource,
) -> Result<Response, AtprotoError> {
    for attempt in 0..2 {
        let proof = key.proof(&ProofParams {
            method: "POST",
            url,
            issued_at: client.transport().now_ms().div_euclid(1000),
            jti: &jtis.next_jti(),
            nonce: nonce.as_deref(),
            access_token: None,
        })?;
        let req = Request::post(url, form(pairs))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .header("DPoP", &proof)
            .limits(kokofeed_http::Limits::metadata());
        let res = client.execute(req).await?;
        if let Some(n) = res.header("dpop-nonce") {
            *nonce = Some(n.to_owned());
        }
        if attempt == 0 && is_nonce_error(&res) {
            continue;
        }
        return Ok(res);
    }
    Err(AtprotoError::BadResponse(
        "the server kept asking for a new nonce".to_owned(),
    ))
}

/// Start a login for a handle or DID. Returns the page to open in the browser and the state
/// to keep until the browser returns.
pub async fn begin_login<T: Transport>(
    client: &Client<T>,
    app: &OAuthClient,
    input: &str,
    key: &DpopKey,
    random: &LoginRandom,
    jtis: &mut impl JtiSource,
) -> Result<(String, PendingLogin), AtprotoError> {
    let identity = resolve_identity(client, input).await?;
    let server = discover_auth_server(client, &identity.pds).await?;
    let scope = scope_for(&server);
    let verifier = URL_SAFE_NO_PAD.encode(random.pkce_verifier);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(random.state);
    let login_hint = identity
        .handle
        .clone()
        .unwrap_or_else(|| identity.did.clone());

    let mut nonce = None;
    let res = dpop_form_post(
        client,
        key,
        &server.par_endpoint,
        &[
            ("client_id", &app.client_id),
            ("response_type", "code"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("redirect_uri", &app.redirect_uri),
            ("scope", &scope),
            ("login_hint", &login_hint),
        ],
        &mut nonce,
        jtis,
    )
    .await?;
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    #[derive(Deserialize)]
    struct Par {
        request_uri: String,
    }
    let par: Par = serde_json::from_slice(&res.body)
        .map_err(|e| AtprotoError::BadResponse(format!("PAR: {e}")))?;
    let mut url = Url::parse(&server.authorization_endpoint)
        .map_err(|_| AtprotoError::BadResponse("authorization endpoint".to_owned()))?;
    url.query_pairs_mut()
        .append_pair("client_id", &app.client_id)
        .append_pair("request_uri", &par.request_uri);
    Ok((
        url.into(),
        PendingLogin {
            did: identity.did,
            handle: identity.handle,
            pds: identity.pds,
            issuer: server.issuer,
            token_endpoint: server.token_endpoint,
            revocation_endpoint: server.revocation_endpoint,
            state,
            verifier,
            scope,
            auth_nonce: nonce,
        },
    ))
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    #[serde(default)]
    token_type: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    sub: String,
}

fn read_token(res: &Response) -> Result<TokenReply, AtprotoError> {
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    let reply: TokenReply = serde_json::from_slice(&res.body)
        .map_err(|e| AtprotoError::BadResponse(format!("token: {e}")))?;
    if !reply.token_type.eq_ignore_ascii_case("DPoP") {
        return Err(AtprotoError::UnsupportedServer(
            "the server issued a token that is not DPoP-bound".to_owned(),
        ));
    }
    if reply.access_token.is_empty() || reply.refresh_token.is_empty() {
        return Err(AtprotoError::BadResponse(
            "the token response had no access or refresh token".to_owned(),
        ));
    }
    if !reply.scope.split_whitespace().any(|s| s == "atproto") {
        return Err(AtprotoError::UnsupportedServer(
            "the granted scope does not include atproto".to_owned(),
        ));
    }
    Ok(reply)
}

/// Read the browser's return, check it, and trade the code for tokens.
pub async fn finish_login<T: Transport>(
    client: &Client<T>,
    app: &OAuthClient,
    pending: &PendingLogin,
    callback: &str,
    key: &DpopKey,
    jtis: &mut impl JtiSource,
) -> Result<Session, AtprotoError> {
    let url = Url::parse(callback)
        .map_err(|_| AtprotoError::BadResponse("the redirect was not a URL".to_owned()))?;
    let (mut code, mut state, mut iss, mut error) = (None, None, None, None);
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "iss" => iss = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(pending.state.as_str()) {
        return Err(AtprotoError::StateMismatch);
    }
    if iss.as_deref() != Some(pending.issuer.as_str()) {
        return Err(AtprotoError::IssuerMismatch);
    }
    if let Some(e) = error {
        return Err(AtprotoError::Denied(e));
    }
    let code = code
        .filter(|c| !c.is_empty())
        .ok_or_else(|| AtprotoError::BadResponse("the redirect had no code".to_owned()))?;

    let mut nonce = pending.auth_nonce.clone();
    let res = dpop_form_post(
        client,
        key,
        &pending.token_endpoint,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &pending.verifier),
            ("redirect_uri", &app.redirect_uri),
            ("client_id", &app.client_id),
        ],
        &mut nonce,
        jtis,
    )
    .await?;
    let reply = read_token(&res)?;
    if reply.sub != pending.did {
        return Err(AtprotoError::IdentityMismatch(
            "the token was issued for a different account".to_owned(),
        ));
    }
    Ok(Session {
        did: pending.did.clone(),
        handle: pending.handle.clone(),
        pds: pending.pds.clone(),
        issuer: pending.issuer.clone(),
        token_endpoint: pending.token_endpoint.clone(),
        revocation_endpoint: pending.revocation_endpoint.clone(),
        access_token: reply.access_token,
        refresh_token: reply.refresh_token,
        expires_at_ms: expiry(client, reply.expires_in),
        scope: reply.scope,
        auth_nonce: nonce,
        pds_nonce: None,
    })
}

fn expiry<T: Transport>(client: &Client<T>, expires_in: Option<i64>) -> i64 {
    let secs = expires_in.filter(|s| *s > 0).unwrap_or(300);
    client
        .transport()
        .now_ms()
        .saturating_add(secs.saturating_mul(1000))
}

/// Trade the refresh token for a new pair. Refresh tokens are single use: after this call the
/// old session is spent, so the caller must save the returned one before doing anything else,
/// and must never run two refreshes for one session at once.
pub async fn refresh_session<T: Transport>(
    client: &Client<T>,
    app: &OAuthClient,
    session: &Session,
    key: &DpopKey,
    jtis: &mut impl JtiSource,
) -> Result<Session, AtprotoError> {
    let mut nonce = session.auth_nonce.clone();
    let res = dpop_form_post(
        client,
        key,
        &session.token_endpoint,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &session.refresh_token),
            ("client_id", &app.client_id),
        ],
        &mut nonce,
        jtis,
    )
    .await?;
    if res.status == 400 || res.status == 401 {
        let rejected = serde_json::from_slice::<serde_json::Value>(&res.body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_owned)));
        if rejected.as_deref() == Some("invalid_grant") {
            return Err(AtprotoError::SessionEnded);
        }
    }
    let reply = read_token(&res)?;
    if reply.sub != session.did {
        return Err(AtprotoError::IdentityMismatch(
            "the refreshed token is for a different account".to_owned(),
        ));
    }
    Ok(Session {
        access_token: reply.access_token,
        refresh_token: reply.refresh_token,
        expires_at_ms: expiry(client, reply.expires_in),
        scope: reply.scope,
        auth_nonce: nonce,
        ..session.clone()
    })
}

/// Tell the server to forget the refresh token. A server without a revocation endpoint is
/// skipped; the caller still deletes its own copy.
pub async fn revoke_session<T: Transport>(
    client: &Client<T>,
    app: &OAuthClient,
    session: &Session,
    key: &DpopKey,
    jtis: &mut impl JtiSource,
) -> Result<(), AtprotoError> {
    let Some(endpoint) = session.revocation_endpoint.as_deref() else {
        return Ok(());
    };
    let mut nonce = session.auth_nonce.clone();
    let res = dpop_form_post(
        client,
        key,
        endpoint,
        &[
            ("token", &session.refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", &app.client_id),
        ],
        &mut nonce,
        jtis,
    )
    .await?;
    if res.is_success() {
        Ok(())
    } else {
        Err(http_error(res.status, &res.body))
    }
}
