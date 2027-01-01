use std::collections::HashMap;
use std::sync::Arc;

use kokofeed_atproto::{
    new_jti, AtprotoError, AuthedClient, BlueskyApi, DpopKey, Draft, OAuthClient, Session,
};
use kokofeed_http::{Client, Transport};
use kokofeed_mastodon::{MastodonApi, MastodonError, NewPost};
use kokofeed_model::{
    Account, AccountId, FeedKind, FeedPage, Network, Notification, Post, Profile, ReplyRef,
    SessionState, Thread,
};
use url::Url;

use crate::accounts::{AccountBook, CoreError, Credentials};
use crate::merge::{merge_home, MergedPage};
use crate::secrets::SecretStore;

const PAGE_SIZE: u8 = 40;

/// Randomness from the operating system. Each platform supplies its own.
pub trait Entropy: Send + Sync {
    fn fill(&self, bytes: &mut [u8]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interaction {
    Like,
    Unlike,
    Boost,
    Unboost,
}

/// A post to publish as one account.
#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    pub text: String,
    /// The post being answered, as the timeline showed it.
    pub reply_to: Option<Post>,
    /// Mastodon only. Bluesky has no content warning field, so this is refused there.
    pub content_warning: Option<String>,
    /// Makes a retry after a lost answer safe on Mastodon. Use the outbox item id.
    pub idempotency_key: String,
}

/// The merged home timeline and what went wrong for the accounts that did not answer.
#[derive(Debug)]
pub struct UnifiedHome {
    pub page: MergedPage,
    /// Where to continue for each account that has older posts.
    pub cursors: HashMap<AccountId, String>,
    pub failures: Vec<(AccountId, CoreError)>,
}

/// Talks to every signed-in account through one shared transport.
pub struct Hub<T: Transport, S: SecretStore + 'static> {
    transport: Arc<T>,
    book: Arc<AccountBook<S>>,
    entropy: Arc<dyn Entropy>,
    user_agent: String,
    bluesky_app: OAuthClient,
}

