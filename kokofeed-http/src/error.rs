use thiserror::Error;

/// Why a request did not produce a response. HTTP error statuses are not errors here:
/// the protocol crates read them because each network reports problems its own way.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum NetError {
    #[error("That address is not a valid web address")]
    InvalidUrl,
    #[error("That server address is not allowed (it points at a private or local network)")]
    BlockedAddress,
    #[error("Could not reach the server: {0}")]
    Unreachable(String),
    #[error("The server took too long to answer")]
    Timeout,
    #[error("The server's answer was larger than the {limit} byte limit")]
    TooLarge { limit: usize },
    #[error("The server redirected and redirects are not allowed here")]
    Redirected,
    #[error("The server is rate limiting this app, try again in {retry_after_secs} seconds")]
    RateLimited { retry_after_secs: u64 },
}
