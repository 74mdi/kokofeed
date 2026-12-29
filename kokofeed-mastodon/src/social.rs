//! Search, people, lists and moderation calls.

use kokofeed_http::{Method, Request, Transport};
use kokofeed_model::{Post, Profile, ProfileViewer, RemoteId};
use serde::{Deserialize, Serialize};

use crate::api::MastodonApi;
use crate::error::MastodonError;
use crate::mapping::{parse_account, parse_status, parse_statuses};

/// What a search looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    All,
    Accounts,
    Hashtags,
    Posts,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchResults {
    pub accounts: Vec<Profile>,
    pub posts: Vec<Post>,
    pub hashtags: Vec<String>,
}

/// A list the account keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListInfo {
    pub id: RemoteId,
    pub title: String,
}

#[derive(Deserialize)]
struct WireRelationship {
    id: String,
    #[serde(default)]
    following: bool,
    #[serde(default)]
    requested: bool,
    #[serde(default)]
    followed_by: bool,
    #[serde(default)]
    blocking: bool,
    #[serde(default)]
    blocked_by: bool,
    #[serde(default)]
    muting: bool,
}

impl WireRelationship {
    fn viewer(&self) -> ProfileViewer {
        ProfileViewer {
            following: self.following,
            requested: self.requested,
            followed_by: self.followed_by,
            muted: self.muting,
            blocked: self.blocking,
            blocked_by: self.blocked_by,
        }
    }
}

fn read<V: for<'de> Deserialize<'de>>(body: &[u8], what: &str) -> Result<V, MastodonError> {
    serde_json::from_slice(body).map_err(|e| MastodonError::BadResponse(format!("{what}: {e}")))
}

impl<T: Transport> MastodonApi<T> {
    /// Search people, hashtags and posts. `resolve` asks the server to look up remote
    /// handles and links it has not seen yet.
    pub async fn search(
        &self,
        query: &str,
        kind: SearchKind,
        resolve: bool,
        limit: u8,
        offset: u32,
    ) -> Result<SearchResults, MastodonError> {
        let mut q = vec![
            ("q", query.to_owned()),
            ("limit", limit.clamp(1, 40).to_string()),
        ];
        match kind {
            SearchKind::All => {}
            SearchKind::Accounts => q.push(("type", "accounts".to_owned())),
            SearchKind::Hashtags => q.push(("type", "hashtags".to_owned())),
            SearchKind::Posts => q.push(("type", "statuses".to_owned())),
        }
        if resolve {
            q.push(("resolve", "true".to_owned()));
        }
        if offset > 0 {
            q.push(("offset", offset.to_string()));
        }
        let res = self.get(&["api", "v2", "search"], &q).await?;
        #[derive(Deserialize)]
        struct Wire {
            #[serde(default)]
            accounts: Vec<serde_json::Value>,
            #[serde(default)]
            statuses: Vec<serde_json::Value>,
            #[serde(default)]
            hashtags: Vec<WireTag>,
        }
        #[derive(Deserialize)]
        struct WireTag {
            name: String,
        }
        let wire: Wire = read(&res.body, "search")?;
        let domain = self.domain();
        let accounts = wire
            .accounts
            .iter()
            .filter_map(|a| serde_json::to_vec(a).ok())
            .filter_map(|b| parse_account(&b, domain).ok())
            .collect();
        let statuses = serde_json::to_vec(&wire.statuses)
            .map_err(|e| MastodonError::BadResponse(format!("search: {e}")))?;
        Ok(SearchResults {
            accounts,
            posts: parse_statuses(&statuses, domain)?.posts,
            hashtags: wire.hashtags.into_iter().map(|t| t.name).collect(),
        })
    }

    pub async fn account(&self, id: &RemoteId) -> Result<Profile, MastodonError> {
        let res = self.get(&["api", "v1", "accounts", &id.0], &[]).await?;
        parse_account(&res.body, self.domain())
    }

    /// Find an account by handle, such as `alice` or `alice@example.social`.
    pub async fn lookup(&self, handle: &str) -> Result<Profile, MastodonError> {
        let acct = handle.trim_start_matches('@').to_owned();
        let res = self
            .get(&["api", "v1", "accounts", "lookup"], &[("acct", acct)])
            .await?;
        parse_account(&res.body, self.domain())
    }

