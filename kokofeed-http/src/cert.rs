//! Which kind of certificate refusal a platform reported, read from the platform's own words.
//!
//! A pin may only answer one of these: the server is not signed by anyone this device trusts. It
//! must never answer expiry, a name that does not match, revocation or a signature that does not
//! check out, because those are the failures where a saved certificate would turn an attack into a
//! quiet accept.
//!
//! The classifier keys on the leaf token the TLS library names (`UnknownIssuer`, `Expired`,
//! `NotValidForName`, `Revoked`, `BadSignature`), never on the wrapper around it. The wrapper is
//! another crate's words and a dependency bump can reword it without a change here, so anything the
//! token reader does not recognise is `Unnamed`, and the app refuses an unnamed refusal.

/// What kind of refusal the platform reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalClass {
    /// The chain did not reach an anchor this device trusts. The only class a saved certificate
    /// may answer.
    UntrustedIssuer,
    Expired,
    NotYetValid,
    NameMismatch,
    Revoked,
    Unreadable,
    /// A refusal whose kind could not be named. Refused, and said so.
    Unnamed,
}

/// The tokens, longest and most specific first, because `NotValidForName` and `NotValidYet` share a
/// prefix and a shorter one would win by accident.
const TOKENS: &[(&str, RefusalClass)] = &[
    ("notvalidforname", RefusalClass::NameMismatch),
    ("notvalidyet", RefusalClass::NotYetValid),
    ("unknownissuer", RefusalClass::UntrustedIssuer),
    ("badsignature", RefusalClass::Unreadable),
    ("badencoding", RefusalClass::Unreadable),
    ("revoked", RefusalClass::Revoked),
    ("expired", RefusalClass::Expired),
];

/// The class of a refusal, from the text the platform produced.
pub fn classify(text: &str) -> RefusalClass {
    let lower = text.to_ascii_lowercase();
    for (token, class) in TOKENS {
        if lower.contains(token) {
            return *class;
        }
    }
    RefusalClass::Unnamed
}

impl RefusalClass {
    /// Whether a saved certificate may answer this refusal. One class, deliberately.
    pub fn may_be_answered_by_a_saved_certificate(self) -> bool {
        matches!(self, RefusalClass::UntrustedIssuer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's own redacted log line, verbatim, from the walk on 31 December 2026 at 20:23Z: the
    /// fixture CA removed from the device and Refresh pressed on the released debug build. Kept
    /// exactly as it arrived, because a dependency that renames the class should fail a test here
    /// rather than a person's screen.
    const OBSERVED_UNKNOWN_ISSUER: &str = "reason=That server's certificate was refused: error \
        sending request: client error (Connect): invalid peer certificate: UnknownIssuer";

    #[test]
    fn the_line_the_platform_printed_is_an_untrusted_issuer() {
        assert_eq!(
            classify(OBSERVED_UNKNOWN_ISSUER),
            RefusalClass::UntrustedIssuer
        );
        assert!(classify(OBSERVED_UNKNOWN_ISSUER).may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn a_reworded_wrapper_around_the_same_token_is_the_same_class() {
        let reworded = "invalid peer certificate: UnknownIssuer";
        assert_eq!(classify(reworded), RefusalClass::UntrustedIssuer);
        let other = "tls handshake failed: certificate error: UnknownIssuer (os error 1)";
        assert_eq!(classify(other), RefusalClass::UntrustedIssuer);
    }

    #[test]
    fn expiry_is_its_own_class_and_nothing_may_answer_it() {
        let class = classify("invalid peer certificate: Expired");
        assert_eq!(class, RefusalClass::Expired);
        assert!(!class.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn a_name_that_does_not_match_is_not_read_as_a_date() {
        assert_eq!(
            classify("invalid peer certificate: NotValidForName"),
            RefusalClass::NameMismatch
        );
        assert_eq!(
            classify("invalid peer certificate: NotValidYet"),
            RefusalClass::NotYetValid
        );
    }

    #[test]
    fn revocation_and_a_bad_signature_are_refused_and_named() {
        assert_eq!(
            classify("invalid peer certificate: Revoked"),
            RefusalClass::Revoked
        );
        assert_eq!(
            classify("invalid peer certificate: BadSignature"),
            RefusalClass::Unreadable
        );
        assert!(!RefusalClass::Revoked.may_be_answered_by_a_saved_certificate());
        assert!(!RefusalClass::Unreadable.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn words_that_name_no_class_are_unnamed_and_refused() {
        let class = classify("certificate problem: the far end hung up");
        assert_eq!(class, RefusalClass::Unnamed);
        assert!(!class.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn only_the_untrusted_issuer_class_may_be_answered() {
        let answerable: Vec<RefusalClass> = [
            RefusalClass::UntrustedIssuer,
            RefusalClass::Expired,
            RefusalClass::NotYetValid,
            RefusalClass::NameMismatch,
            RefusalClass::Revoked,
            RefusalClass::Unreadable,
            RefusalClass::Unnamed,
        ]
        .into_iter()
        .filter(|class| class.may_be_answered_by_a_saved_certificate())
        .collect();
        assert_eq!(answerable, vec![RefusalClass::UntrustedIssuer]);
    }
}
