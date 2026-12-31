//! A decision about one server's certificate, in one place.
//!
//! A person running their own server can present a certificate the device refuses, usually a
//! self-signed leaf with no CA behind it. What is stored here is a decision about one host, one
//! port and one certificate. It is never a setting that turns verification off, never a CA trusted
//! by name, never a wildcard for subdomains, and never something that applies to a second server.
//!
//! A release build already accepts what the device accepts, including a certificate a person
//! installed by hand, because the verifier's anchors are the device's own store. So this module
//! only ever answers for a leaf the device refused.
//!
//! Only the leaf is pinned. The rest of the chain is whatever the device trusts at that moment, so
//! a changed intermediate is caught only by the device's own checks. A stored entry answers exactly
//! one question: is the certificate this host presents the one the person accepted.
//!
//! Two dependencies are here for reading a certificate, and both are named rather than assumed:
//! `x509-parser` because it returns a `Result` for every failure path instead of panicking on DER
//! that a stranger wrote, and `sha2` for the print, which is already in the tree. The bytes are
//! capped before they are parsed, since a certificate arrives from whoever answered the connection
//! and nothing on the wire bounds its size.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// SHA-256 is 32 bytes, so a fingerprint in hex is this many characters.
pub const FINGERPRINT_HEX: usize = 64;

/// The certificate a server presented, as the screen shows it before anyone decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presented {
    pub host: String,
    pub port: u16,
    /// SHA-256 of the certificate's DER bytes, in hex. Upper and lower case are the same print.
    pub fingerprint: String,
    pub subject: String,
    pub issuer: String,
    pub not_before: String,
    pub not_after: String,
}

/// One certificate a person accepted, for one host and port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedCert {
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub subject: String,
    pub issuer: String,
    /// Seconds since the Unix epoch, so the file says when the decision was made.
    pub trusted_at: i64,
    /// The build that stored it, so a file written by an older app is identifiable.
    #[serde(default)]
    pub build: String,
}

/// What a connection should do about the certificate in front of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// No entry for this host and port, so the platform verifier decides, exactly as before.
    PlatformDecides,
    /// The stored print is the presented print.
    Accept,
    /// A print is stored and the server presents a different one. Both go on screen.
    Changed { stored: String, presented: String },
    /// The stored print cannot be compared, so nothing is accepted on its word.
    Unreadable { stored: String },
}

/// Whether a string is a SHA-256 fingerprint in hex.
pub fn is_fingerprint(value: &str) -> bool {
    value.len() == FINGERPRINT_HEX && value.chars().all(|c| c.is_ascii_hexdigit())
}

/// A fingerprint in groups of four upper case characters, which is how a person compares it.
pub fn grouped(fingerprint: &str) -> String {
    let mut groups: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in fingerprint.chars() {
        current.push(c.to_ascii_uppercase());
        if current.chars().count() == 4 {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups.join(" ")
}

/// The one answer for a connection, from the stored entry and the leaf in front of it.
pub fn decide(entry: Option<&TrustedCert>, presented: &Presented) -> Decision {
    let Some(stored) = entry else {
        return Decision::PlatformDecides;
    };
    if !is_fingerprint(&stored.fingerprint) || !is_fingerprint(&presented.fingerprint) {
        return Decision::Unreadable {
            stored: stored.fingerprint.clone(),
        };
    }
    if stored
        .fingerprint
        .eq_ignore_ascii_case(&presented.fingerprint)
    {
        Decision::Accept
    } else {
        Decision::Changed {
            stored: stored.fingerprint.clone(),
            presented: presented.fingerprint.clone(),
        }
    }
}

/// Why the trust file could not be written.
#[derive(Debug)]
pub struct TrustError {
    pub path: PathBuf,
    pub reason: String,
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "could not write {}: {}",
            self.path.display(),
            self.reason
        )
    }
}

impl std::error::Error for TrustError {}

/// The certificates a person has accepted, in the app's own config directory.
///
/// One JSON object per line, so a line that cannot be read costs that line and not the file, and a
/// line this version does not understand is kept rather than dropped by the next save. The file
/// holds no secret: it is the host, the print, the names as they were shown, and when.
#[derive(Debug)]
pub struct TrustFile {
    path: PathBuf,
    entries: Vec<TrustedCert>,
    /// Lines that could not be read. Kept so a save does not quietly delete what it did not
    /// understand, which would be a trust decision made by a parser.
    unreadable: Vec<String>,
}

