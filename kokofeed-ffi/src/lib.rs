//! What the Android and iOS apps call. The shapes match the web build: every answer is JSON, so
//! the Kotlin and Swift sides share one set of models. Secrets never cross this boundary except
//! through the keystore the app hands in, which is the platform's own (Android Keystore, Keychain).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kokofeed_atproto::{DpopKey, LoginRandom, OAuthClient, PendingLogin};
use kokofeed_core::{
    AccountBook, Credentials, Entropy, Hub, Interaction, Outgoing, SecretError, SecretStore,
};
use kokofeed_http::{Client, NativeTransport};
use kokofeed_model::{Account, AccountId, FeedKind, Network, Post, RemoteId, SessionState};

mod android;

pub use android::android_tls_problem;

uniffi::setup_scaffolding!();

const USER_AGENT: &str = concat!("Kokofeed/", env!("CARGO_PKG_VERSION"));
const WEBSITE: &str = "https://kokofeed.pages.dev";

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{reason}")]
    Failed { reason: String },
}

fn fail(e: impl std::fmt::Display) -> FfiError {
    FfiError::Failed {
        reason: e.to_string(),
    }
}

/// The platform's secure storage, implemented in Kotlin or Swift.
#[uniffi::export(with_foreign)]
pub trait Keystore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>, FfiError>;
    fn set(&self, key: String, value: Vec<u8>) -> Result<(), FfiError>;
    fn remove(&self, key: String) -> Result<(), FfiError>;
}

struct ForeignStore(Arc<dyn Keystore>);

fn secret(e: FfiError) -> SecretError {
    SecretError(e.to_string())
}

impl SecretStore for ForeignStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        self.0.get(key.to_owned()).map_err(secret)
    }
    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        self.0.set(key.to_owned(), value.to_vec()).map_err(secret)
    }
    fn remove(&self, key: &str) -> Result<(), SecretError> {
        self.0.remove(key.to_owned()).map_err(secret)
    }
}

struct OsEntropy;

impl Entropy for OsEntropy {
    fn fill(&self, bytes: &mut [u8]) {
        // Predictable proof ids would be worse than stopping, so a failing generator ends the app.
        if getrandom::fill(bytes).is_err() {
            std::process::abort();
        }
    }
}

