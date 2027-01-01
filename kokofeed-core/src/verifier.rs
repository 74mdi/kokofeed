//! The certificate verifier that stands between the app and a stranger's certificate.
//!
//! The ordinary answer is the platform's: whatever it accepts, this accepts, and whatever it refuses
//! this refuses. A pin is the one addition, and it answers one question only: a server this device
//! does not trust is presenting the certificate the person accepted for it. Expiry, a name that does
//! not match, revocation and a bad signature are refused whether or not a pin exists, because those
//! are the failures a saved certificate would turn into a quiet accept.
//!
//! Two exits, and nothing else returns accepted: the platform verifier's own success, or a pin that
//! matched a leaf which also passed its own name and date checks.

use std::sync::{Arc, Mutex};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};

use crate::trust::{decide, Decision, Presented, TrustedCert, Validity};

use kokofeed_http::cert::{classify, Refusal};

/// What the connection should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judgement {
    /// The platform accepted it, so this accepts it and asks nothing further.
    PlatformAccepted,
    /// The platform refused it and a stored certificate answered for exactly this leaf.
    Pinned,
    /// Refused, with the platform's own words and the class it named.
    Refused(Refusal),
}

/// Everything the decision needs, as values, so it can be tested without a network or a socket.
pub struct Question<'a> {
    /// The platform verifier's refusal text, or None when it accepted the certificate.
    pub platform_refusal: Option<&'a str>,
    pub presented: &'a Presented,
    pub validity: Validity,
    pub now: i64,
    /// Whether the leaf's subject name matches the host it was presented for, checked on the leaf
    /// alone because a failed path build says nothing about the name.
    pub name_matches: bool,
    pub stored: Option<&'a TrustedCert>,
}

/// The one decision. Every refusal path here is a refusal; only two things accept.
pub fn judge(question: &Question<'_>) -> Judgement {
    let Some(text) = question.platform_refusal else {
        return Judgement::PlatformAccepted;
    };
    let refusal = classify(text);
    if !refusal.may_be_answered_by_a_saved_certificate() {
        return Judgement::Refused(refusal);
    }
    // The platform stopped at the issuer, so nothing has checked the leaf's own name or dates yet.
    if !question.name_matches {
        return Judgement::Refused(refusal);
    }
    if !question.validity.contains(question.now) {
        return Judgement::Refused(refusal);
    }
    match decide(question.stored, question.presented) {
        Decision::Accept => Judgement::Pinned,
        // PlatformDecides means there is no entry for this host and port, which is a refusal: the
        // platform has already refused and nothing here answers for the leaf.
        Decision::PlatformDecides | Decision::Changed { .. } | Decision::Unreadable { .. } => {
            Judgement::Refused(refusal)
        }
    }
}

/// The platform verifier, behind a seam so the wrapper's own behaviour can be tested without one.
pub trait InnerVerify: Send + Sync {
    /// Ok when the platform accepted the certificate, Err with its own words when it refused.
    fn verify(&self, leaf: &[u8], host: &str) -> Result<(), String>;
}

/// Whether the leaf's name matches the host, checked on the leaf alone.
pub trait NameCheck: Send + Sync {
    fn matches(&self, leaf: &[u8], host: &str) -> bool;
}

/// The wrapper the connection actually goes through.
///
/// Its whole behaviour is one sentence: ask the platform, and only when the platform refused ask the
/// pin. Everything it answers with comes from `judge`, so the only way this accepts a certificate is
/// the platform accepting it or a pin that passed the leaf's own checks.
pub struct PinnedVerifier<I: InnerVerify, N: NameCheck> {
    inner: I,
    names: N,
    trust: std::sync::Mutex<crate::TrustFile>,
    now: i64,
    /// The certificate the last refusal was about, so a screen can show it.
    last_presented: std::sync::Mutex<Option<Presented>>,
    /// How many times a stored entry was consulted. A test asserts this stays at zero when the
    /// platform accepted, because a pin that is read on a good connection is a pin that can only do
    /// harm.
    lookups: std::sync::atomic::AtomicUsize,
}

