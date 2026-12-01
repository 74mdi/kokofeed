//! Web Push: subscription keys and message decryption (RFC 8291 with RFC 8188 aes128gcm),
//! plus the calls that register a subscription with the server.
//!
//! Mastodon encrypts each push for the key the app registered, so the app needs the private
//! key and auth secret at hand when a push arrives. Keep both in the OS keystore.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hkdf::Hkdf;
use kokofeed_http::{Method, Transport};
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use serde::Deserialize;
use sha2::Sha256;

use crate::api::MastodonApi;
use crate::error::MastodonError;

const MAX_BODY: usize = 64 * 1024;
const MIN_RECORD: usize = 18;
const AS_PUBLIC_LEN: usize = 65;

fn bad(msg: &str) -> MastodonError {
    MastodonError::BadPush(msg.to_owned())
}

/// The key pair and auth secret a push subscription uses.
pub struct PushKeys {
    secret: SecretKey,
    auth: [u8; 16],
}

impl std::fmt::Debug for PushKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushKeys")
            .field("secret", &"[hidden]")
            .field("auth", &"[hidden]")
            .finish()
    }
}

impl PushKeys {
    /// Build keys from random bytes the caller took from the OS generator. A value that is
    /// not a valid P-256 scalar (about one in 2^32) is an error; draw again.
    pub fn from_random(secret: &[u8; 32], auth: &[u8; 16]) -> Result<PushKeys, MastodonError> {
        let secret = SecretKey::from_slice(secret).map_err(|_| bad("unusable private key"))?;
        Ok(PushKeys {
            secret,
            auth: *auth,
        })
    }

    /// Restore keys saved with [`PushKeys::private_bytes`] and [`PushKeys::auth_bytes`].
    pub fn from_saved(secret: &[u8], auth: &[u8]) -> Result<PushKeys, MastodonError> {
        let secret = SecretKey::from_slice(secret).map_err(|_| bad("unusable private key"))?;
        let auth: [u8; 16] = auth
            .try_into()
            .map_err(|_| bad("auth secret must be 16 bytes"))?;
        Ok(PushKeys { secret, auth })
    }

    pub fn private_bytes(&self) -> Vec<u8> {
        self.secret.to_bytes().to_vec()
    }

    pub fn auth_bytes(&self) -> [u8; 16] {
        self.auth
    }

    /// The public key in the form the server wants (`p256dh`): uncompressed, base64url.
    pub fn public_key_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.public_bytes())
    }

    pub fn auth_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.auth)
    }

    fn public_bytes(&self) -> Vec<u8> {
        self.secret
            .public_key()
            .to_encoded_point(false)
            .as_bytes()
            .to_vec()
    }

    /// Decrypt one push message body.
    pub fn decrypt(&self, body: &[u8]) -> Result<Vec<u8>, MastodonError> {
        if body.len() > MAX_BODY {
            return Err(bad("message too large"));
        }
        let (salt, rest) = body.split_at_checked(16).ok_or_else(|| bad("too short"))?;
        let (rs_bytes, rest) = rest.split_at_checked(4).ok_or_else(|| bad("too short"))?;
        let (idlen, rest) = rest.split_first().ok_or_else(|| bad("too short"))?;
        let (keyid, records) = rest
            .split_at_checked(usize::from(*idlen))
            .ok_or_else(|| bad("too short"))?;
        let rs = rs_bytes
            .try_into()
            .map(u32::from_be_bytes)
            .map_err(|_| bad("too short"))? as usize;
        if !(MIN_RECORD..=MAX_BODY).contains(&rs) {
            return Err(bad("bad record size"));
        }
        if keyid.len() != AS_PUBLIC_LEN {
            return Err(bad("sender key has the wrong length"));
        }
        let as_public = PublicKey::from_sec1_bytes(keyid).map_err(|_| bad("bad sender key"))?;
        let ecdh = diffie_hellman(self.secret.to_nonzero_scalar(), as_public.as_affine());

        let mut key_info = b"WebPush: info\0".to_vec();
        key_info.extend_from_slice(&self.public_bytes());
        key_info.extend_from_slice(keyid);
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&self.auth), ecdh.raw_secret_bytes())
            .expand(&key_info, &mut ikm)
            .map_err(|_| bad("key derivation failed"))?;

        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let mut cek = [0u8; 16];
        let mut nonce = [0u8; 12];
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
            .map_err(|_| bad("key derivation failed"))?;
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
            .map_err(|_| bad("key derivation failed"))?;
        let cipher = Aes128Gcm::new(&cek.into());

        if records.is_empty() {
            return Err(bad("no content"));
        }
        let chunks: Vec<&[u8]> = records.chunks(rs).collect();
        let last = chunks.len() - 1;
        let mut out = Vec::new();
        for (seq, chunk) in chunks.iter().enumerate() {
            if seq != last && chunk.len() != rs {
                return Err(bad("short record in the middle"));
            }
            let mut n = nonce;
            for (slot, b) in n.iter_mut().rev().zip((seq as u64).to_le_bytes()) {
                *slot ^= b;
            }
            let plain = cipher
                .decrypt(Nonce::from_slice(&n), *chunk)
                .map_err(|_| bad("could not decrypt"))?;
            let end = plain
                .iter()
                .rposition(|b| *b != 0)
                .ok_or_else(|| bad("missing padding delimiter"))?;
            let delimiter = plain.get(end).copied().unwrap_or(0);
            let want = if seq == last { 2 } else { 1 };
            if delimiter != want {
                return Err(bad("wrong padding delimiter"));
            }
            out.extend_from_slice(plain.get(..end).unwrap_or_default());
        }
        Ok(out)
    }
}

/// What a decrypted Mastodon push says.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PushPayload {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub notification_id: serde_json::Value,
    #[serde(default)]
    pub notification_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub icon: Option<String>,
}

/// Read the JSON inside a decrypted push.
pub fn parse_push_payload(plain: &[u8]) -> Result<PushPayload, MastodonError> {
    serde_json::from_slice(plain).map_err(|e| bad(&format!("payload: {e}")))
}

/// Which kinds of notification should wake the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushAlerts {
    pub mention: bool,
    pub follow: bool,
    pub favourite: bool,
    pub reblog: bool,
    pub poll: bool,
}

impl<T: Transport> MastodonApi<T> {
    /// Register (or replace) this account's push subscription.
    pub async fn subscribe_push(
        &self,
        endpoint: &str,
        keys: &PushKeys,
        alerts: PushAlerts,
    ) -> Result<(), MastodonError> {
        let body = serde_json::json!({
            "subscription": {
                "endpoint": endpoint,
                "keys": { "p256dh": keys.public_key_b64(), "auth": keys.auth_b64() },
            },
            "data": { "alerts": {
                "mention": alerts.mention,
                "follow": alerts.follow,
                "favourite": alerts.favourite,
                "reblog": alerts.reblog,
                "poll": alerts.poll,
            }},
        });
        let url = self.url(&["api", "v1", "push", "subscription"], &[])?;
        let req = self.json_request(Method::Post, &url, &body)?;
        self.send(req).await.map(|_| ())
    }

    pub async fn unsubscribe_push(&self) -> Result<(), MastodonError> {
        let mut req =
            kokofeed_http::Request::get(&self.url(&["api", "v1", "push", "subscription"], &[])?);
        req.method = Method::Delete;
        self.send(req).await.map(|_| ())
    }
}
