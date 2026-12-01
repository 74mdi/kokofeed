//! Who an account is and where it lives: handle to DID, DID to document, document to the
//! server (PDS) that hosts the account.
//!
//! A handle is only believed when the DID document names it back. DNS TXT lookups are not
//! available through the transport, so a handle is resolved over HTTPS (`/.well-known/atproto-did`)
//! and, failing that, by asking the public Bluesky resolver. The document check makes that safe.

use kokofeed_http::{parse_public_https, Client, Limits, Request, Transport};
use serde::Deserialize;

use crate::error::{http_error, AtprotoError};

/// Where handles the host itself cannot answer for are looked up.
pub const PUBLIC_RESOLVER: &str = "https://public.api.bsky.app";
const PLC_DIRECTORY: &str = "https://plc.directory";

/// An account with its hosting server. `handle` is `None` when the DID document names a
/// handle that does not point back at the DID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub did: String,
    pub handle: Option<String>,
    /// The PDS origin, such as `https://puffball.us-east.host.bsky.network`.
    pub pds: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DidDocument {
    pub did: String,
    pub handle: Option<String>,
    pub pds: String,
}

/// Lowercase, ASCII, dot-separated labels of letters, digits and inner hyphens; at least two
/// labels; the last label does not start with a digit; at most 253 characters.
pub fn is_valid_handle(handle: &str) -> bool {
    if handle.is_empty() || handle.len() > 253 || !handle.is_ascii() {
        return false;
    }
    let labels: Vec<&str> = handle.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    labels.iter().all(label_ok)
        && labels
            .last()
            .and_then(|l| l.bytes().next())
            .is_some_and(|b| !b.is_ascii_digit())
}

/// `did:plc:` plus 24 base32 characters, or `did:web:` plus a hostname.
pub fn is_valid_did(did: &str) -> bool {
    if let Some(id) = did.strip_prefix("did:plc:") {
        return id.len() == 24 && id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7'));
    }
    if let Some(host) = did.strip_prefix("did:web:") {
        return is_valid_handle(host) || host == "localhost";
    }
    false
}

/// Turn what a person typed (`@Alice.bsky.social`, `at://alice.bsky.social`) into a handle.
pub fn normalize_handle(input: &str) -> Result<String, AtprotoError> {
    let trimmed = input.trim();
    let bare = trimmed
        .strip_prefix("at://")
        .or_else(|| trimmed.strip_prefix('@'))
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    if is_valid_handle(&bare) {
        Ok(bare)
    } else {
        Err(AtprotoError::InvalidHandle)
    }
}

fn metadata_get(url: &str) -> Request {
    Request::get(url)
        .header("Accept", "application/json")
        .limits(Limits::metadata())
}

/// Find the DID for a handle.
pub async fn resolve_handle<T: Transport>(
    client: &Client<T>,
    handle: &str,
) -> Result<String, AtprotoError> {
    if !is_valid_handle(handle) {
        return Err(AtprotoError::InvalidHandle);
    }
    if let Ok(url) = parse_public_https(&format!("https://{handle}/.well-known/atproto-did")) {
        let own = client.execute(metadata_get(url.as_str())).await;
        if let Ok(res) = own {
            if res.is_success() {
                let text = String::from_utf8_lossy(&res.body);
                let did = text.lines().next().unwrap_or_default().trim();
                if is_valid_did(did) {
                    return Ok(did.to_owned());
                }
            }
        }
    }
    let mut url = url::Url::parse(PUBLIC_RESOLVER)
        .map_err(|_| AtprotoError::BadResponse("resolver address".to_owned()))?;
    url.set_path("/xrpc/com.atproto.identity.resolveHandle");
    url.query_pairs_mut().append_pair("handle", handle);
    let res = client.execute(metadata_get(url.as_str())).await?;
    if res.status == 400 || res.status == 404 {
        return Err(AtprotoError::HandleNotFound);
    }
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    #[derive(Deserialize)]
    struct Wire {
        did: String,
    }
    let wire: Wire = serde_json::from_slice(&res.body)
        .map_err(|e| AtprotoError::BadResponse(format!("resolver: {e}")))?;
    if is_valid_did(&wire.did) {
        Ok(wire.did)
    } else {
        Err(AtprotoError::InvalidDid)
    }
}

