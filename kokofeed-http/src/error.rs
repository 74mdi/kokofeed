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
    /// The connection closed before this request was written, so the server never saw it. Any
    /// method can be tried again after this one.
    #[error("The connection closed before the request was sent: {0}")]
    NotSent(String),
    /// The device refused the server's certificate. This is not the network: the chain was read
    /// and rejected, so a person who runs the server has something to look at, and one who does
    /// not has nothing to retry.
    #[error("That server's certificate was refused: {0}")]
    Certificate(String),
    /// The name did not resolve, so there was nothing to connect to.
    #[error("That address does not exist: {0}")]
    NoSuchAddress(String),
    /// The server answered the connection attempt by refusing it.
    #[error("That server refused the connection: {0}")]
    Refused(String),
    #[error("The server took too long to answer")]
    Timeout,
    #[error("The server's answer was larger than the {limit} byte limit")]
    TooLarge { limit: usize },
    #[error("The server redirected and redirects are not allowed here")]
    Redirected,
    #[error("The server is rate limiting this app, try again in {retry_after_secs} seconds")]
    RateLimited { retry_after_secs: u64 },
}

/// The advice a person can act on, paired with the words the error prints for that cause.
///
/// The key is the first sentence of the variant's own display text. `advice_for` is looked up from
/// that sentence, so an error that arrives wrapped in another crate's type still finds its advice,
/// and the test at the bottom fails the build if a reworded error leaves a key behind.
pub const ADVICE: &[(&str, &str)] = &[
    (
        "That address does not exist",
        "That address does not exist. Check the server name and try again.",
    ),
    (
        "That server refused the connection",
        "That server refused the connection. It may be down, or the port may be wrong.",
    ),
    (
        "The connection closed before the request was sent",
        "That connection closed before the request was sent, so nothing happened. Try again.",
    ),
    (
        "That server's certificate was refused",
        "That server's certificate was refused. If you run that server yourself, check its certificate; otherwise there is nothing to retry.",
    ),
];

/// The advice for a failure whose first sentence reads `cause`, when there is any.
pub fn advice_for(cause: &str) -> Option<&'static str> {
    ADVICE
        .iter()
        .find(|(key, _)| *key == cause)
        .map(|(_, advice)| *advice)
}

impl NetError {
    /// The sentence this failure should say to a person, when it has advice worth giving.
    pub fn advice(&self) -> Option<&'static str> {
        let text = self.to_string();
        let cause = text.split(": ").next().unwrap_or(&text).to_owned();
        advice_for(&cause)
    }
}

#[cfg(test)]
mod advice_tests {
    use super::*;

    #[test]
    fn each_cause_that_has_advice_prints_the_words_the_advice_is_keyed_to() {
        let cases = [
            (
                NetError::NoSuchAddress("dns error: Name or service not known".to_owned()),
                "That address does not exist",
            ),
            (
                NetError::Refused("Connection refused".to_owned()),
                "That server refused the connection",
            ),
            (
                NetError::NotSent("broken pipe".to_owned()),
                "The connection closed before the request was sent",
            ),
            (
                NetError::Certificate("invalid peer certificate: Revoked".to_owned()),
                "That server's certificate was refused",
            ),
        ];
        for (error, cause) in cases {
            let text = error.to_string();
            assert!(text.starts_with(cause), "{text} does not open with {cause}");
            let advice = advice_for(cause).unwrap_or_else(|| panic!("{cause} has no advice"));
            let tail = &cause[cause.len().saturating_sub(24)..];
            assert!(
                advice.contains(tail),
                "advice for {cause} says something else: {advice}"
            );
            assert_eq!(error.advice(), Some(advice));
        }
    }

    #[test]
    fn a_failure_with_nothing_to_advise_has_no_advice() {
        assert_eq!(NetError::Timeout.advice(), None);
        assert_eq!(NetError::InvalidUrl.advice(), None);
    }
}