impl<I: InnerVerify, N: NameCheck> PinnedVerifier<I, N> {
    pub fn new(inner: I, names: N, trust: crate::TrustFile, now: i64) -> Self {
        PinnedVerifier {
            inner,
            names,
            trust: std::sync::Mutex::new(trust),
            now,
            last_presented: std::sync::Mutex::new(None),
            lookups: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    pub fn lookups(&self) -> usize {
        self.lookups.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn last_presented(&self) -> Option<Presented> {
        self.last_presented
            .lock()
            .ok()
            .and_then(|held| held.clone())
    }

    /// The whole decision for one connection.
    pub fn check(&self, leaf: &[u8], host: &str, port: u16) -> Judgement {
        let refusal = match self.inner.verify(leaf, host) {
            Ok(()) => return Judgement::PlatformAccepted,
            Err(text) => text,
        };
        let Ok(shown) = Presented::from_der(host, port, leaf) else {
            // A leaf this cannot read is a refusal, and the platform's words are kept.
            return Judgement::Refused(classify(&refusal));
        };
        if let Ok(mut held) = self.last_presented.lock() {
            *held = Some(shown.clone());
        }
        let validity = crate::validity_from_der(leaf).unwrap_or(Validity {
            not_before: 1,
            not_after: 0,
        });
        let name_matches = self.names.matches(leaf, host);
        // Only now, and only when the refusal may be answered at all, is the file read.
        let stored = if classify(&refusal).may_be_answered_by_a_saved_certificate() {
            self.lookups
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.trust
                .lock()
                .ok()
                .and_then(|file| file.entry(host, port).cloned())
        } else {
            None
        };
        judge(&Question {
            platform_refusal: Some(&refusal),
            presented: &shown,
            validity,
            now: self.now,
            name_matches,
            stored: stored.as_ref(),
        })
    }
}

/// The wrapper rustls calls. Its accepting exits are the inner verifier's own success and a pin that
/// passed `judge`, and nothing else.
///
/// The three methods that are not about the certificate go straight to the inner verifier. A chain
/// that checks out under a handshake whose signature nobody verified is a worse hole than the
/// refusal this feature exists to answer, so they are delegated rather than answered here.
pub struct RustlsPinned {
    inner: Arc<dyn ServerCertVerifier>,
    trust: Mutex<crate::TrustFile>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    last_presented: Mutex<Option<Presented>>,
}

impl RustlsPinned {
    pub fn new(
        inner: Arc<dyn ServerCertVerifier>,
        trust: crate::TrustFile,
        clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> RustlsPinned {
        RustlsPinned {
            inner,
            trust: Mutex::new(trust),
            clock,
            last_presented: Mutex::new(None),
        }
    }

    /// The certificate the last refusal was about, so a screen can show it.
    pub fn last_presented(&self) -> Option<Presented> {
        self.last_presented
            .lock()
            .ok()
            .and_then(|held| held.clone())
    }
}

impl std::fmt::Debug for RustlsPinned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RustlsPinned")
    }
}

fn host_of(server_name: &ServerName<'_>) -> String {
    server_name.to_str().into_owned()
}

fn leaf_matches_name(leaf: &[u8], host: &str) -> bool {
    use rustls_pki_types::{CertificateDer, ServerName};
    let der = CertificateDer::from(leaf.to_vec());
    let Ok(cert) = webpki::EndEntityCert::try_from(&der) else {
        return false;
    };
    let Ok(name) = ServerName::try_from(host.to_owned()) else {
        return false;
    };
    cert.verify_is_valid_for_subject_name(&name).is_ok()
}

impl ServerCertVerifier for RustlsPinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Ok(verified) = self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            return Ok(verified);
        }
        let refusal = match self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            Ok(verified) => return Ok(verified),
            Err(error) => format!("{error}"),
        };
        let host = host_of(server_name);
        let leaf = end_entity.as_ref();
        let Ok(shown) = Presented::from_der(&host, 0, leaf) else {
            return Err(Error::InvalidCertificate(
                rustls::CertificateError::BadEncoding,
            ));
        };
        if let Ok(mut held) = self.last_presented.lock() {
            *held = Some(shown.clone());
        }
        let validity = crate::validity_from_der(leaf).unwrap_or(Validity {
            not_before: 1,
            not_after: 0,
        });
        // The trait carries no port, so the match is host and print: an entry says this certificate
        // belongs to this host, and the port is how it got there rather than part of what it says.
        let stored = self.trust.lock().ok().and_then(|file| {
            file.matching_entry_for_host(&host, &shown.fingerprint)
                .cloned()
        });
        match judge(&Question {
            platform_refusal: Some(&refusal),
            presented: &shown,
            validity,
            now: self.clock.as_ref()(),
            name_matches: leaf_matches_name(leaf, &host),
            stored: stored.as_ref(),
        }) {
            Judgement::Pinned => Ok(ServerCertVerified::assertion()),
            Judgement::PlatformAccepted => Err(Error::InvalidCertificate(
                rustls::CertificateError::Other(rustls::OtherError(Arc::new(Unreachable))),
            )),
            Judgement::Refused(_) => Err(Error::InvalidCertificate(
                rustls::CertificateError::Other(rustls::OtherError(Arc::new(RefusedByPolicy))),
            )),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[derive(Debug)]
struct RefusedByPolicy;

impl std::fmt::Display for RefusedByPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the certificate was refused")
    }
}

