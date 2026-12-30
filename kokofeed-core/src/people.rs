//! Search, profiles and the follow, mute and block calls, for either network.

use kokofeed_atproto::BlueskyApi;
use kokofeed_http::Transport;
use kokofeed_mastodon::SearchKind;
use kokofeed_model::{AccountId, Network, Post, Profile, ProfileViewer, RemoteId};

use crate::accounts::{CoreError, Credentials};
use crate::hub::Hub;
use crate::secrets::SecretStore;

const PAGE: u8 = 20;

/// One page of search answers. Bluesky only lists people on the first page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchPage {
    pub people: Vec<Profile>,
    pub posts: Vec<Post>,
    pub hashtags: Vec<String>,
    pub cursor: Option<String>,
}

/// What to do to another person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Follow,
    Unfollow,
    Mute,
    Unmute,
    Block,
    Unblock,
}

impl<T: Transport, S: SecretStore + 'static> Hub<T, S> {
    /// Search people and posts. `cursor` is the one the last page returned.
    pub async fn search(
        &self,
        id: &AccountId,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<SearchPage, CoreError> {
        let result = self.search_inner(id, query, cursor).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn search_inner(
        &self,
        id: &AccountId,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<SearchPage, CoreError> {
        match self.book().credentials(id)? {
            Credentials::Mastodon {
                origin,
                access_token,
                ..
            } => {
                let offset = match cursor {
                    Some(c) => c
                        .parse::<u32>()
                        .map_err(|_| CoreError::Corrupt("search cursor".to_owned()))?,
                    None => 0,
                };
                let api = self.mastodon(id, &origin, access_token)?;
                let found = api
                    .search(query, SearchKind::All, true, PAGE, offset)
                    .await?;
                let next =
                    (!found.posts.is_empty()).then(|| (offset + u32::from(PAGE)).to_string());
                Ok(SearchPage {
                    people: found.accounts,
                    posts: found.posts,
                    hashtags: found.hashtags,
                    cursor: next,
                })
            }
            Credentials::Bluesky { session, dpop_key } => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                let people = if cursor.is_none() {
                    api.search_profiles(query, None).await?.0
                } else {
                    Vec::new()
                };
                let posts = api.search_posts(query, cursor).await?;
                Ok(SearchPage {
                    people,
                    posts: posts.posts,
                    hashtags: Vec::new(),
                    cursor: posts.next_cursor,
                })
            }
        }
    }

    /// A person's profile, looked up fresh. `who` is their id on `network`.
    pub async fn profile(
        &self,
        id: &AccountId,
        network: Network,
        who: &RemoteId,
    ) -> Result<Profile, CoreError> {
        let result = self.profile_inner(id, network, who).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn profile_inner(
        &self,
        id: &AccountId,
        network: Network,
        who: &RemoteId,
    ) -> Result<Profile, CoreError> {
        match (self.book().credentials(id)?, network) {
            (
                Credentials::Mastodon {
                    origin,
                    access_token,
                    ..
                },
                Network::Mastodon,
            ) => {
                let api = self.mastodon(id, &origin, access_token)?;
                let mut profile = api.account(who).await?;
                // A Mastodon account answer carries no relationship, so a profile opened for
                // someone this account already follows would put the button back to "follow".
                // The relationship is a second answer and it is the one the button should read.
                // If it cannot be read the profile still opens; the button then shows what the
                // account answer alone says, which is the old behaviour rather than an error.
                if let Ok(found) = api.relationships(std::slice::from_ref(who)).await {
                    if let Some((_, viewer)) = found.into_iter().next() {
                        profile.viewer = viewer;
                    }
                }
                Ok(profile)
            }
            (Credentials::Bluesky { session, dpop_key }, Network::Bluesky) => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                Ok(BlueskyApi::new(&client, id.clone()).profile(&who.0).await?)
            }
            _ => Err(CoreError::Unsupported(
                "this person belongs to a different network than the account",
            )),
        }
    }

    /// Follow, mute or block someone, or undo it. Answers how the account now relates to them.
    pub async fn relate(
        &self,
        id: &AccountId,
        target: &Profile,
        action: Relation,
    ) -> Result<ProfileViewer, CoreError> {
        let result = self.relate_inner(id, target, action).await;
        if let Err(e) = &result {
            self.note_failure(id, e);
        }
        result
    }

    async fn relate_inner(
        &self,
        id: &AccountId,
        target: &Profile,
        action: Relation,
    ) -> Result<ProfileViewer, CoreError> {
        match (self.book().credentials(id)?, target.network) {
            (
                Credentials::Mastodon {
                    origin,
                    access_token,
                    ..
                },
                Network::Mastodon,
            ) => {
                let api = self.mastodon(id, &origin, access_token)?;
                let who = &target.remote_id;
                Ok(match action {
                    Relation::Follow => api.set_following(who, true).await?,
                    Relation::Unfollow => api.set_following(who, false).await?,
                    Relation::Mute => api.set_muted(who, true).await?,
                    Relation::Unmute => api.set_muted(who, false).await?,
                    Relation::Block => api.set_blocked(who, true).await?,
                    Relation::Unblock => api.set_blocked(who, false).await?,
                })
            }
            (Credentials::Bluesky { session, dpop_key }, Network::Bluesky) => {
                let client = self.bluesky(id, *session, &dpop_key)?;
                let api = BlueskyApi::new(&client, id.clone());
                let did = target.remote_id.0.as_str();
                match action {
                    Relation::Follow => api.follow(did).await.map(|_| ())?,
                    Relation::Unfollow => api.unfollow(did).await?,
                    Relation::Mute => api.mute(did).await?,
                    Relation::Unmute => api.unmute(did).await?,
                    Relation::Block => api.block(did).await.map(|_| ())?,
                    Relation::Unblock => api.unblock(did).await?,
                }
                Ok(api.profile(did).await?.viewer)
            }
            _ => Err(CoreError::Unsupported(
                "this person belongs to a different network than the account",
            )),
        }
    }
}
