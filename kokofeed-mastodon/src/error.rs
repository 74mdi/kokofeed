use kokofeed_http::NetError;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum MastodonError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("That server does not look like a Mastodon-compatible instance")]
    NotMastodon,
    #[error("{}", MastodonError::http_line(*status, message))]
    Http { status: u16, message: String },
    #[error("The server no longer accepts this sign-in, so sign in again")]
    SessionEnded,
    #[error("Not available on Mastodon: {0}")]
    Unsupported(&'static str),
    #[error("A push message could not be read: {0}")]
    BadPush(String),
    #[error("The sign-in answer did not match this request, so it was ignored")]
    StateMismatch,
    #[error("Sign-in was declined: {0}")]
    Denied(String),
    #[error("The server sent something this app could not read: {0}")]
    BadResponse(String),
}

impl MastodonError {
    /// What a person reads first, then the status and the server's own words for the log.
    ///
    /// The sentence is the part before the first colon, which is what every client shows on
    /// screen; everything after it stays in the log.
    fn http_line(status: u16, message: &str) -> String {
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
        format!("{sentence}: {status} {message}")
    }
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
