//! The object the web client holds: signed-in accounts, feeds and interactions.
//!
//! Secrets live in memory here. The page asks for them with `dump`, encrypts them and keeps
//! them in IndexedDB, and hands them back to the constructor on the next visit.

use std::collections::HashMap;
use std::sync::Arc;

use kokofeed_atproto::{OAuthClient, Session};
use kokofeed_core::{
    AccountBook, Credentials, Entropy, Hub, Interaction, MemorySecrets, Outgoing, SecretError,
    SecretStore,
};
use kokofeed_http::Client;
use kokofeed_model::{Account, AccountId, FeedKind, Network, Post, RemoteId, SessionState};
use wasm_bindgen::prelude::*;

use crate::{fail, random_bytes, WebTransport, USER_AGENT};

struct Shared(Arc<MemorySecrets>);

impl SecretStore for Shared {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        self.0.set(key, value)
    }
    fn remove(&self, key: &str) -> Result<(), SecretError> {
        self.0.remove(key)
    }
}

/// Secure random bytes from the browser. The constructor checks the generator exists, so a
/// failure here cannot happen in a browser that passed that check.
struct WebEntropy;

impl Entropy for WebEntropy {
    fn fill(&self, bytes: &mut [u8]) {
        if let Ok(random) = random_bytes::<16>() {
            for (slot, value) in bytes.iter_mut().zip(random.iter().cycle()) {
                *slot = *value;
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| JsValue::from_str(&format!("{what} is not valid: {e}")))
}

#[wasm_bindgen]
pub struct Kokofeed {
    secrets: Arc<MemorySecrets>,
    hub: Hub<WebTransport, Shared>,
}

#[wasm_bindgen]
impl Kokofeed {
    /// `saved` is the JSON `dump` returned last time, or an empty string on a first visit.
    #[wasm_bindgen(constructor)]
    pub fn new(
        saved: String,
        bluesky_client_id: String,
        redirect_uri: String,
    ) -> Result<Kokofeed, JsValue> {
        random_bytes::<1>()?;
        let secrets = Arc::new(MemorySecrets::default());
        if !saved.is_empty() {
            let items: HashMap<String, String> = parse(&saved, "the saved accounts")?;
            for (key, value) in items {
                let bytes = decode_hex(&value)
                    .ok_or_else(|| JsValue::from_str("the saved accounts are damaged"))?;
                secrets.set(&key, &bytes).map_err(|e| fail(&e))?;
            }
        }
        let app = OAuthClient {
            client_id: bluesky_client_id,
            redirect_uri,
        };
        let hub = Hub::new(
            WebTransport,
            AccountBook::new(Shared(Arc::clone(&secrets))),
            Arc::new(WebEntropy),
            USER_AGENT,
            app,
        );
        Ok(Kokofeed { secrets, hub })
    }

    /// Everything secret as JSON, for the page to encrypt and store.
    pub fn dump(&self) -> Result<String, JsValue> {
        let mut items = HashMap::new();
        for key in self.secrets.keys().map_err(|e| fail(&e))? {
            if let Some(value) = self.secrets.get(&key).map_err(|e| fail(&e))? {
                items.insert(key, hex(&value));
            }
        }
        serde_json::to_string(&items).map_err(|e| fail(&e))
    }

    /// The signed-in accounts, without their secrets.
    pub fn accounts(&self) -> Result<String, JsValue> {
        let list = self.hub.book().list().map_err(|e| fail(&e))?;
        serde_json::to_string(&list).map_err(|e| fail(&e))
    }

    #[wasm_bindgen(js_name = removeAccount)]
    pub fn remove_account(&self, id: String) -> Result<(), JsValue> {
        self.hub.book().remove(&AccountId(id)).map_err(|e| fail(&e))
    }

    /// Save an account from the JSON `finishBlueskyLogin` answered. Returns the account.
    #[wasm_bindgen(js_name = addBlueskyAccount)]
    pub fn add_bluesky_account(&self, finished: String) -> Result<String, JsValue> {
        #[derive(serde::Deserialize)]
        struct Finished {
            session: Session,
            #[serde(rename = "dpopKey")]
            dpop_key: Vec<u8>,
        }
        let done: Finished = parse(&finished, "the sign-in result")?;
        let server = url_host(&done.session.pds);
        let account = Account {
            id: new_id()?,
            network: Network::Bluesky,
            server,
            handle: done
                .session
                .handle
                .clone()
                .unwrap_or_else(|| done.session.did.clone()),
            remote_id: RemoteId(done.session.did.clone()),
            display_name: None,
            avatar_url: None,
            state: SessionState::Active,
        };
        let credentials = Credentials::Bluesky {
            session: Box::new(done.session),
            dpop_key: done.dpop_key,
        };
        self.hub
            .book()
            .add(account.clone(), credentials)
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&account).map_err(|e| fail(&e))
    }

    /// Save an account from `beginMastodonLogin`'s answer and `finishMastodonLogin`'s token,
    /// after reading the profile once to learn its handle. Returns the account.
    #[wasm_bindgen(js_name = addMastodonAccount)]
    pub async fn add_mastodon_account(
        &self,
        begun: String,
        token: String,
    ) -> Result<String, JsValue> {
        #[derive(serde::Deserialize)]
        struct Begun {
            origin: String,
            #[serde(rename = "clientId")]
            client_id: String,
            #[serde(rename = "clientSecret")]
            client_secret: String,
        }
        #[derive(serde::Deserialize)]
        struct Token {
            #[serde(rename = "accessToken")]
            access_token: String,
            scope: String,
        }
        let begun: Begun = parse(&begun, "the sign-in")?;
        let token: Token = parse(&token, "the token")?;
        let origin = kokofeed_http::origin_from_input(&begun.origin).map_err(|e| fail(&e))?;
        let id = new_id()?;
        let api = kokofeed_mastodon::MastodonApi::new(
            Client::new(WebTransport, USER_AGENT),
            origin.clone(),
            id.clone(),
            token.access_token.clone(),
        )
        .map_err(|e| fail(&e))?;
        let profile = api.verify_credentials().await.map_err(|e| fail(&e))?;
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
            client_id: begun.client_id,
            client_secret: begun.client_secret,
            access_token: token.access_token,
            scope: token.scope,
        };
        self.hub
            .book()
            .add(account.clone(), credentials)
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&account).map_err(|e| fail(&e))
    }

    /// One page of one feed. `kind` is a `FeedKind` as JSON, for example `{"kind":"home"}`.
    pub async fn feed(
        &self,
        account: String,
        kind: String,
        cursor: Option<String>,
    ) -> Result<String, JsValue> {
        let kind: FeedKind = parse(&kind, "the feed")?;
        let page = self
            .hub
            .fetch(&AccountId(account), &kind, cursor.as_deref())
            .await
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&page).map_err(|e| fail(&e))
    }

    /// Every active account's home feed merged. `cursors` is the JSON map the last call returned,
    /// or an empty string for the first page.
    pub async fn home(&self, cursors: String) -> Result<String, JsValue> {
        let cursors: HashMap<AccountId, String> = if cursors.is_empty() {
            HashMap::new()
        } else {
            parse(&cursors, "the cursors")?
        };
        let home = self
            .hub
            .home_unified(&cursors)
            .await
            .map_err(|e| fail(&e))?;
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

    /// A post with its ancestors and replies, as JSON.
    pub async fn thread(&self, account: String, post: String) -> Result<String, JsValue> {
        let post: Post = parse(&post, "the post")?;
        let thread = self
            .hub
            .thread(&AccountId(account), &post)
            .await
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&thread).map_err(|e| fail(&e))
    }

    /// One page of notifications as JSON: `{"items", "cursor"}`.
    pub async fn notifications(
        &self,
        account: String,
        cursor: Option<String>,
    ) -> Result<String, JsValue> {
        let (items, next) = self
            .hub
            .notifications(&AccountId(account), cursor.as_deref())
            .await
            .map_err(|e| fail(&e))?;
        Ok(serde_json::json!({ "items": items, "cursor": next }).to_string())
    }

    /// Publish a post. `reply_to` is a post as JSON, or empty. `content_warning` is empty for
    /// none. Returns the new post's id.
    pub async fn publish(
        &self,
        account: String,
        text: String,
        reply_to: String,
        content_warning: String,
    ) -> Result<String, JsValue> {
        let reply_to: Option<Post> = if reply_to.is_empty() {
            None
        } else {
            Some(parse(&reply_to, "the post being answered")?)
        };
        let out = Outgoing {
            text,
            reply_to,
            content_warning: (!content_warning.is_empty()).then_some(content_warning),
            idempotency_key: hex(&random_bytes::<16>()?),
        };
        self.hub
            .publish(&AccountId(account), &out)
            .await
            .map_err(|e| fail(&e))
    }

    /// `action` is one of `like`, `unlike`, `boost`, `unboost`. Returns the post as it now is.
    pub async fn interact(
        &self,
        account: String,
        post: String,
        action: String,
    ) -> Result<String, JsValue> {
        let post: Post = parse(&post, "the post")?;
        let action = match action.as_str() {
            "like" => Interaction::Like,
            "unlike" => Interaction::Unlike,
            "boost" => Interaction::Boost,
            "unboost" => Interaction::Unboost,
            other => return Err(JsValue::from_str(&format!("unknown action: {other}"))),
        };
        let updated = self
            .hub
            .interact(&AccountId(account), &post, action)
            .await
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&updated).map_err(|e| fail(&e))
    }

    /// Search people and posts: `{"people", "posts", "hashtags", "cursor"}`.
    pub async fn search(
        &self,
        account: String,
        query: String,
        cursor: Option<String>,
    ) -> Result<String, JsValue> {
        let page = self
            .hub
            .search(&AccountId(account), &query, cursor.as_deref())
            .await
            .map_err(|e| fail(&e))?;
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
    ) -> Result<String, JsValue> {
        let network = parse_network(&network)?;
        let profile = self
            .hub
            .profile(&AccountId(account), network, &RemoteId(who))
            .await
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&profile).map_err(|e| fail(&e))
    }

    /// `action` is one of `follow`, `unfollow`, `mute`, `unmute`, `block`, `unblock`. Returns
    /// the new relationship as JSON.
    pub async fn relate(
        &self,
        account: String,
        profile: String,
        action: String,
    ) -> Result<String, JsValue> {
        let profile: kokofeed_model::Profile = parse(&profile, "the person")?;
        let action = parse_relation(&action).map_err(|e| JsValue::from_str(&e))?;
        let viewer = self
            .hub
            .relate(&AccountId(account), &profile, action)
            .await
            .map_err(|e| fail(&e))?;
        serde_json::to_string(&viewer).map_err(|e| fail(&e))
    }
}

fn parse_network(name: &str) -> Result<Network, JsValue> {
    match name {
        "bluesky" => Ok(Network::Bluesky),
        "mastodon" => Ok(Network::Mastodon),
        other => Err(JsValue::from_str(&format!("unknown network: {other}"))),
    }
}

fn parse_relation(name: &str) -> Result<kokofeed_core::Relation, String> {
    use kokofeed_core::Relation;
    match name {
        "follow" => Ok(Relation::Follow),
        "unfollow" => Ok(Relation::Unfollow),
        "mute" => Ok(Relation::Mute),
        "unmute" => Ok(Relation::Unmute),
        "block" => Ok(Relation::Block),
        "unblock" => Ok(Relation::Unblock),
        other => Err(format!("unknown action: {other}")),
    }
}

fn new_id() -> Result<AccountId, JsValue> {
    Ok(AccountId(format!("acct-{}", hex(&random_bytes::<8>()?))))
}

fn url_host(address: &str) -> String {
    address
        .split("://")
        .nth(1)
        .unwrap_or(address)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}
