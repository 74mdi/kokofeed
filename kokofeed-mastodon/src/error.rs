use kokofeed_http::NetError;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum MastodonError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("that server does not look like a Mastodon-compatible instance")]
    NotMastodon,
    #[error("the server said no ({status}): {message}")]
    Http { status: u16, message: String },
    #[error("the server no longer accepts this sign-in, so sign in again")]
    SessionEnded,
    #[error("not available on Mastodon: {0}")]
    Unsupported(&'static str),
    #[error("a push message could not be read: {0}")]
    BadPush(String),
    #[error("the sign-in answer did not match this request, so it was ignored")]
    StateMismatch,
    #[error("sign-in was declined: {0}")]
    Denied(String),
    #[error("the server sent something this app could not read: {0}")]
    BadResponse(String),
}

/// Mastodon explains most failures as `{"error": "..."}`. Use that text when it is there.
pub(crate) fn http_error(status: u16, body: &[u8]) -> MastodonError {
    let message = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .filter(|m| !m.is_empty() && m.len() <= 300)
        .unwrap_or_else(|| "no reason given".to_owned());
    MastodonError::Http { status, message }
}
