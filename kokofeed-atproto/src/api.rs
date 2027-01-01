//! The Bluesky calls the app makes: feeds, threads, search, notifications, likes, reposts and
//! the social graph. Everything goes through one signed-in [`AuthedClient`].

use std::collections::HashMap;

use kokofeed_http::Transport;
use kokofeed_model::{
    AccountId, FeedPage, Notification, NotificationKind, Post, Profile, ProfileView as ProfileTab,
    RemoteId, Thread, Timestamp,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::AtprotoError;
use crate::mapping::{
    map_feed, map_post, map_profile, map_thread, FeedResponse, PostView, ProfileView,
};
use crate::xrpc::AuthedClient;

/// `getPosts` takes at most this many URIs per call.
const GET_POSTS_MAX: usize = 25;

/// A record the server created: where it lives and its content id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RecordRef {
    pub uri: String,
    pub cid: String,
}

pub struct BlueskyApi<'a, T: Transport> {
    pub(crate) client: &'a AuthedClient<T>,
    account: AccountId,
}

#[derive(Deserialize)]
struct PostsResponse {
    #[serde(default)]
    posts: Vec<PostView>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct ActorsResponse {
    #[serde(default)]
    actors: Vec<ProfileView>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotificationView {
    uri: String,
    author: ProfileView,
    reason: String,
    reason_subject: Option<String>,
    #[serde(default)]
    is_read: bool,
    indexed_at: String,
}

#[derive(Deserialize)]
struct NotificationsResponse {
    #[serde(default)]
    notifications: Vec<NotificationView>,
    cursor: Option<String>,
}

impl<'a, T: Transport> BlueskyApi<'a, T> {
    pub fn new(client: &'a AuthedClient<T>, account: AccountId) -> BlueskyApi<'a, T> {
        BlueskyApi { client, account }
    }

    async fn feed_call(
        &self,
        nsid: &str,
        mut params: Vec<(&str, &str)>,
        cursor: Option<&str>,
    ) -> Result<FeedPage, AtprotoError> {
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let response: FeedResponse = self.client.query(nsid, &params).await?;
        Ok(map_feed(&response))
    }

    /// The following feed.
    pub async fn timeline(&self, cursor: Option<&str>) -> Result<FeedPage, AtprotoError> {
        self.feed_call("app.bsky.feed.getTimeline", vec![("limit", "50")], cursor)
            .await
    }

    /// A custom feed by its generator URI.
    pub async fn custom_feed(
        &self,
        uri: &str,
        cursor: Option<&str>,
    ) -> Result<FeedPage, AtprotoError> {
        self.feed_call(
            "app.bsky.feed.getFeed",
            vec![("feed", uri), ("limit", "50")],
            cursor,
        )
        .await
    }

    pub async fn list_feed(
        &self,
        list: &str,
        cursor: Option<&str>,
    ) -> Result<FeedPage, AtprotoError> {
        self.feed_call(
            "app.bsky.feed.getListFeed",
            vec![("list", list), ("limit", "50")],
            cursor,
        )
        .await
    }

    /// An account's own posts and reposts, without its replies to other people.
    pub async fn author_feed(
        &self,
        actor: &str,
        view: ProfileTab,
        cursor: Option<&str>,
    ) -> Result<FeedPage, AtprotoError> {
        self.feed_call(
            "app.bsky.feed.getAuthorFeed",
            vec![
                ("actor", actor),
                ("limit", "50"),
                ("filter", author_filter(view)),
            ],
            cursor,
        )
        .await
    }

    /// One page of the accounts who liked a post, and the cursor for the next page.
    pub async fn liked_by(
        &self,
        uri: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), AtprotoError> {
        let mut params = vec![("uri", uri), ("limit", "50")];
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let answer: Value = self.client.query("app.bsky.feed.getLikes", &params).await?;
        let people = people_who_liked(&answer);
        let cursor = answer
            .get("cursor")
            .and_then(|c| c.as_str())
            .map(|c| c.to_owned());
        Ok((people, cursor))
    }

    pub async fn likes(&self, actor: &str, cursor: Option<&str>) -> Result<FeedPage, AtprotoError> {
        self.feed_call(
            "app.bsky.feed.getActorLikes",
            vec![("actor", actor), ("limit", "50")],
            cursor,
        )
        .await
    }

    pub async fn thread(&self, uri: &str) -> Result<Thread, AtprotoError> {
        let v: Value = self
            .client
            .query(
                "app.bsky.feed.getPostThread",
                &[("uri", uri), ("depth", "6"), ("parentHeight", "80")],
            )
            .await?;
        let thread = v.get("thread").ok_or_else(|| {
            AtprotoError::BadResponse("the thread answer had no thread".to_owned())
        })?;
        Ok(map_thread(thread))
    }

    pub async fn profile(&self, actor: &str) -> Result<Profile, AtprotoError> {
        let view: ProfileView = self
            .client
            .query("app.bsky.actor.getProfile", &[("actor", actor)])
            .await?;
        Ok(map_profile(&view))
    }

    pub async fn search_posts(
        &self,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<FeedPage, AtprotoError> {
        let mut params = vec![("q", query), ("limit", "25")];
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let r: PostsResponse = self
            .client
            .query("app.bsky.feed.searchPosts", &params)
            .await?;
        Ok(FeedPage {
            posts: r.posts.iter().filter_map(|p| map_post(p).ok()).collect(),
            next_cursor: r.cursor.filter(|c| !c.is_empty()),
        })
    }

    pub async fn search_profiles(
        &self,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), AtprotoError> {
        let mut params = vec![("q", query), ("limit", "25")];
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let r: ActorsResponse = self
            .client
            .query("app.bsky.actor.searchActors", &params)
            .await?;
        Ok((
            r.actors.iter().map(map_profile).collect(),
            r.cursor.filter(|c| !c.is_empty()),
        ))
    }

    /// Notifications with the posts they are about, fetched in one extra call per 25.
    pub async fn notifications(
        &self,
        cursor: Option<&str>,
    ) -> Result<(Vec<Notification>, Option<String>), AtprotoError> {
        let mut params = vec![("limit", "50")];
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let r: NotificationsResponse = self
            .client
            .query("app.bsky.notification.listNotifications", &params)
            .await?;
        let mut wanted: Vec<&str> = Vec::new();
        for n in &r.notifications {
            if let Some(uri) = post_uri_for(n) {
                if !wanted.contains(&uri) {
                    wanted.push(uri);
                }
            }
        }
        let mut posts: HashMap<String, Post> = HashMap::new();
        for chunk in wanted.chunks(GET_POSTS_MAX) {
            let params: Vec<(&str, &str)> = chunk.iter().map(|u| ("uris", *u)).collect();
            let found: PostsResponse = self.client.query("app.bsky.feed.getPosts", &params).await?;
            for view in &found.posts {
                if let Ok(post) = map_post(view) {
                    posts.insert(view.uri.clone(), post);
                }
            }
        }
        let list = r
            .notifications
            .iter()
            .filter_map(|n| self.notification(n, &posts))
            .collect();
        Ok((list, r.cursor.filter(|c| !c.is_empty())))
    }

    fn notification(
        &self,
        n: &NotificationView,
        posts: &HashMap<String, Post>,
    ) -> Option<Notification> {
        Some(Notification {
            account: self.account.clone(),
            id: RemoteId(n.uri.clone()),
            kind: notification_kind(&n.reason),
            created_at: Timestamp::parse_rfc3339(&n.indexed_at)?,
            read: n.is_read,
            actor: Some(map_profile(&n.author)),
            post: post_uri_for(n).and_then(|u| posts.get(u)).cloned(),
        })
    }

    pub async fn mark_notifications_seen(&self) -> Result<(), AtprotoError> {
        let at = rfc3339(self.client.http().transport().now_ms());
        self.client
            .procedure_empty("app.bsky.notification.updateSeen", &json!({ "seenAt": at }))
            .await
    }

    async fn create_record(
        &self,
        collection: &str,
        record: Value,
    ) -> Result<RecordRef, AtprotoError> {
        let did = self.client.session().await.did;
        self.client
            .procedure(
                "com.atproto.repo.createRecord",
                &json!({ "repo": did, "collection": collection, "record": record }),
            )
            .await
    }

    /// Delete one of the signed-in account's own records by its `at://` URI.
    pub async fn delete_record(&self, uri: &str) -> Result<(), AtprotoError> {
        let (repo, collection, rkey) = split_at_uri(uri)
            .ok_or_else(|| AtprotoError::BadResponse("that is not a record address".to_owned()))?;
        let did = self.client.session().await.did;
        if repo != did {
            return Err(AtprotoError::BadResponse(
                "only your own records can be deleted".to_owned(),
            ));
        }
        self.client
            .procedure_empty(
                "com.atproto.repo.deleteRecord",
                &json!({ "repo": did, "collection": collection, "rkey": rkey }),
            )
            .await
    }

    fn subject(post: &Post) -> Result<Value, AtprotoError> {
        let cid = post
            .cid
            .as_deref()
            .ok_or_else(|| AtprotoError::BadResponse("this post has no content id".to_owned()))?;
        Ok(json!({ "uri": post.id.0, "cid": cid }))
    }

    /// Like a post. Returns the like record, which is what undoes it.
    pub async fn like(&self, post: &Post) -> Result<RecordRef, AtprotoError> {
        let now = rfc3339(self.client.http().transport().now_ms());
        self.create_record(
            "app.bsky.feed.like",
            json!({ "$type": "app.bsky.feed.like", "subject": Self::subject(post)?, "createdAt": now }),
        )
        .await
    }

    pub async fn repost(&self, post: &Post) -> Result<RecordRef, AtprotoError> {
        let now = rfc3339(self.client.http().transport().now_ms());
        self.create_record(
            "app.bsky.feed.repost",
            json!({ "$type": "app.bsky.feed.repost", "subject": Self::subject(post)?, "createdAt": now }),
        )
        .await
    }

    pub async fn follow(&self, did: &str) -> Result<RecordRef, AtprotoError> {
        let now = rfc3339(self.client.http().transport().now_ms());
        self.create_record(
            "app.bsky.graph.follow",
            json!({ "$type": "app.bsky.graph.follow", "subject": did, "createdAt": now }),
        )
        .await
    }

    pub async fn block(&self, did: &str) -> Result<RecordRef, AtprotoError> {
        let now = rfc3339(self.client.http().transport().now_ms());
        self.create_record(
            "app.bsky.graph.block",
            json!({ "$type": "app.bsky.graph.block", "subject": did, "createdAt": now }),
        )
        .await
    }

    /// The record that makes `viewer.following` or `viewer.blocking` true, looked up fresh so an
    /// old copy of a profile cannot undo the wrong thing.
    async fn relation_record(
        &self,
        did: &str,
        blocking: bool,
    ) -> Result<Option<String>, AtprotoError> {
        let view: ProfileView = self
            .client
            .query("app.bsky.actor.getProfile", &[("actor", did)])
            .await?;
        let viewer = view.viewer.unwrap_or_default();
        Ok(if blocking {
            viewer.blocking
        } else {
            viewer.following
        })
    }

    pub async fn unfollow(&self, did: &str) -> Result<(), AtprotoError> {
        match self.relation_record(did, false).await? {
            Some(uri) => self.delete_record(&uri).await,
            None => Ok(()),
        }
    }

    pub async fn unblock(&self, did: &str) -> Result<(), AtprotoError> {
        match self.relation_record(did, true).await? {
            Some(uri) => self.delete_record(&uri).await,
            None => Ok(()),
        }
    }

    pub async fn mute(&self, did: &str) -> Result<(), AtprotoError> {
        self.client
            .procedure_empty("app.bsky.graph.muteActor", &json!({ "actor": did }))
            .await
    }

    pub async fn unmute(&self, did: &str) -> Result<(), AtprotoError> {
        self.client
            .procedure_empty("app.bsky.graph.unmuteActor", &json!({ "actor": did }))
            .await
    }
}

/// The post a notification is about: the new post itself for replies, mentions and quotes,
/// the liked or reposted post for the rest.
fn post_uri_for(n: &NotificationView) -> Option<&str> {
    match n.reason.as_str() {
        "mention" | "reply" | "quote" | "subscribed-post" => Some(&n.uri),
        "like" | "repost" | "like-via-repost" | "repost-via-repost" => n.reason_subject.as_deref(),
        _ => None,
    }
}

fn notification_kind(reason: &str) -> NotificationKind {
    match reason {
        "mention" => NotificationKind::Mention,
        "reply" => NotificationKind::Reply,
        "quote" => NotificationKind::Quote,
        "like" | "like-via-repost" => NotificationKind::Like,
        "repost" | "repost-via-repost" => NotificationKind::Boost,
        "follow" => NotificationKind::Follow,
        "subscribed-post" => NotificationKind::NewPost,
        _ => NotificationKind::Other,
    }
}

/// `at://did/collection/rkey` as its three parts.
pub(crate) fn split_at_uri(uri: &str) -> Option<(&str, &str, &str)> {
    let mut parts = uri.strip_prefix("at://")?.split('/');
    let repo = parts.next().filter(|p| !p.is_empty())?;
    let collection = parts.next().filter(|p| !p.is_empty())?;
    let rkey = parts.next().filter(|p| !p.is_empty())?;
    parts.next().is_none().then_some((repo, collection, rkey))
}

/// `2026-12-01T14:50:12.345Z` for a Unix time in milliseconds.
pub(crate) fn rfc3339(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The filter a profile tab asks the server for. Bluesky takes the tab as one word on the same call,
/// so the tab is a filter rather than a different feed. Posts keeps the author's own threads, which
/// is what this feed drew before there were tabs.
/// The people in an `app.bsky.feed.getLikes` answer, in the order the server sent them. A like
/// whose actor this build cannot read is skipped rather than drawn as a blank row.
pub(crate) fn people_who_liked(answer: &Value) -> Vec<Profile> {
    answer
        .get("likes")
        .and_then(|l| l.as_array())
        .map(|likes| {
            likes
                .iter()
                .filter_map(|like| like.get("actor"))
                .filter_map(|actor| serde_json::from_value::<ProfileView>(actor.clone()).ok())
                .map(|view| map_profile(&view))
                .collect()
        })
        .unwrap_or_default()
}

fn author_filter(view: ProfileTab) -> &'static str {
    match view {
        ProfileTab::Posts => "posts_and_author_threads",
        ProfileTab::Replies => "posts_with_replies",
        ProfileTab::Media => "posts_with_media",
    }
}

#[cfg(test)]
mod profile_tab_tests {
    use super::*;

    /// The three tabs are three filters on one call. A tab whose filter repeated another's would
    /// draw the same posts under a different name.
    #[test]
    fn a_profile_tab_asks_for_its_own_filter() {
        assert_eq!(author_filter(ProfileTab::Posts), "posts_and_author_threads");
        assert_eq!(author_filter(ProfileTab::Replies), "posts_with_replies");
        assert_eq!(author_filter(ProfileTab::Media), "posts_with_media");
        assert_ne!(
            author_filter(ProfileTab::Posts),
            author_filter(ProfileTab::Replies)
        );
        assert_ne!(
            author_filter(ProfileTab::Posts),
            author_filter(ProfileTab::Media)
        );
        assert_ne!(
            author_filter(ProfileTab::Replies),
            author_filter(ProfileTab::Media)
        );
    }
}