impl std::error::Error for RefusedByPolicy {}

#[derive(Debug)]
struct Unreachable;

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the certificate was refused")
    }
}

impl std::error::Error for Unreachable {}

/// The crypto provider, built once. rustls panics when a config's provider differs from the one its
/// verifier was built with, and that panic arrives on a connection rather than at compile time, so
/// there is one provider here and everything downstream is handed the same value.
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Why a TLS config could not be built.
#[derive(Debug)]
pub struct ConfigError {
    pub reason: String,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "could not set up certificate checking: {}", self.reason)
    }
}

impl std::error::Error for ConfigError {}

/// A TLS config whose verification is the platform's, plus the pin the person may have stored.
///
/// `trust_path` is the file in the app's own config directory. It is read once, here: a trust
/// decision made in the running app is written by the same code that reloads it.
pub fn tls_config(trust_path: std::path::PathBuf) -> Result<rustls::ClientConfig, ConfigError> {
    let provider = provider();
    let platform =
        rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|error| ConfigError {
            reason: error.to_string(),
        })?;
    let pinned = RustlsPinned::new(
        Arc::new(platform),
        crate::TrustFile::load(trust_path),
        Arc::new(now_seconds),
    );
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| ConfigError {
            reason: error.to_string(),
        })?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(pinned))
        .with_no_client_auth();
    Ok(config)
}