/// Fetch and read the DID document.
pub async fn fetch_did_document<T: Transport>(
    client: &Client<T>,
    did: &str,
) -> Result<DidDocument, AtprotoError> {
    let url = if did.starts_with("did:plc:") && is_valid_did(did) {
        format!("{PLC_DIRECTORY}/{did}")
    } else if let Some(host) = did.strip_prefix("did:web:").filter(|_| is_valid_did(did)) {
        format!("https://{host}/.well-known/did.json")
    } else {
        return Err(AtprotoError::InvalidDid);
    };
    let checked = parse_public_https(&url)?;
    let res = client.execute(metadata_get(checked.as_str())).await?;
    if res.status == 404 {
        return Err(AtprotoError::HandleNotFound);
    }
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    parse_did_document(&res.body, did)
}

/// Read a DID document. It must be about `expected_did`.
pub fn parse_did_document(json: &[u8], expected_did: &str) -> Result<DidDocument, AtprotoError> {
    #[derive(Deserialize)]
    struct Service {
        #[serde(default)]
        id: String,
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(rename = "serviceEndpoint", default)]
        endpoint: serde_json::Value,
    }
    #[derive(Deserialize)]
    struct Wire {
        id: String,
        #[serde(rename = "alsoKnownAs", default)]
        also_known_as: Vec<String>,
        #[serde(default)]
        service: Vec<Service>,
    }
    let wire: Wire = serde_json::from_slice(json)
        .map_err(|e| AtprotoError::BadResponse(format!("DID document: {e}")))?;
    if wire.id != expected_did {
        return Err(AtprotoError::IdentityMismatch(
            "the document is for a different account".to_owned(),
        ));
    }
    let handle = wire
        .also_known_as
        .iter()
        .filter_map(|a| a.strip_prefix("at://"))
        .map(str::to_ascii_lowercase)
        .find(|h| is_valid_handle(h));
    let pds = wire
        .service
        .iter()
        .find(|s| {
            (s.id == "#atproto_pds" || s.id.ends_with("#atproto_pds"))
                && s.kind == "AtprotoPersonalDataServer"
        })
        .and_then(|s| s.endpoint.as_str())
        .ok_or(AtprotoError::NoPds)?;
    let url = parse_public_https(pds).map_err(|_| AtprotoError::NoPds)?;
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err(AtprotoError::NoPds);
    }
    Ok(DidDocument {
        did: wire.id,
        handle,
        pds: url.origin().ascii_serialization(),
    })
}

/// Work out who `input` is. `input` can be a handle (with or without `@`) or a DID. A handle
/// must be named back by the DID document or the lookup fails; for a DID, the document's
/// handle is kept only when it resolves back to the same DID.
pub async fn resolve_identity<T: Transport>(
    client: &Client<T>,
    input: &str,
) -> Result<Identity, AtprotoError> {
    let trimmed = input.trim();
    if trimmed.starts_with("did:") {
        let doc = fetch_did_document(client, trimmed).await?;
        let verified = match doc.handle.as_deref() {
            Some(h) => resolve_handle(client, h)
                .await
                .ok()
                .filter(|did| *did == doc.did)
                .map(|_| h.to_owned()),
            None => None,
        };
        return Ok(Identity {
            did: doc.did,
            handle: verified,
            pds: doc.pds,
        });
    }
    let handle = normalize_handle(trimmed)?;
    let did = resolve_handle(client, &handle).await?;
    let doc = fetch_did_document(client, &did).await?;
    if doc.handle.as_deref() != Some(handle.as_str()) {
        return Err(AtprotoError::IdentityMismatch(
            "the account record does not list this handle".to_owned(),
        ));
    }
    Ok(Identity {
        did,
        handle: Some(handle),
        pds: doc.pds,
    })
}
