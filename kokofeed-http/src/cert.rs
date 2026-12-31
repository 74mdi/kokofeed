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
//!
//! One line can carry more than one class: an expired intermediate under an unknown root says both.
//! That is not a tie to break but a chain with two problems, so it is `Ambiguous` and refused. The
//! answer to ambiguity is the same as the answer to silence.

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
    /// More than one class was named, so the chain has more than one problem. Refused.
    Ambiguous,
    /// A refusal whose kind could not be named. Refused, and said so.
    Unnamed,
}

/// One refusal: the class, every other class the same line named, and the platform's own words.
///
/// The words travel with the class because the screen shows them under the headline. One parse,
/// one value, so the sentence and the reason can never come from different readings of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub class: RefusalClass,
    /// Every class the line named, in the order the tokens appear. Empty for `Unnamed`.
    pub also: Vec<RefusalClass>,
    pub words: String,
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

/// The refusal a line describes, with the line kept beside it.
pub fn classify(text: &str) -> Refusal {
    let lower = text.to_ascii_lowercase();
    let mut found: Vec<RefusalClass> = Vec::new();
    let mut rest = lower.as_str();
    let mut consumed = 0;
    while consumed < lower.len() {
        let mut earliest: Option<(usize, RefusalClass, usize)> = None;
        for (token, class) in TOKENS {
            if let Some(at) = rest.find(token) {
                let better = match earliest {
                    None => true,
                    Some((best, _, best_len)) => {
                        at < best || (at == best && token.len() > best_len)
                    }
                };
                if better {
                    earliest = Some((at, *class, token.len()));
                }
            }
        }
        let Some((at, class, len)) = earliest else {
            break;
        };
        if !found.contains(&class) {
            found.push(class);
        }
        consumed += at + len;
        rest = lower.get(consumed..).unwrap_or("");
    }
    let (class, also) = match found.as_slice() {
        [] => (RefusalClass::Unnamed, Vec::new()),
        [single] => (*single, Vec::new()),
        _ => (RefusalClass::Ambiguous, found),
    };
    Refusal {
        class,
        also,
        words: text.to_owned(),
    }
}

impl Refusal {
    /// Whether a saved certificate may answer this refusal. One class, alone, deliberately.
    pub fn may_be_answered_by_a_saved_certificate(&self) -> bool {
        self.class == RefusalClass::UntrustedIssuer && self.also.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's own redacted log line, verbatim, from the walk on 31 December 2026 at 20:23Z: the
    /// fixture CA removed from the device and Refresh pressed on the debug build. Kept exactly as
    /// it arrived, because a dependency that renames the class should fail a test here rather than
    /// a person's screen.
    const OBSERVED_UNKNOWN_ISSUER: &str = "reason=That server's certificate was refused: error \
        sending request: client error (Connect): invalid peer certificate: UnknownIssuer";

    /// The app's own redacted log line, verbatim, from the walk on 31 December 2026 at 20:40Z: the
    /// fixture's leaf replaced with one issued for 1 to 2 December 2026, so the server answered
    /// with an expired certificate. Kept exactly as it arrived, for the same reason as the line
    /// above: rustls's word for expiry is evidence here only because the app printed it.
    const OBSERVED_EXPIRED: &str = "reason=That server's certificate was refused: error sending \
        request: client error (Connect): invalid peer certificate: Expired";

    #[test]
    fn the_line_the_platform_printed_is_an_untrusted_issuer() {
        let refusal = classify(OBSERVED_UNKNOWN_ISSUER);
        assert_eq!(refusal.class, RefusalClass::UntrustedIssuer);
        assert!(refusal.also.is_empty());
        assert!(refusal.may_be_answered_by_a_saved_certificate());
        assert_eq!(refusal.words, OBSERVED_UNKNOWN_ISSUER);
    }

    #[test]
    fn the_line_the_platform_printed_for_an_expired_leaf_is_expiry() {
        let refusal = classify(OBSERVED_EXPIRED);
        assert_eq!(refusal.class, RefusalClass::Expired);
        assert!(refusal.also.is_empty());
        assert!(!refusal.may_be_answered_by_a_saved_certificate());
        assert_eq!(refusal.words, OBSERVED_EXPIRED);
    }

    #[test]
    fn a_reworded_wrapper_around_the_same_token_is_the_same_class() {
        assert_eq!(
            classify("invalid peer certificate: UnknownIssuer").class,
            RefusalClass::UntrustedIssuer
        );
        assert_eq!(
            classify("tls handshake failed: certificate error: UnknownIssuer (os error 1)").class,
            RefusalClass::UntrustedIssuer
        );
    }

    #[test]
    fn expiry_is_its_own_class_and_nothing_may_answer_it() {
        let refusal = classify("invalid peer certificate: Expired");
        assert_eq!(refusal.class, RefusalClass::Expired);
        assert!(!refusal.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn a_name_that_does_not_match_is_not_read_as_a_date() {
        assert_eq!(
            classify("invalid peer certificate: NotValidForName").class,
            RefusalClass::NameMismatch
        );
        assert_eq!(
            classify("invalid peer certificate: NotValidYet").class,
            RefusalClass::NotYetValid
        );
    }

    #[test]
    fn revocation_and_a_bad_signature_are_refused_and_named() {
        assert_eq!(
            classify("invalid peer certificate: Revoked").class,
            RefusalClass::Revoked
        );
        assert_eq!(
            classify("invalid peer certificate: BadSignature").class,
            RefusalClass::Unreadable
        );
    }

    #[test]
    fn words_that_name_no_class_are_unnamed_and_refused() {
        let refusal = classify("certificate problem: the far end hung up");
        assert_eq!(refusal.class, RefusalClass::Unnamed);
        assert!(refusal.also.is_empty());
        assert!(!refusal.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn a_chain_with_two_problems_is_ambiguous_and_refused() {
        // An expired intermediate under an unknown root: both classes in one line, and neither
        // may be answered, because a saved certificate for the leaf says nothing about either.
        let refusal = classify("invalid peer certificate: Expired: UnknownIssuer");
        assert_eq!(refusal.class, RefusalClass::Ambiguous);
        assert_eq!(
            refusal.also,
            vec![RefusalClass::Expired, RefusalClass::UntrustedIssuer]
        );
        assert!(!refusal.may_be_answered_by_a_saved_certificate());
    }

    #[test]
    fn the_same_class_named_twice_is_still_one_problem() {
        let refusal = classify("UnknownIssuer: invalid peer certificate: UnknownIssuer");
        assert_eq!(refusal.class, RefusalClass::UntrustedIssuer);
        assert!(refusal.also.is_empty());
    }

    #[test]
    fn only_the_untrusted_issuer_class_alone_may_be_answered() {
        let cases = [
            "invalid peer certificate: UnknownIssuer",
            "invalid peer certificate: Expired",
            "invalid peer certificate: NotValidYet",
            "invalid peer certificate: NotValidForName",
            "invalid peer certificate: Revoked",
            "invalid peer certificate: BadSignature",
            "invalid peer certificate: Expired: UnknownIssuer",
            "nothing to see here",
        ];
        let answerable: Vec<&str> = cases
            .into_iter()
            .filter(|line| classify(line).may_be_answered_by_a_saved_certificate())
            .collect();
        assert_eq!(answerable, vec!["invalid peer certificate: UnknownIssuer"]);
    }
}