/// Seconds since the Unix epoch, for the validity window a pin has to check itself.
fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_CA_DER: &[u8] = include_bytes!("../tests/fixtures/fixture-ca.der");
    const PRINT: &str = "61440233107919e4059314127296c8feac18328402de0a19c476a270cd727809";
    const OTHER: &str = "dfd5a0ff004ca05df6f440ed3c70801ebf6576171efef668b75139781d83d62c";
    const UNKNOWN_ISSUER: &str = "reason=That server's certificate was refused: error sending \
        request: client error (Connect): invalid peer certificate: UnknownIssuer";
    const EXPIRED: &str = "invalid peer certificate: Expired";
    const REVOKED: &str = "invalid peer certificate: Revoked";
    const BAD_SIGNATURE: &str = "invalid peer certificate: BadSignature";

    fn leaf(host: &str, print: &str) -> Presented {
        let mut shown = Presented::from_der(host, 8443, FIXTURE_CA_DER).expect("read the fixture");
        shown.fingerprint = print.to_owned();
        shown
    }

    fn stored(print: &str) -> TrustedCert {
        TrustedCert {
            host: "172.16.0.2".to_owned(),
            port: 8443,
            fingerprint: print.to_owned(),
            subject: "CN=Kokofeed Private Fixture CA".to_owned(),
            issuer: "CN=Kokofeed Private Fixture CA".to_owned(),
            trusted_at: 1_800_000_000,
            build: "0.1.25".to_owned(),
        }
    }

    fn window() -> Validity {
        Validity {
            not_before: 1_700_000_000,
            not_after: 2_000_000_000,
        }
    }

    fn ask<'a>(
        platform_refusal: Option<&'a str>,
        presented: &'a Presented,
        validity: Validity,
        name_matches: bool,
        stored: Option<&'a TrustedCert>,
    ) -> Judgement {
        judge(&Question {
            platform_refusal,
            presented,
            validity,
            now: 1_800_000_000,
            name_matches,
            stored,
        })
    }

    #[test]
    fn a_platform_acceptance_is_accepted_without_a_pin() {
        let shown = leaf("172.16.0.2", PRINT);
        assert_eq!(
            ask(None, &shown, window(), true, None),
            Judgement::PlatformAccepted
        );
    }

    #[test]
    fn a_matching_pin_on_an_unknown_issuer_with_a_good_name_and_date_is_accepted() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        assert_eq!(
            ask(Some(UNKNOWN_ISSUER), &shown, window(), true, Some(&entry)),
            Judgement::Pinned
        );
    }

    #[test]
    fn a_matching_pin_does_not_answer_an_expired_leaf() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        let past = Validity {
            not_before: 1_600_000_000,
            not_after: 1_700_000_000,
        };
        assert!(matches!(
            ask(Some(EXPIRED), &shown, past, true, Some(&entry)),
            Judgement::Refused(_)
        ));
        // And the same leaf with a valid window but the platform naming expiry is still refused:
        // the pin answers an unknown issuer and nothing else.
        assert!(matches!(
            ask(Some(EXPIRED), &shown, window(), true, Some(&entry)),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn a_matching_pin_does_not_answer_a_leaf_that_is_not_yet_valid() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        let future = Validity {
            not_before: 1_900_000_000,
            not_after: 2_000_000_000,
        };
        assert!(matches!(
            ask(Some(UNKNOWN_ISSUER), &shown, future, true, Some(&entry)),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn a_matching_pin_does_not_answer_a_leaf_for_another_name() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        assert!(matches!(
            ask(Some(UNKNOWN_ISSUER), &shown, window(), false, Some(&entry)),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn a_matching_pin_does_not_answer_revocation_or_a_bad_signature() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        assert!(matches!(
            ask(Some(REVOKED), &shown, window(), true, Some(&entry)),
            Judgement::Refused(_)
        ));
        assert!(matches!(
            ask(Some(BAD_SIGNATURE), &shown, window(), true, Some(&entry)),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn an_unknown_issuer_with_no_pin_is_refused() {
        let shown = leaf("172.16.0.2", PRINT);
        assert!(matches!(
            ask(Some(UNKNOWN_ISSUER), &shown, window(), true, None),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn a_pin_that_does_not_match_the_presented_leaf_is_refused() {
        let shown = leaf("172.16.0.2", OTHER);
        let entry = stored(PRINT);
        assert!(matches!(
            ask(Some(UNKNOWN_ISSUER), &shown, window(), true, Some(&entry)),
            Judgement::Refused(_)
        ));
    }

    #[test]
    fn an_ambiguous_refusal_is_never_answered_by_a_pin() {
        let shown = leaf("172.16.0.2", PRINT);
        let entry = stored(PRINT);
        assert!(matches!(
            ask(
                Some("invalid peer certificate: Expired: UnknownIssuer"),
                &shown,
                window(),
                true,
                Some(&entry)
            ),
            Judgement::Refused(_)
        ));
    }

    struct RefusingInner {
        words: String,
        calls: std::sync::atomic::AtomicUsize,
    }

    impl InnerVerify for RefusingInner {
        fn verify(&self, _leaf: &[u8], _host: &str) -> Result<(), String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(self.words.clone())
        }
    }

    struct AcceptingInner {
        calls: std::sync::atomic::AtomicUsize,
    }

    impl InnerVerify for AcceptingInner {
        fn verify(&self, _leaf: &[u8], _host: &str) -> Result<(), String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    struct NameOk;

    impl NameCheck for NameOk {
        fn matches(&self, _leaf: &[u8], _host: &str) -> bool {
            true
        }
    }

    fn trust_with(print: &str) -> crate::TrustFile {
        let path = std::env::temp_dir().join(format!(
            "kokofeed-verifier-{}-{}.jsonl",
            std::process::id(),
            print.len()
        ));
        let _ = std::fs::remove_file(&path);
        let mut file = crate::TrustFile::load(&path);
        let shown = Presented::from_der("172.16.0.2", 8443, FIXTURE_CA_DER).expect("read");
        let mut with_print = shown;
        with_print.fingerprint = print.to_owned();
        file.trust(&with_print, 1_800_000_000, "0.1.25")
            .expect("store the pin");
        file
    }

    #[test]
    fn the_platform_is_asked_first_and_its_words_survive_a_refusal() {
        let verifier = PinnedVerifier::new(
            RefusingInner {
                words: UNKNOWN_ISSUER.to_owned(),
                calls: std::sync::atomic::AtomicUsize::new(0),
            },
            NameOk,
            trust_with(PRINT),
            1_800_000_000,
        );
        let answer = verifier.check(FIXTURE_CA_DER, "172.16.0.2", 8443);
        assert_eq!(
            verifier
                .inner
                .calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the platform verifier must be asked on every connection"
        );
        assert_eq!(answer, Judgement::Pinned);
        // And when it refuses for a class a pin cannot answer, the platform's words come back.
        let refused = PinnedVerifier::new(
            RefusingInner {
                words: EXPIRED.to_owned(),
                calls: std::sync::atomic::AtomicUsize::new(0),
            },
            NameOk,
            trust_with(PRINT),
            1_800_000_000,
        )
        .check(FIXTURE_CA_DER, "172.16.0.2", 8443);
        match refused {
            Judgement::Refused(refusal) => assert_eq!(refusal.words, EXPIRED),
            other => panic!("an expired leaf was not refused: {other:?}"),
        }
    }

    #[test]
    fn a_platform_acceptance_never_reads_the_stored_certificates() {
        let verifier = PinnedVerifier::new(
            AcceptingInner {
                calls: std::sync::atomic::AtomicUsize::new(0),
            },
            NameOk,
            trust_with(PRINT),
            1_800_000_000,
        );
        let answer = verifier.check(FIXTURE_CA_DER, "172.16.0.2", 8443);
        assert_eq!(answer, Judgement::PlatformAccepted);
        assert_eq!(
            verifier
                .inner
                .calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            verifier.lookups(),
            0,
            "a pin was consulted on a connection the platform accepted"
        );
    }

    #[derive(Debug)]
    struct FakeInner {
        refuse_signature: bool,
    }

    impl ServerCertVerifier for FakeInner {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            Err(Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer,
            ))
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            if self.refuse_signature {
                Err(Error::InvalidCertificate(
                    rustls::CertificateError::BadSignature,
                ))
            } else {
                Ok(HandshakeSignatureValid::assertion())
            }
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            self.verify_tls12_signature(_message, _cert, _dss)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::RSA_PKCS1_SHA256]
        }
    }

    #[test]
    fn the_signature_schemes_are_the_inner_verifiers_answer() {
        // The wrapper must not answer the handshake's signature questions itself: a chain that
        // checks out under a handshake nobody signed is worse than the refusal this feature exists
        // to answer. The schemes are the part of that a test can reach, because rustls makes
        // DigitallySignedStruct unconstructible outside its own crate, so verify_tls12_signature and
        // verify_tls13_signature can only be shown to be one-line forwards to the inner verifier by
        // the code itself rather than by a test. Said plainly here rather than left implied.
        let wrapper = RustlsPinned::new(
            Arc::new(FakeInner {
                refuse_signature: false,
            }),
            trust_with(PRINT),
            Arc::new(|| 1_800_000_000),
        );
        assert_eq!(
            wrapper.supported_verify_schemes(),
            vec![SignatureScheme::RSA_PKCS1_SHA256]
        );
    }
}
