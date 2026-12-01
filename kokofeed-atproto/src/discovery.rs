//! Finding the authorization server for an account and checking that it meets what the
//! AT Protocol OAuth profile requires before the app sends it anything.

use kokofeed_http::{parse_public_https, Client, Limits, Request, Transport};
use serde::Deserialize;

use crate::error::{http_error, AtprotoError};

/// An authorization server that passed the profile checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthServer {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub par_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub scopes_supported: Vec<String>,
}

fn get(url: &str) -> Request {
    Request::get(url)
        .header("Accept", "application/json")
        .limits(Limits::metadata())
}

/// Ask a PDS which authorization server guards it, then read and check that server.
pub async fn discover_auth_server<T: Transport>(
    client: &Client<T>,
    pds: &str,
) -> Result<AuthServer, AtprotoError> {
    let pds_url = parse_public_https(pds)?;
    let origin = pds_url.origin().ascii_serialization();
    let res = client
        .execute(get(&format!(
            "{origin}/.well-known/oauth-protected-resource"
        )))
        .await?;
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    let issuer = parse_protected_resource(&res.body, &origin)?;
    let issuer_url = parse_public_https(&issuer)?;
    let as_origin = issuer_url.origin().ascii_serialization();
    let res = client
        .execute(get(&format!(
            "{as_origin}/.well-known/oauth-authorization-server"
        )))
        .await?;
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    parse_auth_server(&res.body, &as_origin)
}

/// The one authorization server a protected-resource document names.
pub fn parse_protected_resource(json: &[u8], pds_origin: &str) -> Result<String, AtprotoError> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(default)]
        resource: String,
        #[serde(default)]
        authorization_servers: Vec<String>,
    }
    let wire: Wire = serde_json::from_slice(json)
        .map_err(|e| AtprotoError::BadResponse(format!("protected resource: {e}")))?;
    if wire.resource.trim_end_matches('/') != pds_origin {
        return Err(AtprotoError::UnsupportedServer(
            "the resource document is for a different server".to_owned(),
        ));
    }
    match wire.authorization_servers.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(AtprotoError::UnsupportedServer(
            "the server must name exactly one authorization server".to_owned(),
        )),
    }
}

/// Read authorization server metadata fetched from `origin` and check the profile.
pub fn parse_auth_server(json: &[u8], origin: &str) -> Result<AuthServer, AtprotoError> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(default)]
        issuer: String,
        #[serde(default)]
        authorization_endpoint: String,
        #[serde(default)]
        token_endpoint: String,
        #[serde(default)]
        pushed_authorization_request_endpoint: String,
        #[serde(default)]
        revocation_endpoint: Option<String>,
        #[serde(default)]
        require_pushed_authorization_requests: bool,
        #[serde(default)]
        authorization_response_iss_parameter_supported: bool,
        #[serde(default)]
        client_id_metadata_document_supported: bool,
        #[serde(default)]
        response_types_supported: Vec<String>,
        #[serde(default)]
        grant_types_supported: Vec<String>,
        #[serde(default)]
        code_challenge_methods_supported: Vec<String>,
        #[serde(default)]
        token_endpoint_auth_methods_supported: Vec<String>,
        #[serde(default)]
        dpop_signing_alg_values_supported: Vec<String>,
        #[serde(default)]
        scopes_supported: Vec<String>,
    }
    let w: Wire = serde_json::from_slice(json)
        .map_err(|e| AtprotoError::BadResponse(format!("authorization server: {e}")))?;
    let unsupported = |why: &str| Err(AtprotoError::UnsupportedServer(why.to_owned()));
    let has = |list: &[String], v: &str| list.iter().any(|x| x == v);
    if w.issuer != origin {
        return unsupported("the issuer does not match the server address");
    }
    if !has(&w.response_types_supported, "code") {
        return unsupported("no authorization code flow");
    }
    if !has(&w.grant_types_supported, "authorization_code")
        || !has(&w.grant_types_supported, "refresh_token")
    {
        return unsupported("it must support authorization_code and refresh_token grants");
    }
    if !has(&w.code_challenge_methods_supported, "S256") {
        return unsupported("no PKCE S256");
    }
    if !has(&w.token_endpoint_auth_methods_supported, "none") {
        return unsupported("no public client authentication");
    }
    if !has(&w.dpop_signing_alg_values_supported, "ES256") {
        return unsupported("no ES256 DPoP");
    }
    if !has(&w.scopes_supported, "atproto") {
        return unsupported("the atproto scope is not offered");
    }
    if !w.authorization_response_iss_parameter_supported {
        return unsupported("it does not return the issuer in the redirect");
    }
    if !w.require_pushed_authorization_requests
        || w.pushed_authorization_request_endpoint.is_empty()
    {
        return unsupported("pushed authorization requests are required");
    }
    if !w.client_id_metadata_document_supported {
        return unsupported("it does not read client metadata documents");
    }
    let checked =
        |url: &str| -> Result<String, AtprotoError> { Ok(parse_public_https(url)?.into()) };
    Ok(AuthServer {
        issuer: w.issuer,
        authorization_endpoint: checked(&w.authorization_endpoint)?,
        token_endpoint: checked(&w.token_endpoint)?,
        par_endpoint: checked(&w.pushed_authorization_request_endpoint)?,
        revocation_endpoint: match w.revocation_endpoint.as_deref() {
            Some(u) if !u.is_empty() => Some(checked(u)?),
            _ => None,
        },
        scopes_supported: w.scopes_supported,
    })
}