impl TrustFile {
    /// Read the file at `path`. A missing file is an empty trust file, not an error: the ordinary
    /// state of a new install is that nothing has been accepted.
    pub fn load(path: impl Into<PathBuf>) -> TrustFile {
        let path = path.into();
        let mut entries: Vec<TrustedCert> = Vec::new();
        let mut unreadable: Vec<String> = Vec::new();
        if let Ok(text) = fs::read_to_string(&path) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_str::<TrustedCert>(line) {
                    Ok(entry) => entries.push(entry),
                    Err(_) => unreadable.push(line.to_owned()),
                }
            }
        }
        TrustFile {
            path,
            entries,
            unreadable,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn entries(&self) -> &[TrustedCert] {
        &self.entries
    }

    /// The entry for this host and port, if there is one. Host names compare without case, and a
    /// different port is a different server.
    pub fn entry(&self, host: &str, port: u16) -> Option<&TrustedCert> {
        self.entries
            .iter()
            .find(|entry| entry.port == port && entry.host.eq_ignore_ascii_case(host))
    }

    /// The entry for this host whose print is the leaf in front of us.
    ///
    /// rustls hands the verifier a host and never a port, so the port cannot be part of the match
    /// there. It does not need to be: an entry asserts that this certificate belongs to this host,
    /// and the port is how the entry got there rather than part of what it says. A leaf that matches
    /// an entry for the host is a certificate the person already accepted for that host, and whoever
    /// can present it holds that server's key.
    pub fn matching_entry_for_host(&self, host: &str, fingerprint: &str) -> Option<&TrustedCert> {
        self.entries.iter().find(|entry| {
            entry.host.eq_ignore_ascii_case(host)
                && entry.fingerprint.eq_ignore_ascii_case(fingerprint)
        })
    }

    /// The decision for the certificate in front of us, using this file's entry for that host.
    pub fn decide(&self, presented: &Presented) -> Decision {
        decide(self.entry(&presented.host, presented.port), presented)
    }

    /// Accept this certificate for this host and port, replacing whatever was stored for it.
    /// Returns the entry as stored.
    pub fn trust(
        &mut self,
        presented: &Presented,
        now: i64,
        build: &str,
    ) -> Result<TrustedCert, TrustError> {
        if !is_fingerprint(&presented.fingerprint) {
            return Err(TrustError {
                path: self.path.clone(),
                reason: "that fingerprint is not a SHA-256 print".to_owned(),
            });
        }
        let entry = TrustedCert {
            host: presented.host.clone(),
            port: presented.port,
            fingerprint: presented.fingerprint.to_ascii_lowercase(),
            subject: presented.subject.clone(),
            issuer: presented.issuer.clone(),
            trusted_at: now,
            build: build.to_owned(),
        };
        self.entries.retain(|stored| {
            !(stored.port == entry.port && stored.host.eq_ignore_ascii_case(&entry.host))
        });
        self.entries.push(entry.clone());
        self.save()?;
        Ok(entry)
    }

    /// Drop the entry for this host and port. Returns whether there was one.
    pub fn forget(&mut self, host: &str, port: u16) -> Result<bool, TrustError> {
        let before = self.entries.len();
        self.entries
            .retain(|stored| !(stored.port == port && stored.host.eq_ignore_ascii_case(host)));
        let removed = self.entries.len() != before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    fn render(&self) -> String {
        let mut out = String::new();
        for entry in &self.entries {
            if let Ok(line) = serde_json::to_string(entry) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        for line in &self.unreadable {
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    fn save(&self) -> Result<(), TrustError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| TrustError {
                path: self.path.clone(),
                reason: error.to_string(),
            })?;
        }
        let mut file = fs::File::create(&self.path).map_err(|error| TrustError {
            path: self.path.clone(),
            reason: error.to_string(),
        })?;
        file.write_all(self.render().as_bytes())
            .map_err(|error| TrustError {
                path: self.path.clone(),
                reason: error.to_string(),
            })
    }
}

/// Why a certificate could not be read.
///
/// The bytes arrive from whoever answered the connection, so every failure here is a refusal: no
/// panic, no unwrap, and nothing read past what the parser accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafError {
    pub reason: String,
}

