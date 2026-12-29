use kokofeed_http::NetError;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum AtprotoError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("That is not a valid Bluesky handle")]
    InvalidHandle,
    #[error("That is not a valid account identifier (DID)")]
    InvalidDid,
    #[error("No account was found for that handle")]
    HandleNotFound,
    #[error("The account record does not match the handle: {0}")]
    IdentityMismatch(String),
    #[error("The account does not name a server that hosts it")]
    NoPds,
    #[error("The server sent something this app could not read: {0}")]
    BadResponse(String),
    #[error("This server cannot be used safely with this app: {0}")]
    UnsupportedServer(String),
    #[error("The sign-in answer did not match this request, so it was ignored")]
    StateMismatch,
    #[error("The sign-in answer came from a different server than expected")]
    IssuerMismatch,
    #[error("Sign-in was declined: {0}")]
    Denied(String),
    #[error("The server no longer accepts this sign-in, so sign in again")]
    SessionEnded,
    #[error("The new sign-in could not be saved: {0}")]
    Persist(String),
    #[error("This post cannot be sent: {0}")]
    InvalidPost(String),
    #[error("{}", AtprotoError::http_line(*status, error, message))]
    Http {
        status: u16,
        error: String,
        message: String,
    },
}

impl AtprotoError {
    /// What a person reads first, then the status and the server's own words for the log.
    fn http_line(status: u16, error: &str, message: &str) -> String {
        let sentence = match status {
            401 | 403 => {
                "that server would not let this app in, so check the sign-in details and try again"
            }
            404 => "that server has nothing at that address, so check the address",
            422 => "that server would not accept this, so check what was sent",
            429 => "that server is asking this app to slow down, so try again in a moment",
            500..=599 => "that server is having trouble, so try again in a moment",
            _ => "that server refused this request",
        };
        format!("{sentence}: {status} {error} {message}")
    }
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