    /// How the signed-in account relates to each of `ids`.
    pub async fn relationships(
        &self,
        ids: &[RemoteId],
    ) -> Result<Vec<(RemoteId, ProfileViewer)>, MastodonError> {
        let q: Vec<(&str, String)> = ids.iter().map(|i| ("id[]", i.0.clone())).collect();
        let res = self
            .get(&["api", "v1", "accounts", "relationships"], &q)
            .await?;
        let wire: Vec<WireRelationship> = read(&res.body, "relationships")?;
        Ok(wire
            .iter()
            .map(|r| (RemoteId(r.id.clone()), r.viewer()))
            .collect())
    }

    async fn relate(&self, id: &RemoteId, verb: &str) -> Result<ProfileViewer, MastodonError> {
        let res = self
            .post_empty(&["api", "v1", "accounts", &id.0, verb])
            .await?;
        Ok(read::<WireRelationship>(&res.body, "relationship")?.viewer())
    }

    pub async fn set_following(
        &self,
        id: &RemoteId,
        on: bool,
    ) -> Result<ProfileViewer, MastodonError> {
        self.relate(id, if on { "follow" } else { "unfollow" })
            .await
    }

    pub async fn set_muted(&self, id: &RemoteId, on: bool) -> Result<ProfileViewer, MastodonError> {
        self.relate(id, if on { "mute" } else { "unmute" }).await
    }

    pub async fn set_blocked(
        &self,
        id: &RemoteId,
        on: bool,
    ) -> Result<ProfileViewer, MastodonError> {
        self.relate(id, if on { "block" } else { "unblock" }).await
    }

    /// Mute or unmute notifications from one conversation.
    pub async fn set_thread_muted(&self, id: &RemoteId, on: bool) -> Result<Post, MastodonError> {
        let verb = if on { "mute" } else { "unmute" };
        let res = self
            .post_empty(&["api", "v1", "statuses", &id.0, verb])
            .await?;
        parse_status(&res.body, self.domain())
    }

    /// Report an account, with the posts that show the problem. `forward` also sends the
    /// report to the other server when the account is remote.
    pub async fn report(
        &self,
        account: &RemoteId,
        posts: &[RemoteId],
        comment: &str,
        forward: bool,
    ) -> Result<(), MastodonError> {
        #[derive(Serialize)]
        struct Body<'a> {
            account_id: &'a str,
            status_ids: Vec<&'a str>,
            comment: &'a str,
            forward: bool,
        }
        let body = Body {
            account_id: &account.0,
            status_ids: posts.iter().map(|p| p.0.as_str()).collect(),
            comment,
            forward,
        };
        let url = self.url(&["api", "v1", "reports"], &[])?;
        let req = self.json_request(Method::Post, &url, &body)?;
        self.send(req).await.map(|_| ())
    }

    pub async fn lists(&self) -> Result<Vec<ListInfo>, MastodonError> {
        let res = self.get(&["api", "v1", "lists"], &[]).await?;
        #[derive(Deserialize)]
        struct Wire {
            id: String,
            title: String,
        }
        let wire: Vec<Wire> = read(&res.body, "lists")?;
        Ok(wire
            .into_iter()
            .map(|w| ListInfo {
                id: RemoteId(w.id),
                title: w.title,
            })
            .collect())
    }

    pub async fn create_list(&self, title: &str) -> Result<ListInfo, MastodonError> {
        #[derive(Serialize)]
        struct Body<'a> {
            title: &'a str,
        }
        let url = self.url(&["api", "v1", "lists"], &[])?;
        let req = self.json_request(Method::Post, &url, &Body { title })?;
        let res = self.send(req).await?;
        #[derive(Deserialize)]
        struct Wire {
            id: String,
            title: String,
        }
        let w: Wire = read(&res.body, "list")?;
        Ok(ListInfo {
            id: RemoteId(w.id),
            title: w.title,
        })
    }

    pub async fn delete_list(&self, id: &RemoteId) -> Result<(), MastodonError> {
        let mut req = Request::get(&self.url(&["api", "v1", "lists", &id.0], &[])?);
        req.method = Method::Delete;
        self.send(req).await.map(|_| ())
    }

    /// Add or remove people from a list. Mastodon only lets you add accounts you follow.
    pub async fn edit_list_members(
        &self,
        list: &RemoteId,
        accounts: &[RemoteId],
        add: bool,
    ) -> Result<(), MastodonError> {
        #[derive(Serialize)]
        struct Body<'a> {
            account_ids: Vec<&'a str>,
        }
        let url = self.url(&["api", "v1", "lists", &list.0, "accounts"], &[])?;
        let body = Body {
            account_ids: accounts.iter().map(|a| a.0.as_str()).collect(),
        };
        let mut req = self.json_request(Method::Post, &url, &body)?;
        if !add {
            req.method = Method::Delete;
        }
        self.send(req).await.map(|_| ())
    }
}