impl std::fmt::Display for LeafError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "this certificate could not be read: {}", self.reason)
    }
}

impl std::error::Error for LeafError {}

/// A certificate's own validity window, in seconds since the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Validity {
    pub not_before: i64,
    pub not_after: i64,
}

impl Validity {
    pub fn contains(&self, now: i64) -> bool {
        self.not_before <= now && now <= self.not_after
    }
}

/// The largest certificate this will read. A real leaf is under 2 KB and the fixture's is 817
/// bytes; this leaves room for an unusual extension rather than for a stranger's file.
pub const MAX_LEAF_BYTES: usize = 64 * 1024;

fn read(der: &[u8]) -> Result<x509_parser::certificate::X509Certificate<'_>, LeafError> {
    if der.len() > MAX_LEAF_BYTES {
        return Err(LeafError {
            reason: format!(
                "it is {} bytes, over the {MAX_LEAF_BYTES} this will read",
                der.len()
            ),
        });
    }
    use x509_parser::prelude::FromDer;
    let (_, cert) =
        x509_parser::certificate::X509Certificate::from_der(der).map_err(|error| LeafError {
            reason: error.to_string(),
        })?;
    Ok(cert)
}

impl Presented {
    /// The certificate a server presented, in the words the screen shows before anyone decides.
    ///
    /// The fingerprint is SHA-256 over the DER bytes, which is what a person compares and what a
    /// stored entry holds. The names and dates are the parser's reading of the same bytes.
    pub fn from_der(host: &str, port: u16, der: &[u8]) -> Result<Presented, LeafError> {
        use sha2::{Digest, Sha256};
        let cert = read(der)?;
        let fingerprint = Sha256::digest(der)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Ok(Presented {
            host: host.to_owned(),
            port,
            fingerprint,
            subject: cert.subject().to_string(),
            issuer: cert.issuer().to_string(),
            not_before: cert.validity().not_before.to_string(),
            not_after: cert.validity().not_after.to_string(),
        })
    }
}

