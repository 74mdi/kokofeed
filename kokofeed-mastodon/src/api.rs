//! Authenticated Mastodon REST calls. Every call goes through the shared HTTP client, so
//! retries, rate limits and address rules apply here too.

use std::collections::HashMap;

use kokofeed_http::{Client, Method, Request, Response, Transport};
use kokofeed_model::{
    AccountId, FeedKind, FeedPage, Notification, NotificationKind, Post, Profile, ProfileView,
    RemoteId, Thread, ThreadNode, ThreadReply, Timestamp, Visibility,
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{http_error, MastodonError};
use crate::mapping::{next_cursor, parse_account, parse_accounts, parse_status, parse_statuses};

/// A post to publish.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewPost {
    pub text: String,
    pub content_warning: Option<String>,
    pub sensitive_media: bool,
    pub visibility: Option<Visibility>,
    pub language: Option<String>,
    pub reply_to: Option<RemoteId>,
    pub media_ids: Vec<String>,
    pub poll: Option<NewPoll>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPoll {
    pub options: Vec<String>,
    pub expires_in_seconds: u32,
    pub multiple: bool,
}

#[derive(Serialize)]
struct PollBody<'a> {
    options: &'a [String],
    expires_in: u32,
    multiple: bool,
}

#[derive(Serialize)]
pub(crate) struct StatusBody<'a> {
    status: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    spoiler_text: Option<&'a str>,
    sensitive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    in_reply_to_id: Option<&'a str>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    media_ids: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    poll: Option<PollBody<'a>>,
}

fn visibility_name(v: Visibility) -> &'static str {
    match v {
        Visibility::Public => "public",
        Visibility::Unlisted => "unlisted",
        Visibility::FollowersOnly => "private",
        Visibility::Direct => "direct",
    }
}

/// One signed-in Mastodon account.
pub struct MastodonApi<T: Transport> {
    client: Client<T>,
    origin: Url,
    domain: String,
    account: AccountId,
    token: String,
}

impl<T: Transport> MastodonApi<T> {
    pub fn new(
        client: Client<T>,
        origin: Url,
        account: AccountId,
        access_token: String,
    ) -> Result<Self, MastodonError> {
        let domain = origin
            .host_str()
            .ok_or(kokofeed_http::NetError::InvalidUrl)?
            .to_owned();
        Ok(MastodonApi {
            client,
            origin,
            domain,
            account,
            token: access_token,
        })
    }

    pub(crate) fn domain(&self) -> &str {
        &self.domain
    }

    pub fn client(&self) -> &Client<T> {
        &self.client
    }

