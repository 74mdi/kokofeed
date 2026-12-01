use kokofeed_http::NetError;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum AtprotoError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("that is not a valid Bluesky handle")]
    InvalidHandle,
    #[error("that is not a valid account identifier (DID)")]
    InvalidDid,
    #[error("no account was found for that handle")]
    HandleNotFound,
    #[error("the account record does not match the handle: {0}")]
    IdentityMismatch(String),
    #[error("the account does not name a server that hosts it")]
    NoPds,
    #[error("the server sent something this app could not read: {0}")]
    BadResponse(String),
    #[error("this server cannot be used safely with this app: {0}")]
    UnsupportedServer(String),
    #[error("the sign-in answer did not match this request, so it was ignored")]
    StateMismatch,
    #[error("the sign-in answer came from a different server than expected")]
    IssuerMismatch,
    #[error("sign-in was declined: {0}")]
    Denied(String),
    #[error("the server no longer accepts this sign-in, so sign in again")]
    SessionEnded,
    #[error("the new sign-in could not be saved: {0}")]
    Persist(String),
    #[error("this post cannot be sent: {0}")]
    InvalidPost(String),
    #[error("the server said no ({status} {error}): {message}")]
    Http {
        status: u16,
        error: String,
        message: String,
    },
}

/// The XRPC error shape: `{"error": "Name", "message": "text"}`.
pub(crate) fn http_error(status: u16, body: &[u8]) -> AtprotoError {
    let value = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
    let field = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 300)
            .map(str::to_owned)
    };
    AtprotoError::Http {
        status,
        error: field("error").unwrap_or_else(|| "Unknown".to_owned()),
        message: field("message").unwrap_or_else(|| "no reason given".to_owned()),
    }
}