/// The validity window of a certificate, for the checks the pin path does itself.
pub fn validity_from_der(der: &[u8]) -> Result<Validity, LeafError> {
    let cert = read(der)?;
    Ok(Validity {
        not_before: cert.validity().not_before.timestamp(),
        not_after: cert.validity().not_after.timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINT: &str = "dfd5a0ff004ca05df6f440ed3c70801ebf6576171efef668b75139781d83d62c";
    const OTHER: &str = "59654b000cf64293974c05722b3a212c80bb9433b987717d651c122b0cbf9218";

    fn presented(host: &str, port: u16, fingerprint: &str) -> Presented {
        Presented {
            host: host.to_owned(),
            port,
            fingerprint: fingerprint.to_owned(),
            subject: "CN=Kokofeed Private Fixture CA".to_owned(),
            issuer: "CN=Kokofeed Private Fixture CA".to_owned(),
            not_before: "Dec 29 17:20:00 2026 GMT".to_owned(),
            not_after: "Dec 29 17:20:00 2028 GMT".to_owned(),
        }
    }

    fn stored(host: &str, port: u16, fingerprint: &str) -> TrustedCert {
        TrustedCert {
            host: host.to_owned(),
            port,
            fingerprint: fingerprint.to_owned(),
            subject: "CN=Kokofeed Private Fixture CA".to_owned(),
            issuer: "CN=Kokofeed Private Fixture CA".to_owned(),
            trusted_at: 1_800_000_000,
            build: "0.1.24".to_owned(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kokofeed-trust-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("trusted-certificates.jsonl")
    }

    fn clean(path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn no_entry_leaves_the_decision_to_the_platform() {
        assert_eq!(
            decide(None, &presented("172.16.0.2", 8443, PRINT)),
            Decision::PlatformDecides
        );
    }

    #[test]
    fn a_matching_print_is_accepted() {
        let entry = stored("172.16.0.2", 8443, PRINT);
        assert_eq!(
            decide(Some(&entry), &presented("172.16.0.2", 8443, PRINT)),
            Decision::Accept
        );
    }

    #[test]
    fn case_is_not_part_of_a_print() {
        let entry = stored("172.16.0.2", 8443, &PRINT.to_ascii_uppercase());
        assert_eq!(
            decide(Some(&entry), &presented("172.16.0.2", 8443, PRINT)),
            Decision::Accept
        );
    }

    #[test]
    fn a_different_print_is_refused_and_both_prints_are_named() {
        let entry = stored("172.16.0.2", 8443, PRINT);
        assert_eq!(
            decide(Some(&entry), &presented("172.16.0.2", 8443, OTHER)),
            Decision::Changed {
                stored: PRINT.to_owned(),
                presented: OTHER.to_owned()
            }
        );
    }

    #[test]
    fn an_entry_for_another_port_or_host_does_not_apply() {
        let path = scratch("scope");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the fixture");
        assert_eq!(
            file.decide(&presented("172.16.0.2", 8444, PRINT)),
            Decision::PlatformDecides
        );
        assert_eq!(
            file.decide(&presented("172.16.0.3", 8443, PRINT)),
            Decision::PlatformDecides
        );
        assert_eq!(
            file.decide(&presented("172.16.0.2", 8443, PRINT)),
            Decision::Accept
        );
        clean(&path);
    }

    #[test]
    fn a_forgotten_entry_refuses_again() {
        let path = scratch("forget");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the fixture");
        assert!(file.forget("172.16.0.2", 8443).expect("forget it"));
        assert_eq!(
            file.decide(&presented("172.16.0.2", 8443, PRINT)),
            Decision::PlatformDecides
        );
        assert!(file.entries().is_empty());
        clean(&path);
    }

    #[test]
    fn the_file_round_trips() {
        let path = scratch("roundtrip");
        let mut file = TrustFile::load(&path);
        let entry = file
            .trust(
                &presented("172.16.0.2", 8443, PRINT),
                1_800_000_000,
                "0.1.24",
            )
            .expect("trust the fixture");
        assert_eq!(entry.host, "172.16.0.2");
        let reloaded = TrustFile::load(&path);
        assert_eq!(reloaded.entries(), &[entry]);
        assert_eq!(
            reloaded.decide(&presented("172.16.0.2", 8443, PRINT)),
            Decision::Accept
        );
        clean(&path);
    }

    #[test]
    fn a_malformed_print_in_the_file_is_not_accepted() {
        let path = scratch("malformed");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the fixture");
        let text = fs::read_to_string(&path).expect("read the file back");
        let broken = text.replace(PRINT, "not-a-print");
        fs::write(&path, broken).expect("write a broken file");
        let reloaded = TrustFile::load(&path);
        assert_eq!(
            reloaded.decide(&presented("172.16.0.2", 8443, PRINT)),
            Decision::Unreadable {
                stored: "not-a-print".to_owned()
            }
        );
        clean(&path);
    }

    #[test]
    fn an_unreadable_line_survives_a_save() {
        let path = scratch("kept");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the fixture");
        let mut text = fs::read_to_string(&path).expect("read the file back");
        text.push_str("this line is not ours\n");
        fs::write(&path, &text).expect("write the extra line");
        let mut reloaded = TrustFile::load(&path);
        assert_eq!(reloaded.entries().len(), 1);
        reloaded
            .trust(
                &presented("172.16.0.9", 443, OTHER),
                1_800_000_001,
                "0.1.24",
            )
            .expect("trust a second server");
        let after = fs::read_to_string(&path).expect("read it again");
        assert!(after.contains("this line is not ours"), "{after}");
        assert_eq!(TrustFile::load(&path).entries().len(), 2);
        clean(&path);
    }

    #[test]
    fn a_host_matches_by_print_whatever_port_the_entry_was_recorded_on() {
        let path = scratch("hosts");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.25",
        )
        .expect("trust on 8443");
        file.trust(
            &presented("172.16.0.2", 9443, OTHER),
            1_800_000_001,
            "0.1.25",
        )
        .expect("trust on 9443");
        assert!(file.matching_entry_for_host("172.16.0.2", PRINT).is_some());
        assert!(file.matching_entry_for_host("172.16.0.2", OTHER).is_some());
        assert!(file
            .matching_entry_for_host(
                "172.16.0.2",
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .is_none());
        assert!(file.matching_entry_for_host("172.16.0.9", PRINT).is_none());
        clean(&path);
    }

    #[test]
    fn a_public_certificate_is_untouched_by_an_entry_for_another_host() {
        let path = scratch("public");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the fixture");
        assert_eq!(
            file.decide(&presented("mastodon.social", 443, OTHER)),
            Decision::PlatformDecides
        );
        clean(&path);
    }

    #[test]
    fn trusting_the_same_server_again_replaces_its_entry() {
        let path = scratch("replace");
        let mut file = TrustFile::load(&path);
        file.trust(
            &presented("172.16.0.2", 8443, PRINT),
            1_800_000_000,
            "0.1.24",
        )
        .expect("trust the first print");
        file.trust(
            &presented("172.16.0.2", 8443, OTHER),
            1_800_000_100,
            "0.1.24",
        )
        .expect("trust the new print");
        assert_eq!(file.entries().len(), 1);
        assert_eq!(
            file.decide(&presented("172.16.0.2", 8443, OTHER)),
            Decision::Accept
        );
        clean(&path);
    }

    #[test]
    fn a_print_is_shown_in_groups_of_four() {
        assert_eq!(
            grouped(PRINT),
            "DFD5 A0FF 004C A05D F6F4 40ED 3C70 801E BF65 7617 1EFE F668 B751 3978 1D83 D62C"
        );
        assert_eq!(grouped("abc"), "ABC");
    }

    #[test]
    fn a_print_that_is_not_a_sha256_is_not_a_print() {
        assert!(is_fingerprint(PRINT));
        assert!(!is_fingerprint("dfd5"));
        assert!(!is_fingerprint(&"z".repeat(FINGERPRINT_HEX)));
    }

    /// The fixture CA's own DER, 817 bytes, exactly as the host holds it. Its SHA-256 is asserted
    /// below and was taken with sha256sum over those same bytes, so a parser that reads the wrong
    /// part of the certificate fails here rather than on a screen.
    const FIXTURE_CA_DER: &[u8] = include_bytes!("../tests/fixtures/fixture-ca.der");

    #[test]
    fn a_real_certificate_is_read_into_the_words_the_screen_shows() {
        assert_eq!(
            FIXTURE_CA_DER.len(),
            817,
            "the fixture file is not the one named"
        );
        let shown =
            Presented::from_der("172.16.0.2", 8443, FIXTURE_CA_DER).expect("read the fixture");
        assert_eq!(
            shown.fingerprint,
            "61440233107919e4059314127296c8feac18328402de0a19c476a270cd727809"
        );
        assert!(
            shown.subject.contains("Kokofeed Private Fixture CA"),
            "{}",
            shown.subject
        );
        assert_eq!(shown.subject, shown.issuer, "the fixture is self-signed");
        assert!(shown.not_after.contains("2036"), "{}", shown.not_after);
        assert_eq!(shown.host, "172.16.0.2");
        assert_eq!(shown.port, 8443);
    }

    #[test]
    fn the_validity_window_is_read_in_seconds() {
        let window = validity_from_der(FIXTURE_CA_DER).expect("read the fixture");
        assert!(window.contains(1_800_000_000), "{window:?}");
        assert!(!window.contains(0), "{window:?}");
        assert!(!window.contains(window.not_after + 1), "{window:?}");
        assert!(window.not_after > window.not_before);
    }

    #[test]
    fn an_oversized_certificate_is_refused_before_it_is_parsed() {
        let oversized = vec![0u8; MAX_LEAF_BYTES + 1];
        let refused = Presented::from_der("172.16.0.2", 8443, &oversized);
        assert!(refused.is_err());
        assert!(validity_from_der(&oversized).is_err());
        // Exactly the cap is not over it, so the reason there is the parse rather than the size.
        let at_cap = vec![0u8; MAX_LEAF_BYTES];
        assert!(Presented::from_der("172.16.0.2", 8443, &at_cap).is_err());
    }

    #[test]
    fn bytes_that_are_not_a_certificate_are_refused_and_do_not_panic() {
        assert!(Presented::from_der("172.16.0.2", 8443, &[]).is_err());
        assert!(Presented::from_der("172.16.0.2", 8443, &[0x30, 0x82, 0xff, 0xff]).is_err());
        let mut truncated = FIXTURE_CA_DER.to_vec();
        truncated.truncate(200);
        assert!(Presented::from_der("172.16.0.2", 8443, &truncated).is_err());
    }
}