    pub(crate) fn url(
        &self,
        segments: &[&str],
        query: &[(&str, String)],
    ) -> Result<String, MastodonError> {
        let mut url = self.origin.clone();
        url.set_query(None);
        url.path_segments_mut()
            .map_err(|()| kokofeed_http::NetError::InvalidUrl)?
            .clear()
            .extend(segments);
        if !query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
        }
        Ok(url.into())
    }

    fn authed(&self, req: Request) -> Request {
        req.header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/json")
    }

    pub(crate) async fn send(&self, req: Request) -> Result<Response, MastodonError> {
        let res = self.client.execute(self.authed(req)).await?;
        if res.is_success() {
            Ok(res)
        } else if res.status == 401 {
            Err(MastodonError::SessionEnded)
        } else {
            Err(http_error(res.status, &res.body))
        }
    }

    pub(crate) async fn get(
        &self,
        segments: &[&str],
        query: &[(&str, String)],
    ) -> Result<Response, MastodonError> {
        self.send(Request::get(&self.url(segments, query)?)).await
    }

    /// A POST that carries no body and sets a state: following, liking, boosting, muting or
    /// blocking. Sending it twice lands on the same state, so a connection that failed may be
    /// tried again.
    pub(crate) async fn post_empty(&self, segments: &[&str]) -> Result<Response, MastodonError> {
        self.send(Request::post(&self.url(segments, &[])?, Vec::new()).retry_safe())
            .await
    }

    pub(crate) fn json_request(
        &self,
        method: Method,
        url: &str,
        body: &impl Serialize,
    ) -> Result<Request, MastodonError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|e| MastodonError::BadResponse(format!("request body: {e}")))?;
        let mut req = Request::post(url, bytes).header("Content-Type", "application/json");
        req.method = method;
        Ok(req)
    }

    /// The signed-in account's own profile. Also the cheapest way to check a token still works.
    pub async fn verify_credentials(&self) -> Result<Profile, MastodonError> {
        let res = self
            .get(&["api", "v1", "accounts", "verify_credentials"], &[])
            .await?;
        parse_account(&res.body, &self.domain)
    }

    /// One page of a timeline. `cursor` is the `next_cursor` of the page before.
    pub async fn timeline(
        &self,
        kind: &FeedKind,
        cursor: Option<&str>,
        limit: u8,
    ) -> Result<FeedPage, MastodonError> {
        let mut query = vec![("limit", limit.clamp(1, 40).to_string())];
        if let Some(c) = cursor {
            query.push(("max_id", c.to_owned()));
        }
        let segments: Vec<&str> = match kind {
            FeedKind::Home => vec!["api", "v1", "timelines", "home"],
            FeedKind::Local => {
                query.push(("local", "true".to_owned()));
                vec!["api", "v1", "timelines", "public"]
            }
            FeedKind::Federated => vec!["api", "v1", "timelines", "public"],
            FeedKind::List { id } => vec!["api", "v1", "timelines", "list", id.0.as_str()],
            FeedKind::Hashtag { tag } => vec!["api", "v1", "timelines", "tag", tag.as_str()],
            FeedKind::Profile { id, view } => {
                query.extend(profile_params(*view));
                vec!["api", "v1", "accounts", id.0.as_str(), "statuses"]
            }
            FeedKind::Bookmarks => vec!["api", "v1", "bookmarks"],
            FeedKind::Likes => vec!["api", "v1", "favourites"],
            FeedKind::CustomFeed { .. } => {
                return Err(MastodonError::Unsupported(
                    "custom feeds exist only on Bluesky",
                ))
            }
        };
        let res = self.get(&segments, &query).await?;
        let parsed = parse_statuses(&res.body, &self.domain)?;
        Ok(FeedPage {
            posts: parsed.posts,
            next_cursor: next_cursor(res.header("link")),
        })
    }

    pub async fn status(&self, id: &RemoteId) -> Result<Post, MastodonError> {
        let res = self.get(&["api", "v1", "statuses", &id.0], &[]).await?;
        parse_status(&res.body, &self.domain)
    }

    /// A post with the conversation around it.
    pub async fn thread(&self, id: &RemoteId) -> Result<Thread, MastodonError> {
        let focus = self.status(id).await?;
        let res = self
            .get(&["api", "v1", "statuses", &id.0, "context"], &[])
            .await?;
        #[derive(Deserialize)]
        struct Context {
            #[serde(default)]
            ancestors: Vec<serde_json::Value>,
            #[serde(default)]
            descendants: Vec<serde_json::Value>,
        }
        let ctx: Context = serde_json::from_slice(&res.body)
            .map_err(|e| MastodonError::BadResponse(format!("context: {e}")))?;
        let read = |items: Vec<serde_json::Value>| -> Result<Vec<Post>, MastodonError> {
            let bytes = serde_json::to_vec(&items)
                .map_err(|e| MastodonError::BadResponse(format!("context: {e}")))?;
            Ok(parse_statuses(&bytes, &self.domain)?.posts)
        };
        Ok(build_thread(
            focus,
            read(ctx.ancestors)?,
            read(ctx.descendants)?,
        ))
    }

    async fn toggle(&self, id: &RemoteId, verb: &str) -> Result<Post, MastodonError> {
        let res = self
            .post_empty(&["api", "v1", "statuses", &id.0, verb])
            .await?;
        parse_status(&res.body, &self.domain)
    }

    pub async fn set_liked(&self, id: &RemoteId, on: bool) -> Result<Post, MastodonError> {
        self.toggle(id, if on { "favourite" } else { "unfavourite" })
            .await
    }

    pub async fn set_boosted(&self, id: &RemoteId, on: bool) -> Result<Post, MastodonError> {
        self.toggle(id, if on { "reblog" } else { "unreblog" })
            .await
    }

    pub async fn set_bookmarked(&self, id: &RemoteId, on: bool) -> Result<Post, MastodonError> {
        self.toggle(id, if on { "bookmark" } else { "unbookmark" })
            .await
    }

    pub async fn delete_status(&self, id: &RemoteId) -> Result<(), MastodonError> {
        let mut req = Request::get(&self.url(&["api", "v1", "statuses", &id.0], &[])?);
        req.method = Method::Delete;
        self.send(req).await.map(|_| ())
    }

    pub(crate) fn status_body<'a>(&self, post: &'a NewPost) -> StatusBody<'a> {
        StatusBody {
            status: &post.text,
            spoiler_text: post.content_warning.as_deref().filter(|s| !s.is_empty()),
            sensitive: post.sensitive_media,
            visibility: post.visibility.map(visibility_name),
            language: post.language.as_deref(),
            in_reply_to_id: post.reply_to.as_ref().map(|r| r.0.as_str()),
            media_ids: &post.media_ids,
            poll: post.poll.as_ref().map(|p| PollBody {
                options: &p.options,
                expires_in: p.expires_in_seconds,
                multiple: p.multiple,
            }),
        }
    }

    /// Publish a post. The idempotency key makes a retry after a lost response safe: the
    /// server returns the first post instead of making a second one. Use the outbox item id.
    pub async fn publish(
        &self,
        post: &NewPost,
        idempotency_key: &str,
    ) -> Result<Post, MastodonError> {
        let url = self.url(&["api", "v1", "statuses"], &[])?;
        let req = self
            .json_request(Method::Post, &url, &self.status_body(post))?
            .header("Idempotency-Key", idempotency_key)
            .retry_safe();
        let res = self.send(req).await?;
        parse_status(&res.body, &self.domain)
    }

    /// Edit one of your own posts.
    pub async fn edit(&self, id: &RemoteId, post: &NewPost) -> Result<Post, MastodonError> {
        let url = self.url(&["api", "v1", "statuses", &id.0], &[])?;
        let req = self.json_request(Method::Put, &url, &self.status_body(post))?;
        let res = self.send(req).await?;
        parse_status(&res.body, &self.domain)
    }

    /// Vote in a poll. `choices` are option positions, starting at 0.
    pub async fn vote(&self, poll: &RemoteId, choices: &[u8]) -> Result<(), MastodonError> {
        #[derive(Serialize)]
        struct Body<'a> {
            choices: &'a [u8],
        }
        let url = self.url(&["api", "v1", "polls", &poll.0, "votes"], &[])?;
        let req = self.json_request(Method::Post, &url, &Body { choices })?;
        self.send(req).await.map(|_| ())
    }

    /// One page of the accounts who favourited a post, and the cursor for older ones.
    pub async fn favourited_by(
        &self,
        status: &RemoteId,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), MastodonError> {
        self.accounts_page(
            &["api", "v1", "statuses", &status.0, "favourited_by"],
            cursor,
        )
        .await
    }

    /// One page of the accounts who boosted a post, and the cursor for older ones.
    pub async fn reblogged_by(
        &self,
        status: &RemoteId,
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), MastodonError> {
        self.accounts_page(
            &["api", "v1", "statuses", &status.0, "reblogged_by"],
            cursor,
        )
        .await
    }

    /// The shape both of those endpoints answer in: a bare list of accounts and a Link header.
    async fn accounts_page(
        &self,
        path: &[&str],
        cursor: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), MastodonError> {
        let mut query = vec![("limit", "40".to_owned())];
        if let Some(c) = cursor {
            query.push(("max_id", c.to_owned()));
        }
        let res = self.get(path, &query).await?;
        let people = parse_accounts(&res.body, &self.domain)?;
        Ok((people, next_cursor(res.header("link"))))
    }

    /// One page of notifications and the cursor for older ones.
    pub async fn notifications(
        &self,
        cursor: Option<&str>,
        limit: u8,
    ) -> Result<(Vec<Notification>, Option<String>), MastodonError> {
        let mut query = vec![("limit", limit.clamp(1, 40).to_string())];
        if let Some(c) = cursor {
            query.push(("max_id", c.to_owned()));
        }
        let res = self.get(&["api", "v1", "notifications"], &query).await?;
        let items = parse_notifications(&res.body, &self.domain, &self.account)?;
        Ok((items, next_cursor(res.header("link"))))
    }
}