fn random<const N: usize>() -> Result<[u8; N], FfiError> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(fail)?;
    Ok(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn new_id() -> Result<AccountId, FfiError> {
    Ok(AccountId(format!("acct-{}", hex(&random::<8>()?))))
}

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T, FfiError> {
    serde_json::from_str(json).map_err(|e| fail(format!("{what} is not valid: {e}")))
}

fn json<T: serde::Serialize>(value: &T) -> Result<String, FfiError> {
    serde_json::to_string(value).map_err(fail)
}

fn host_of(address: &str) -> String {
    address
        .split("://")
        .nth(1)
        .unwrap_or(address)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// One sign-in in flight. A person signs in to one account at a time.
enum Pending {
    Bluesky {
        login: Box<PendingLogin>,
        dpop_seed: [u8; 32],
    },
    Mastodon {
        origin: String,
        client_id: String,
        client_secret: String,
        verifier: String,
        state: String,
    },
}

#[derive(uniffi::Object)]
pub struct Kokofeed {
    hub: Hub<NativeTransport, ForeignStore>,
    client: Client<NativeTransport>,
    bluesky_client_id: String,
    redirect_uri: String,
    pending: Mutex<Option<Pending>>,
    /// The certificates a person accepted, and the last one the platform refused, when this app was
    /// built with the pin. None for the constructor that predates it.
    trust: Option<Arc<Mutex<kokofeed_core::TrustFile>>>,
    refused: Option<Arc<kokofeed_core::RefusalLog>>,
}

impl Kokofeed {
    fn oauth(&self) -> OAuthClient {
        OAuthClient {
            client_id: self.bluesky_client_id.clone(),
            redirect_uri: self.redirect_uri.clone(),
        }
    }

    fn take_pending(&self) -> Result<Pending, FfiError> {
        self.pending
            .lock()
            .map_err(|_| fail("the sign-in state is damaged"))?
            .take()
            .ok_or_else(|| fail("no sign-in is waiting"))
    }

    fn keep_pending(&self, next: Pending) -> Result<(), FfiError> {
        *self
            .pending
            .lock()
            .map_err(|_| fail("the sign-in state is damaged"))? = Some(next);
        Ok(())
    }
}

fn jtis() -> impl FnMut() -> String {
    || kokofeed_atproto::new_jti(&random::<16>().unwrap_or([0; 16]))
}

/// A post as plain text, for apps that do not draw the rich text tree yet.
/// The failure text as it may be written to a log: the same sentence, with anything shaped like a
/// credential replaced by `<redacted>`.
///
/// This lives in the core rather than in each client because it is text logic, and because a test
/// in the core runs in the gate on every change instead of needing a device or a network.
#[uniffi::export]
pub fn redacted_for_log(raw: String) -> String {
    kokofeed_core::redacted_for_log(&raw)
}

#[uniffi::export]
pub fn post_plain_text(post: String) -> Result<String, FfiError> {
    let post: Post = parse(&post, "the post")?;
    Ok(post.text.to_plain())
}

#[uniffi::export(async_runtime = "tokio")]
impl Kokofeed {
    /// `bluesky_client_id` and `redirect_uri` are the app's own: the Android or iOS variant of
    /// the metadata file, and its custom-scheme redirect.
    /// The same app, with certificate checking that can be answered by a certificate the person
    /// accepted for one server. `trust_path` is a file in the app's own config directory; it is
    /// readable, removable, and never leaves the device.
    #[uniffi::constructor]
    pub fn with_trust(
        keystore: Arc<dyn Keystore>,
        bluesky_client_id: String,
        redirect_uri: String,
        trust_path: String,
    ) -> Result<Arc<Kokofeed>, FfiError> {
        let pinned =
            kokofeed_core::tls_config(std::path::PathBuf::from(&trust_path)).map_err(fail)?;
        let transport = NativeTransport::with_tls(pinned.config.clone()).map_err(fail)?;
        let app = OAuthClient {
            client_id: bluesky_client_id.clone(),
            redirect_uri: redirect_uri.clone(),
        };
        let hub = Hub::new(
            NativeTransport::with_tls(pinned.config).map_err(fail)?,
            AccountBook::new(ForeignStore(keystore)),
            Arc::new(OsEntropy),
            USER_AGENT,
            app,
        );
        Ok(Arc::new(Kokofeed {
            hub,
            client: Client::new(transport, USER_AGENT),
            bluesky_client_id,
            redirect_uri,
            pending: Mutex::new(None),
            trust: Some(pinned.trust),
            refused: Some(pinned.refused),
        }))
    }

    #[uniffi::constructor]
    pub fn new(
        keystore: Arc<dyn Keystore>,
        bluesky_client_id: String,
        redirect_uri: String,
    ) -> Result<Arc<Kokofeed>, FfiError> {
        let transport = NativeTransport::new().map_err(fail)?;
        let app = OAuthClient {
            client_id: bluesky_client_id.clone(),
            redirect_uri: redirect_uri.clone(),
        };
        let hub = Hub::new(
            NativeTransport::new().map_err(fail)?,
            AccountBook::new(ForeignStore(keystore)),
            Arc::new(OsEntropy),
            USER_AGENT,
            app,
        );
        Ok(Arc::new(Kokofeed {
            hub,
            client: Client::new(transport, USER_AGENT),
            bluesky_client_id,
            redirect_uri,
            pending: Mutex::new(None),
            trust: None,
            refused: None,
        }))
    }

    /// The signed-in accounts as JSON, without their secrets.
    pub fn accounts(&self) -> Result<String, FfiError> {
        json(&self.hub.book().list().map_err(fail)?)
    }

    pub fn remove_account(&self, id: String) -> Result<(), FfiError> {
        self.hub.book().remove(&AccountId(id)).map_err(fail)
    }

    /// Start a Bluesky sign-in. Returns the address to open in the system browser.
    pub async fn begin_bluesky(&self, handle: String) -> Result<String, FfiError> {
        let seed = random::<32>()?;
        let key = DpopKey::from_random(&seed).map_err(fail)?;
        let login_random = LoginRandom {
            pkce_verifier: random::<32>()?,
            state: random::<16>()?,
        };
        let (url, login) = kokofeed_atproto::begin_login(
            &self.client,
            &self.oauth(),
            &handle,
            &key,
            &login_random,
            &mut jtis(),
        )
        .await
        .map_err(fail)?;
        self.keep_pending(Pending::Bluesky {
            login: Box::new(login),
            dpop_seed: seed,
        })?;
        Ok(url)
    }

    /// Finish a Bluesky sign-in from the address the browser came back to. Saves the account and
    /// returns it as JSON.
    pub async fn finish_bluesky(&self, callback_url: String) -> Result<String, FfiError> {
        let Pending::Bluesky { login, dpop_seed } = self.take_pending()? else {
            return Err(fail("the waiting sign-in is not for Bluesky"));
        };
        let key = DpopKey::from_random(&dpop_seed).map_err(fail)?;
        let session = kokofeed_atproto::finish_login(
            &self.client,
            &self.oauth(),
            &login,
            &callback_url,
            &key,
            &mut jtis(),
        )
        .await
        .map_err(fail)?;
        let account = Account {
            id: new_id()?,
            network: Network::Bluesky,
            server: host_of(&session.pds),
            handle: session
                .handle
                .clone()
                .unwrap_or_else(|| session.did.clone()),
            remote_id: RemoteId(session.did.clone()),
            display_name: None,
            avatar_url: None,
            state: SessionState::Active,
        };
        let credentials = Credentials::Bluesky {
            session: Box::new(session),
            dpop_key: key.private_bytes(),
        };
        self.hub
            .book()
            .add(account.clone(), credentials)
            .map_err(fail)?;
        json(&account)
    }

    /// Start a Mastodon sign-in on one instance. Returns the address to open in the browser.
    pub async fn begin_mastodon(&self, instance: String) -> Result<String, FfiError> {
        let origin = kokofeed_http::origin_from_input(&instance).map_err(fail)?;
        let creds = kokofeed_mastodon::register_app(
            &self.client,
            &origin,
            "Kokofeed",
            &self.redirect_uri,
            WEBSITE,
        )
        .await
        .map_err(fail)?;
        let pkce = kokofeed_mastodon::Pkce::from_random(&random::<32>()?);
        let state = kokofeed_mastodon::state_from_random(&random::<16>()?);
        let url =
            kokofeed_mastodon::authorize_url(&origin, &creds, &self.redirect_uri, &state, &pkce)
                .map_err(fail)?;
        self.keep_pending(Pending::Mastodon {
            origin: origin.as_str().to_owned(),
            client_id: creds.client_id,
            client_secret: creds.client_secret,
            verifier: pkce.verifier,
            state,
        })?;
        Ok(url)
    }

    /// Finish a Mastodon sign-in. Saves the account and returns it as JSON.
    pub async fn finish_mastodon(&self, callback_url: String) -> Result<String, FfiError> {
        let Pending::Mastodon {
            origin,
            client_id,
            client_secret,
            verifier,
            state,
        } = self.take_pending()?
        else {
            return Err(fail("the waiting sign-in is not for Mastodon"));
        };
        let origin = kokofeed_http::origin_from_input(&origin).map_err(fail)?;
        let code = kokofeed_mastodon::parse_callback(&callback_url, &state).map_err(fail)?;
        let creds = kokofeed_mastodon::AppCredentials {
            client_id,
            client_secret,
        };
        let pkce = kokofeed_mastodon::Pkce::from_verifier(verifier);
        let token = kokofeed_mastodon::exchange_code(
            &self.client,
            &origin,
            &creds,
            &self.redirect_uri,
            &code,
            &pkce,
        )
        .await
        .map_err(fail)?;
        let id = new_id()?;
        let api = kokofeed_mastodon::MastodonApi::new(
            Client::new(NativeTransport::new().map_err(fail)?, USER_AGENT),
            origin.clone(),
            id.clone(),
            token.access_token.clone(),
        )
        .map_err(fail)?;
        let profile = api.verify_credentials().await.map_err(fail)?;
        let account = Account {
            id,
            network: Network::Mastodon,
            server: origin.host_str().unwrap_or_default().to_owned(),
            handle: profile.handle,
            remote_id: profile.remote_id,
            display_name: profile.display_name,
            avatar_url: profile.avatar_url,
            state: SessionState::Active,
        };
        let credentials = Credentials::Mastodon {
            origin: origin.as_str().trim_end_matches('/').to_owned(),
            client_id: creds.client_id,
            client_secret: creds.client_secret,
            access_token: token.access_token,
            scope: token.scope,
        };
        self.hub
            .book()
            .add(account.clone(), credentials)
            .map_err(fail)?;
        json(&account)
    }

    /// One page of one feed. `kind` is a `FeedKind` as JSON, for example `{"kind":"home"}`.
    pub async fn feed(
        &self,
        account: String,
        kind: String,
        cursor: Option<String>,
    ) -> Result<String, FfiError> {
        let kind: FeedKind = parse(&kind, "the feed")?;
        let page = self
            .hub
            .fetch(&AccountId(account), &kind, cursor.as_deref())
            .await
            .map_err(fail)?;
        json(&page)
    }

    /// The core's own build id: the commit it was built from, with -dirty when that tree had
    /// changes. A screen can show it beside the app's own, so a stale core under fresh UI is
    /// visible to the person holding the phone rather than only in a build log.
    pub fn core_build_id(&self) -> String {
        option_env!("KOKOFEED_CORE_BUILD_ID")
            .unwrap_or("unknown")
            .to_owned()
    }

    /// Every active account's home feed merged. `cursors` is the JSON the last call returned,
    /// or empty for the first page.
    pub async fn home(&self, cursors: String) -> Result<String, FfiError> {
        let cursors: HashMap<AccountId, String> = if cursors.is_empty() {
            HashMap::new()
        } else {
            parse(&cursors, "the cursors")?
        };
        let home = self.hub.home_unified(&cursors).await.map_err(fail)?;
        let items: Vec<_> = home
            .page
            .items
            .iter()
            .map(|i| serde_json::json!({ "account": i.account, "post": i.post }))
            .collect();
        let failures: Vec<_> = home
            .failures
            .iter()
            .map(|(id, e)| serde_json::json!({ "account": id, "message": e.to_string() }))
            .collect();
        Ok(serde_json::json!({
            "items": items,
            "cursors": home.cursors,
            "failures": failures,
        })
        .to_string())
    }

    pub async fn thread(&self, account: String, post: String) -> Result<String, FfiError> {
        let post: Post = parse(&post, "the post")?;
        let thread = self
            .hub
            .thread(&AccountId(account), &post)
            .await
            .map_err(fail)?;
        json(&thread)
    }

    pub async fn notifications(
        &self,
        account: String,
        cursor: Option<String>,
    ) -> Result<String, FfiError> {
        let (items, next) = self
            .hub
            .notifications(&AccountId(account), cursor.as_deref())
            .await
            .map_err(fail)?;
        Ok(serde_json::json!({ "items": items, "cursor": next }).to_string())
    }

    /// `reply_to` is a post as JSON, or empty. `content_warning` is empty for none. Returns the
    /// new post's id.
    pub async fn publish(
        &self,
        account: String,
        text: String,
        reply_to: String,
        content_warning: String,
    ) -> Result<String, FfiError> {
        let reply_to: Option<Post> = if reply_to.is_empty() {
            None
        } else {
            Some(parse(&reply_to, "the post being answered")?)
        };
        let out = Outgoing {
            text,
            reply_to,
            content_warning: (!content_warning.is_empty()).then_some(content_warning),
            idempotency_key: hex(&random::<16>()?),
        };
        self.hub
            .publish(&AccountId(account), &out)
            .await
            .map_err(fail)
    }

    /// `action` is one of `like`, `unlike`, `boost`, `unboost`. Returns the post as it now is.
    pub async fn interact(
        &self,
        account: String,
        post: String,
        action: String,
    ) -> Result<String, FfiError> {
        let post: Post = parse(&post, "the post")?;
        let action = match action.as_str() {
            "like" => Interaction::Like,
            "unlike" => Interaction::Unlike,
            "boost" => Interaction::Boost,
            "unboost" => Interaction::Unboost,
            other => return Err(fail(format!("unknown action: {other}"))),
        };
        let updated = self
            .hub
            .interact(&AccountId(account), &post, action)
            .await
            .map_err(fail)?;
        json(&updated)
    }

    /// Search people and posts: `{"people", "posts", "hashtags", "cursor"}`.
    pub async fn search(
        &self,
        account: String,
        query: String,
        cursor: Option<String>,
    ) -> Result<String, FfiError> {
        let page = self
            .hub
            .search(&AccountId(account), &query, cursor.as_deref())
            .await
            .map_err(fail)?;
        Ok(serde_json::json!({
            "people": page.people,
            "posts": page.posts,
            "hashtags": page.hashtags,
            "cursor": page.cursor,
        })
        .to_string())
    }

    /// A person's profile, looked up fresh. `network` is `bluesky` or `mastodon`.
    pub async fn profile(
        &self,
        account: String,
        network: String,
        who: String,
    ) -> Result<String, FfiError> {
        let network = match network.as_str() {
            "bluesky" => Network::Bluesky,
            "mastodon" => Network::Mastodon,
            other => return Err(fail(format!("unknown network: {other}"))),
        };
        let profile = self
            .hub
            .profile(&AccountId(account), network, &RemoteId(who))
            .await
            .map_err(fail)?;
        json(&profile)
    }

    /// `action` is one of `follow`, `unfollow`, `mute`, `unmute`, `block`, `unblock`. Returns the
    /// new relationship as JSON.
    pub async fn relate(
        &self,
        account: String,
        profile: String,
        action: String,
    ) -> Result<String, FfiError> {
        use kokofeed_core::Relation;
        let profile: kokofeed_model::Profile = parse(&profile, "the person")?;
        let action = match action.as_str() {
            "follow" => Relation::Follow,
            "unfollow" => Relation::Unfollow,
            "mute" => Relation::Mute,
            "unmute" => Relation::Unmute,
            "block" => Relation::Block,
            "unblock" => Relation::Unblock,
            other => return Err(fail(format!("unknown action: {other}"))),
        };
        let viewer = self
            .hub
            .relate(&AccountId(account), &profile, action)
            .await
            .map_err(fail)?;
        json(&viewer)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);

    impl Keystore for Memory {
        fn get(&self, key: String) -> Result<Option<Vec<u8>>, FfiError> {
            Ok(self.0.lock().unwrap().get(&key).cloned())
        }
        fn set(&self, key: String, value: Vec<u8>) -> Result<(), FfiError> {
            self.0.lock().unwrap().insert(key, value);
            Ok(())
        }
        fn remove(&self, key: String) -> Result<(), FfiError> {
            self.0.lock().unwrap().remove(&key);
            Ok(())
        }
    }

    fn app() -> Arc<Kokofeed> {
        Kokofeed::new(
            Arc::new(Memory::default()),
            "https://example.test/client.json".to_owned(),
            "dev.pages.kokofeed:/oauth/callback".to_owned(),
        )
        .unwrap()
    }

    #[test]
    fn a_new_app_has_no_accounts() {
        assert_eq!(app().accounts().unwrap(), "[]");
    }

    #[test]
    fn finishing_without_beginning_is_refused() {
        let app = app();
        let err = app.take_pending().err().map(|e| e.to_string());
        assert_eq!(err.as_deref(), Some("no sign-in is waiting"));
    }

    #[test]
    fn the_keystore_adapter_passes_values_through() {
        let store = ForeignStore(Arc::new(Memory::default()));
        store.set("k", b"v").unwrap();
        assert_eq!(store.get("k").unwrap(), Some(b"v".to_vec()));
        store.remove("k").unwrap();
        assert_eq!(store.get("k").unwrap(), None);
    }
}

/// The certificate the platform refused last, in the words a screen shows, or an empty string when
/// nothing has been refused. The print is grouped in fours, which is how a person compares it.
#[uniffi::export]
impl Kokofeed {
    pub fn last_refused(&self) -> String {
        let Some(refused) = self.refused.as_ref() else {
            return String::new();
        };
        let Some(shown) = refused.last() else {
            return String::new();
        };
        serde_json::json!({
            "host": shown.host,
            "subject": shown.subject,
            "issuer": shown.issuer,
            "not_before": shown.not_before,
            "not_after": shown.not_after,
            "fingerprint": shown.fingerprint,
            "grouped": kokofeed_core::grouped(&shown.fingerprint),
        })
        .to_string()
    }

    /// Accept the certificate the platform refused last, for its host. Returns the stored entry as
    /// JSON, or an error when there is nothing to accept.
    pub fn trust_last_refused(&self) -> Result<String, FfiError> {
        let refused = self
            .refused
            .as_ref()
            .and_then(|log| log.last())
            .ok_or_else(|| FfiError::Failed {
                reason: "there is no refused certificate to accept".to_owned(),
            })?;
        let trust = self.trust.as_ref().ok_or_else(|| FfiError::Failed {
            reason: "this build has no place to keep an accepted certificate".to_owned(),
        })?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let build = kokofeed_core::redacted_for_log(&self.core_build_id());
        let mut file = trust.lock().map_err(|_| FfiError::Failed {
            reason: "the accepted certificates could not be read".to_owned(),
        })?;
        let entry = file.trust(&refused, now, &build).map_err(fail)?;
        let stored = serde_json::json!({
            "host": entry.host,
            "port": entry.port,
            "fingerprint": entry.fingerprint,
            "grouped": kokofeed_core::grouped(&entry.fingerprint),
        })
        .to_string();
        Ok(stored)
    }

    /// Every certificate this app holds, as JSON, for a screen that lists them.
    pub fn trusted_certificates(&self) -> String {
        let Some(trust) = self.trust.as_ref() else {
            return "[]".to_owned();
        };
        let Ok(file) = trust.lock() else {
            return "[]".to_owned();
        };
        let listed: Vec<serde_json::Value> = file
            .entries()
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "host": entry.host,
                    "port": entry.port,
                    "subject": entry.subject,
                    "fingerprint": entry.fingerprint,
                    "grouped": kokofeed_core::grouped(&entry.fingerprint),
                    "trusted_at": entry.trusted_at,
                })
            })
            .collect();
        serde_json::Value::Array(listed).to_string()
    }

    /// Forget the certificate stored for this host. True when one was there.
    pub fn forget_certificate(&self, host: String) -> Result<bool, FfiError> {
        let trust = self.trust.as_ref().ok_or_else(|| FfiError::Failed {
            reason: "this build has no accepted certificates to forget".to_owned(),
        })?;
        let mut file = trust.lock().map_err(|_| FfiError::Failed {
            reason: "the accepted certificates could not be read".to_owned(),
        })?;
        let mut removed = false;
        let hosts: Vec<u16> = file
            .entries()
            .iter()
            .filter(|entry| entry.host == host)
            .map(|entry| entry.port)
            .collect();
        for port in hosts {
            if file.forget(&host, port).map_err(fail)? {
                removed = true;
            }
        }
        Ok(removed)
    }
}
