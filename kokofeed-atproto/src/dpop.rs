//! DPoP (RFC 9449): a key the session is bound to, and the signed proofs that go with each
//! request. AT Protocol requires ES256.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use sha2::{Digest, Sha256};
use url::Url;

use crate::error::AtprotoError;

fn bad(msg: &str) -> AtprotoError {
    AtprotoError::BadResponse(msg.to_owned())
}

/// The private key a session is bound to. Keep its bytes in the OS keystore next to the
/// refresh token: the refresh token only works together with this key.
pub struct DpopKey {
    key: SigningKey,
}

impl std::fmt::Debug for DpopKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DpopKey").field("key", &"[hidden]").finish()
    }
}

/// What goes into one proof.
#[derive(Debug, Clone, Copy)]
pub struct ProofParams<'a> {
    /// The HTTP method, upper case.
    pub method: &'a str,
    /// The full request URL. The query and fragment are dropped, as the RFC requires.
    pub url: &'a str,
    /// Seconds since the Unix epoch.
    pub issued_at: i64,
    /// A value never used in another proof. See [`new_jti`].
    pub jti: &'a str,
    /// The latest `DPoP-Nonce` the server sent for this origin, if any.
    pub nonce: Option<&'a str>,
    /// Set when the request carries an access token; binds the proof to that token.
    pub access_token: Option<&'a str>,
}

impl DpopKey {
    /// Build a key from 32 random bytes the caller took from the OS generator. A value that
    /// is not a valid scalar is an error; draw again.
    pub fn from_random(bytes: &[u8; 32]) -> Result<DpopKey, AtprotoError> {
        DpopKey::from_saved(bytes)
    }

    /// Restore a key saved with [`DpopKey::private_bytes`].
    pub fn from_saved(bytes: &[u8]) -> Result<DpopKey, AtprotoError> {
        let key = SigningKey::from_slice(bytes).map_err(|_| bad("unusable DPoP key"))?;
        Ok(DpopKey { key })
    }

    pub fn private_bytes(&self) -> Vec<u8> {
        self.key.to_bytes().to_vec()
    }

    /// The public half as a JWK.
    pub fn public_jwk(&self) -> serde_json::Value {
        let point = self.key.verifying_key().to_encoded_point(false);
        let coord = |c: Option<&p256::FieldBytes>| c.map(|b| URL_SAFE_NO_PAD.encode(b));
        serde_json::json!({
            "kty": "EC",
            "crv": "P-256",
            "x": coord(point.x()),
            "y": coord(point.y()),
        })
    }

    /// Sign a proof for one request.
    pub fn proof(&self, p: &ProofParams<'_>) -> Result<String, AtprotoError> {
        let mut htu = Url::parse(p.url).map_err(|_| bad("proof for an invalid URL"))?;
        htu.set_query(None);
        htu.set_fragment(None);
        let header = serde_json::json!({
            "typ": "dpop+jwt",
            "alg": "ES256",
            "jwk": self.public_jwk(),
        });
        let mut claims = serde_json::json!({
            "jti": p.jti,
            "htm": p.method,
            "htu": htu.as_str(),
            "iat": p.issued_at,
        });
        if let Some(map) = claims.as_object_mut() {
            if let Some(nonce) = p.nonce {
                map.insert("nonce".to_owned(), nonce.into());
            }
            if let Some(token) = p.access_token {
                map.insert(
                    "ath".to_owned(),
                    URL_SAFE_NO_PAD
                        .encode(Sha256::digest(token.as_bytes()))
                        .into(),
                );
            }
        }
        let encode = |v: &serde_json::Value| -> Result<String, AtprotoError> {
            serde_json::to_vec(v)
                .map(|b| URL_SAFE_NO_PAD.encode(b))
                .map_err(|_| bad("proof encoding"))
        };
        let signing_input = format!("{}.{}", encode(&header)?, encode(&claims)?);
        let signature: Signature = self.key.sign(signing_input.as_bytes());
        Ok(format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        ))
    }
}

/// A proof identifier: 128 bits taken from caller-supplied random bytes.
pub fn new_jti(random: &[u8; 16]) -> String {
    URL_SAFE_NO_PAD.encode(random)
}