fn kind_of(wire: &str) -> NotificationKind {
    match wire {
        "mention" => NotificationKind::Mention,
        "status" => NotificationKind::NewPost,
        "reblog" => NotificationKind::Boost,
        "follow" => NotificationKind::Follow,
        "follow_request" => NotificationKind::FollowRequest,
        "favourite" => NotificationKind::Like,
        "poll" => NotificationKind::Poll,
        "update" | "quoted_update" => NotificationKind::PostUpdate,
        "quote" => NotificationKind::Quote,
        _ => NotificationKind::Other,
    }
}

/// Read a notification list. Mastodon does not mark single notifications read, so `read` is
/// always false here and the app compares against its own read marker.
pub(crate) fn parse_notifications(
    json: &[u8],
    domain: &str,
    account: &AccountId,
) -> Result<Vec<Notification>, MastodonError> {
    let items: Vec<serde_json::Value> = serde_json::from_slice(json)
        .map_err(|e| MastodonError::BadResponse(format!("notifications: {e}")))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let kind = kind_of(
            item.get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
        );
        let Some(created_at) = item
            .get("created_at")
            .and_then(serde_json::Value::as_str)
            .and_then(Timestamp::parse_rfc3339)
        else {
            continue;
        };
        let actor = item
            .get("account")
            .and_then(|a| serde_json::to_vec(a).ok())
            .and_then(|b| parse_account(&b, domain).ok());
        let post = item
            .get("status")
            .filter(|s| !s.is_null())
            .and_then(|s| serde_json::to_vec(s).ok())
            .and_then(|b| parse_status(&b, domain).ok());
        out.push(Notification {
            account: account.clone(),
            id: RemoteId(id.to_owned()),
            kind,
            created_at,
            read: false,
            actor,
            post,
        });
    }
    Ok(out)
}