impl<T: Transport, S: SecretStore + 'static> Hub<T, S> {
    pub fn new(
        transport: T,
        book: AccountBook<S>,
        entropy: Arc<dyn Entropy>,
        user_agent: &str,
        bluesky_app: OAuthClient,
    ) -> Hub<T, S> {
        Hub {
            transport: Arc::new(transport),
            book: Arc::new(book),
            entropy,
            user_agent: user_agent.to_owned(),
            bluesky_app,
        }
    }

    pub fn book(&self) -> &AccountBook<S> {
        &self.book
    }

    fn client(&self) -> Client<Arc<T>> {
        Client::new(Arc::clone(&self.transport), &self.user_agent)
    }

    pub(crate) fn bluesky(
        &self,
        id: &AccountId,
        session: Session,
        key: &[u8],
    ) -> Result<AuthedClient<Arc<T>>, CoreError> {
        let dpop = DpopKey::from_saved(key).map_err(CoreError::Bluesky)?;
        let book = Arc::clone(&self.book);
        let account = id.clone();
        let saved_key = key.to_vec();
        let entropy = Arc::clone(&self.entropy);
        Ok(AuthedClient::new(
            self.client(),
            self.bluesky_app.clone(),
            dpop,
            session,
            Box::new(move || {
                let mut bytes = [0u8; 16];
                entropy.fill(&mut bytes);
                new_jti(&bytes)
            }),
            Box::new(move |fresh: &Session| {
                book.update_credentials(
                    &account,
                    Credentials::Bluesky {
                        session: Box::new(fresh.clone()),
                        dpop_key: saved_key.clone(),
                    },
                )
                .map_err(|e| e.to_string())
            }),
        ))
    }

    /// A sign-in the server has ended is marked so the interface can ask for a new one.
    pub(crate) fn note_failure(&self, id: &AccountId, error: &CoreError) {
        let ended = matches!(
            error,
            CoreError::Bluesky(AtprotoError::SessionEnded)
                | CoreError::Mastodon(MastodonError::SessionEnded)
        );
        if ended {
            // The error itself is what the caller sees; a second failure here adds nothing.
            let _ = self.book.set_state(id, SessionState::Expired);
        }
    }

    /// One page of one feed for one account.
    pub async fn fetch(
        &self,
        id: &AccountId,
        kind: &FeedKind,
        cursor: Option<&str>,
    ) -> Result<FeedPage, CoreError> {
        let result = self.fetch_inner(id, kind, cursor).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn fetch_inner(
        &self,
        id: &AccountId,
        kind: &FeedKind,
        cursor: Option<&str>,
    ) -> Result<FeedPage, CoreError> {
        match self.book.credentials(id)? {
            Credentials::Mastodon {
                origin,
                access_token,
                ..
            } => {
                let api = self.mastodon(id, &origin, access_token)?;
                Ok(api.timeline(kind, cursor, PAGE_SIZE).await?)
            }
            Credentials::Bluesky { session, dpop_key } => {
                let did = session.did.clone();
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                Ok(match kind {
                    FeedKind::Home => api.timeline(cursor).await?,
                    FeedKind::CustomFeed { uri } => api.custom_feed(&uri.0, cursor).await?,
                    FeedKind::List { id } => api.list_feed(&id.0, cursor).await?,
                    FeedKind::Profile { id, view } => api.author_feed(&id.0, *view, cursor).await?,
                    FeedKind::Likes => api.likes(&did, cursor).await?,
                    FeedKind::Hashtag { tag } => {
                        api.search_posts(&format!("#{tag}"), cursor).await?
                    }
                    FeedKind::Local | FeedKind::Federated | FeedKind::Bookmarks => {
                        return Err(CoreError::Unsupported(
                            "that feed does not exist on Bluesky",
                        ))
                    }
                })
            }
        }
    }

    pub(crate) fn mastodon(
        &self,
        id: &AccountId,
        origin: &str,
        token: String,
    ) -> Result<MastodonApi<Arc<T>>, CoreError> {
        let origin = Url::parse(origin)
            .map_err(|_| CoreError::Corrupt("saved instance address".to_owned()))?;
        Ok(MastodonApi::new(self.client(), origin, id.clone(), token)?)
    }

    /// Every active account's home feed in one list. An account that fails is reported next
    /// to the rest instead of hiding the whole timeline.
    pub async fn home_unified(
        &self,
        cursors: &HashMap<AccountId, String>,
    ) -> Result<UnifiedHome, CoreError> {
        let accounts: Vec<Account> = self
            .book
            .list()?
            .into_iter()
            .filter(|a| a.state == SessionState::Active)
            .collect();
        let mut pages = Vec::new();
        let mut next = HashMap::new();
        let mut failures = Vec::new();
        for account in accounts {
            let cursor = cursors.get(&account.id).map(String::as_str);
            match self.fetch(&account.id, &FeedKind::Home, cursor).await {
                Ok(page) => {
                    if let Some(c) = &page.next_cursor {
                        next.insert(account.id.clone(), c.clone());
                    }
                    pages.push((account.id, page));
                }
                Err(e) => failures.push((account.id, e)),
            }
        }
        Ok(UnifiedHome {
            page: merge_home(pages),
            cursors: next,
            failures,
        })
    }

    /// Like, unlike, boost or unboost a post as one account. Returns the post as it now stands.
    pub async fn interact(
        &self,
        id: &AccountId,
        post: &Post,
        action: Interaction,
    ) -> Result<Post, CoreError> {
        let result = self.interact_inner(id, post, action).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn interact_inner(
        &self,
        id: &AccountId,
        post: &Post,
        action: Interaction,
    ) -> Result<Post, CoreError> {
        match (self.book.credentials(id)?, post.network) {
            (
                Credentials::Mastodon {
                    origin,
                    access_token,
                    ..
                },
                Network::Mastodon,
            ) => {
                let api = self.mastodon(id, &origin, access_token)?;
                Ok(match action {
                    Interaction::Like => api.set_liked(&post.id, true).await?,
                    Interaction::Unlike => api.set_liked(&post.id, false).await?,
                    Interaction::Boost => api.set_boosted(&post.id, true).await?,
                    Interaction::Unboost => api.set_boosted(&post.id, false).await?,
                })
            }
            (Credentials::Bluesky { session, dpop_key }, Network::Bluesky) => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                let mut updated = post.clone();
                match action {
                    Interaction::Like => {
                        let record = api.like(post).await?;
                        updated.viewer.liked = true;
                        updated.viewer.like_record = Some(record.uri);
                        updated.counts.likes = post.counts.likes.saturating_add(1);
                    }
                    Interaction::Boost => {
                        let record = api.repost(post).await?;
                        updated.viewer.boosted = true;
                        updated.viewer.boost_record = Some(record.uri);
                        updated.counts.boosts = post.counts.boosts.saturating_add(1);
                    }
                    Interaction::Unlike => {
                        let record = post
                            .viewer
                            .like_record
                            .as_ref()
                            .ok_or(CoreError::MissingRecord)?;
                        api.delete_record(record).await?;
                        updated.viewer.liked = false;
                        updated.viewer.like_record = None;
                        updated.counts.likes = post.counts.likes.saturating_sub(1);
                    }
                    Interaction::Unboost => {
                        let record = post
                            .viewer
                            .boost_record
                            .as_ref()
                            .ok_or(CoreError::MissingRecord)?;
                        api.delete_record(record).await?;
                        updated.viewer.boosted = false;
                        updated.viewer.boost_record = None;
                        updated.counts.boosts = post.counts.boosts.saturating_sub(1);
                    }
                }
                Ok(updated)
            }
            _ => Err(CoreError::Unsupported(
                "this post belongs to a different network than the account",
            )),
        }
    }

    /// A post with the posts above it and the replies below it.
    pub async fn thread(&self, id: &AccountId, post: &Post) -> Result<Thread, CoreError> {
        let result = self.thread_inner(id, post).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn thread_inner(&self, id: &AccountId, post: &Post) -> Result<Thread, CoreError> {
        match (self.book.credentials(id)?, post.network) {
            (
                Credentials::Mastodon {
                    origin,
                    access_token,
                    ..
                },
                Network::Mastodon,
            ) => {
                let api = self.mastodon(id, &origin, access_token)?;
                Ok(api.thread(&post.id).await?)
            }
            (Credentials::Bluesky { session, dpop_key }, Network::Bluesky) => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                Ok(api.thread(&post.id.0).await?)
            }
            _ => Err(CoreError::Unsupported(
                "this post belongs to a different network than the account",
            )),
        }
    }

    /// One page of the accounts who liked a post, and the cursor for the next page.
    pub async fn liked_by(
        &self,
        id: &AccountId,
        post: &Post,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), CoreError> {
        let result = self.liked_by_inner(id, post, cursor).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn liked_by_inner(
        &self,
        id: &AccountId,
        post: &Post,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), CoreError> {
        match (self.book.credentials(id)?, post.network) {
            (
                Credentials::Mastodon {
                    origin,
                    access_token,
                    ..
                },
                Network::Mastodon,
            ) => {
                let api = self.mastodon(id, &origin, access_token)?;
                Ok(api.favourited_by(&post.id, cursor).await?)
            }
            (Credentials::Bluesky { session, dpop_key }, Network::Bluesky) => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                Ok(api.liked_by(&post.id.0, cursor).await?)
            }
            _ => Err(CoreError::Unsupported(
                "this post belongs to a different network than the account",
            )),
        }
    }

    /// One page of an account's notifications and the cursor for the next page.
    pub async fn notifications(
        &self,
        id: &AccountId,
        cursor: Option<&str>,
    ) -> Result<(Vec<Notification>, Option<String>), CoreError> {
        let result = self.notifications_inner(id, cursor).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn notifications_inner(
        &self,
        id: &AccountId,
        cursor: Option<&str>,
    ) -> Result<(Vec<Notification>, Option<String>), CoreError> {
        match self.book.credentials(id)? {
            Credentials::Mastodon {
                origin,
                access_token,
                ..
            } => {
                let api = self.mastodon(id, &origin, access_token)?;
                Ok(api.notifications(cursor, PAGE_SIZE).await?)
            }
            Credentials::Bluesky { session, dpop_key } => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                Ok(api.notifications(cursor).await?)
            }
        }
    }

    /// Publish a post as one account. Returns the new post's id: the record address on Bluesky,
    /// the status id on Mastodon.
    pub async fn publish(&self, id: &AccountId, out: &Outgoing) -> Result<String, CoreError> {
        let result = self.publish_inner(id, out).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn publish_inner(&self, id: &AccountId, out: &Outgoing) -> Result<String, CoreError> {
        match self.book.credentials(id)? {
            Credentials::Mastodon {
                origin,
                access_token,
                ..
            } => {
                let api = self.mastodon(id, &origin, access_token)?;
                let post = NewPost {
                    text: out.text.clone(),
                    content_warning: out.content_warning.clone(),
                    reply_to: out.reply_to.as_ref().map(|p| p.id.clone()),
                    ..NewPost::default()
                };
                Ok(api.publish(&post, &out.idempotency_key).await?.id.0)
            }
            Credentials::Bluesky { session, dpop_key } => {
                if out.content_warning.is_some() {
                    return Err(CoreError::Unsupported(
                        "Bluesky posts have no content warning",
                    ));
                }
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                let draft = Draft {
                    text: out.text.clone(),
                    reply: out.reply_to.as_ref().map(bluesky_reply),
                    ..Draft::default()
                };
                Ok(api.create_post(&draft).await?.uri)
            }
        }
    }
}

/// Bluesky replies name both the parent and the thread root.
fn bluesky_reply(parent: &Post) -> ReplyRef {
    match &parent.reply {
        Some(r) => ReplyRef {
            parent: parent.id.clone(),
            parent_cid: parent.cid.clone(),
            root: r.root.clone(),
            root_cid: r.root_cid.clone(),
        },
        None => ReplyRef {
            parent: parent.id.clone(),
            parent_cid: parent.cid.clone(),
            root: parent.id.clone(),
            root_cid: parent.cid.clone(),
        },
    }
}
