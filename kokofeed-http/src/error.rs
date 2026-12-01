use thiserror::Error;

/// Why a request did not produce a response. HTTP error statuses are not errors here:
/// the protocol crates read them because each network reports problems its own way.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum NetError {
    #[error("that address is not a valid web address")]
    InvalidUrl,
    #[error("that server address is not allowed (it points at a private or local network)")]
    BlockedAddress,
    #[error("could not reach the server: {0}")]
    Unreachable(String),
    #[error("the server took too long to answer")]
    Timeout,
    #[error("the server's answer was larger than the {limit} byte limit")]
    TooLarge { limit: usize },
    #[error("the server redirected and redirects are not allowed here")]
    Redirected,
    #[error("the server is rate limiting this app, try again in {retry_after_secs} seconds")]
    RateLimited { retry_after_secs: u64 },
}