/// Arrange the flat context lists into a tree. Replies whose parent is not in the context
/// attach to the focus post, so nothing is lost.
pub(crate) fn build_thread(focus: Post, ancestors: Vec<Post>, descendants: Vec<Post>) -> Thread {
    let focus_id = focus.id.clone();
    let known: std::collections::HashSet<RemoteId> =
        descendants.iter().map(|p| p.id.clone()).collect();
    let mut children: HashMap<RemoteId, Vec<Post>> = HashMap::new();
    for post in descendants {
        let parent = post
            .reply
            .as_ref()
            .map(|r| r.parent.clone())
            .filter(|p| *p == focus_id || known.contains(p))
            .unwrap_or_else(|| focus_id.clone());
        children.entry(parent).or_default().push(post);
    }
    fn attach(
        parent: &RemoteId,
        children: &mut HashMap<RemoteId, Vec<Post>>,
        depth: usize,
    ) -> Vec<ThreadReply> {
        let Some(posts) = children.remove(parent) else {
            return Vec::new();
        };
        posts
            .into_iter()
            .map(|post| {
                let id = post.id.clone();
                let replies = if depth < 64 {
                    attach(&id, children, depth + 1)
                } else {
                    Vec::new()
                };
                ThreadReply {
                    node: ThreadNode::Post {
                        post: Box::new(post),
                    },
                    replies,
                }
            })
            .collect()
    }
    let replies = attach(&focus_id, &mut children, 0);
    Thread {
        ancestors: ancestors
            .into_iter()
            .map(|p| ThreadNode::Post { post: Box::new(p) })
            .collect(),
        focus: ThreadNode::Post {
            post: Box::new(focus),
        },
        replies,
    }
}

/// What a profile tab asks the server for. Mastodon hides replies and media behind query flags on
/// the same endpoint, so the tab is a query rather than a different feed.
fn profile_params(view: ProfileView) -> Vec<(&'static str, String)> {
    match view {
        ProfileView::Posts => vec![("exclude_replies", "true".to_owned())],
        ProfileView::Replies => vec![
            ("exclude_replies", "false".to_owned()),
            ("exclude_reblogs", "true".to_owned()),
        ],
        ProfileView::Media => vec![
            ("exclude_replies", "true".to_owned()),
            ("only_media", "true".to_owned()),
        ],
    }
}

#[cfg(test)]
mod profile_tab_tests {
    use super::*;

    /// The three tabs are three queries on one endpoint, and a tab that asked the same thing as
    /// another would look right on screen and show the wrong posts.
    #[test]
    fn a_profile_tab_asks_for_its_own_query() {
        let posts = profile_params(ProfileView::Posts);
        let replies = profile_params(ProfileView::Replies);
        let media = profile_params(ProfileView::Media);
        assert_eq!(posts, vec![("exclude_replies", "true".to_owned())]);
        assert_eq!(
            replies,
            vec![
                ("exclude_replies", "false".to_owned()),
                ("exclude_reblogs", "true".to_owned()),
            ]
        );
        assert_eq!(
            media,
            vec![
                ("exclude_replies", "true".to_owned()),
                ("only_media", "true".to_owned()),
            ]
        );
        assert_ne!(posts, replies);
        assert_ne!(posts, media);
        assert_ne!(replies, media);
    }
}
