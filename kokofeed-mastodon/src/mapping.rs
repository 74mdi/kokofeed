//! Mastodon JSON to the model. Wire types are read tolerantly: optional fields may be missing
//! or null, and anything the app does not use is ignored.

use kokofeed_model::{
    ContentWarning, Counts, LinkCard, Media, MediaKind, Network, Poll, PollOption, Post,
    PostViewer, Profile, ProfileViewer, QuotedPost, RemoteId, ReplyRef, RichText, Timestamp,
    Visibility,
};
use serde::Deserialize;

use crate::error::MastodonError;
use crate::html::html_to_rich_text;

/// A quote of a quote of a quote stops being followed at this depth.
const MAX_QUOTE_DEPTH: u8 = 3;

#[derive(Debug, Deserialize)]
struct WireEmoji {
    shortcode: String,
    url: String,
}

#[derive(Debug, Deserialize)]
struct WireAccount {
    id: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    acct: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    bot: bool,
    #[serde(default)]
    note: String,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    header: Option<String>,
    #[serde(default)]
    followers_count: Option<u64>,
    #[serde(default)]
    following_count: Option<u64>,
    #[serde(default)]
    statuses_count: Option<u64>,
    #[serde(default)]
    emojis: Vec<WireEmoji>,
}

#[derive(Debug, Default, Deserialize)]
struct WireMeta {
    #[serde(default)]
    original: Option<WireSize>,
}

#[derive(Debug, Default, Deserialize)]
struct WireSize {
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct WireMedia {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    preview_url: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    meta: Option<WireMeta>,
}

#[derive(Debug, Deserialize)]
struct WirePollOption {
    title: String,
    #[serde(default)]
    votes_count: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct WirePoll {
    id: String,
    #[serde(default)]
    expires_at: Option<String>,
    #[serde(default)]
    multiple: bool,
    #[serde(default)]
    votes_count: u64,
    #[serde(default)]
    voted: bool,
    #[serde(default)]
    own_votes: Vec<u8>,
    #[serde(default)]
    options: Vec<WirePollOption>,
}

#[derive(Debug, Deserialize)]
struct WireCard {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    image: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireQuote {
    #[serde(default)]
    state: String,
    #[serde(default)]
    quoted_status: Option<Box<WireStatus>>,
}

#[derive(Debug, Deserialize)]
struct WireStatus {
    id: String,
    created_at: String,
    #[serde(default)]
    in_reply_to_id: Option<String>,
    #[serde(default)]
    sensitive: bool,
    #[serde(default)]
    spoiler_text: String,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    replies_count: u64,
    #[serde(default)]
    reblogs_count: u64,
    #[serde(default)]
    favourites_count: u64,
    #[serde(default)]
    quotes_count: u64,
    #[serde(default)]
    edited_at: Option<String>,
    #[serde(default)]
    content: String,
    #[serde(default)]
    reblog: Option<Box<WireStatus>>,
    account: WireAccount,
    #[serde(default)]
    media_attachments: Vec<WireMedia>,
    #[serde(default)]
    emojis: Vec<WireEmoji>,
    #[serde(default)]
    card: Option<WireCard>,
    #[serde(default)]
    poll: Option<WirePoll>,
    #[serde(default)]
    quote: Option<WireQuote>,
    #[serde(default)]
    favourited: Option<bool>,
    #[serde(default)]
    reblogged: Option<bool>,
    #[serde(default)]
    bookmarked: Option<bool>,
    #[serde(default)]
    muted: Option<bool>,
}

/// Statuses read from a list response, plus how many entries could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedStatuses {
    pub posts: Vec<Post>,
    pub skipped: usize,
}

fn bad(what: &str, e: impl std::fmt::Display) -> MastodonError {
    MastodonError::BadResponse(format!("{what}: {e}"))
}

/// Read one status. `domain` is the instance the response came from, used to turn local
/// account names (`alice`) into full handles (`alice@example.social`).
pub fn parse_status(json: &[u8], domain: &str) -> Result<Post, MastodonError> {
    let wire: WireStatus = serde_json::from_slice(json).map_err(|e| bad("status", e))?;
    map_status(&wire, domain, 0)
}

/// Read a list of statuses. An entry that cannot be read is skipped and counted, so one odd
/// post cannot hide the rest of a timeline.
pub fn parse_statuses(json: &[u8], domain: &str) -> Result<ParsedStatuses, MastodonError> {
    let items: Vec<serde_json::Value> =
        serde_json::from_slice(json).map_err(|e| bad("status list", e))?;
    let mut posts = Vec::with_capacity(items.len());
    let mut skipped = 0;
    for item in items {
        let mapped = serde_json::from_value::<WireStatus>(item)
            .map_err(|e| bad("status", e))
            .and_then(|w| map_status(&w, domain, 0));
        match mapped {
            Ok(p) => posts.push(p),
            Err(_) => skipped += 1,
        }
    }
    Ok(ParsedStatuses { posts, skipped })
}

/// Read one page of accounts, for the endpoints that answer with a bare list of them.
pub fn parse_accounts(json: &[u8], domain: &str) -> Result<Vec<Profile>, MastodonError> {
    let wire: Vec<WireAccount> = serde_json::from_slice(json).map_err(|e| bad("accounts", e))?;
    Ok(wire.iter().map(|a| map_account(a, domain)).collect())
}

/// Read one account.
pub fn parse_account(json: &[u8], domain: &str) -> Result<Profile, MastodonError> {
    let wire: WireAccount = serde_json::from_slice(json).map_err(|e| bad("account", e))?;
    Ok(map_account(&wire, domain))
}

/// The cursor for the next (older) page, read from a `Link` response header.
pub fn next_cursor(link_header: Option<&str>) -> Option<String> {
    let header = link_header?;
    header.split(',').find_map(|part| {
        let part = part.trim();
        if !part.contains("rel=\"next\"") {
            return None;
        }
        let url = part.strip_prefix('<')?.split('>').next()?;
        let parsed = url::Url::parse(url).ok()?;
        parsed
            .query_pairs()
            .find(|(k, _)| k == "max_id")
            .map(|(_, v)| v.into_owned())
            .filter(|v| !v.is_empty())
    })
}

fn pairs(emojis: &[WireEmoji]) -> Vec<(String, String)> {
    emojis
        .iter()
        .map(|e| (e.shortcode.clone(), e.url.clone()))
        .collect()
}

fn nonempty(s: Option<String>) -> Option<String> {
    s.filter(|v| !v.is_empty())
}

fn map_account(a: &WireAccount, domain: &str) -> Profile {
    let handle = if a.acct.contains('@') {
        a.acct.clone()
    } else {
        let name = if a.acct.is_empty() {
            &a.username
        } else {
            &a.acct
        };
        format!("{name}@{domain}")
    };
    let display = a.display_name.trim();
    Profile {
        network: Network::Mastodon,
        remote_id: RemoteId(a.id.clone()),
        handle,
        display_name: (!display.is_empty()).then(|| display.to_owned()),
        avatar_url: nonempty(a.avatar.clone()),
        banner_url: nonempty(a.header.clone()),
        bio: (!a.note.is_empty()).then(|| html_to_rich_text(&a.note, &pairs(&a.emojis))),
        followers: a.followers_count,
        following: a.following_count,
        posts: a.statuses_count,
        is_bot: a.bot,
        viewer: ProfileViewer::default(),
        labels: Vec::new(),
    }
}

fn map_visibility(v: &str) -> Visibility {
    match v {
        "public" => Visibility::Public,
        "unlisted" => Visibility::Unlisted,
        "direct" => Visibility::Direct,
        // "private" and anything new: show the most restrictive audience we know.
        _ => Visibility::FollowersOnly,
    }
}

fn map_media(m: &WireMedia) -> Option<Media> {
    let kind = match m.kind.as_str() {
        "image" => MediaKind::Image,
        "video" => MediaKind::Video,
        "gifv" => MediaKind::Gif,
        "audio" => MediaKind::Audio,
        _ => return None,
    };
    let original = m.meta.as_ref().and_then(|meta| meta.original.as_ref());
    Some(Media {
        kind,
        url: m.url.clone().filter(|u| !u.is_empty())?,
        preview_url: nonempty(m.preview_url.clone()),
        alt: nonempty(m.description.clone()),
        width: original.and_then(|o| o.width),
        height: original.and_then(|o| o.height),
        duration_ms: original
            .and_then(|o| o.duration)
            .filter(|d| d.is_finite() && *d >= 0.0)
            .map(|d| (d * 1000.0).round().min(f64::from(u32::MAX)) as u32),
    })
}

fn map_poll(p: &WirePoll) -> Poll {
    Poll {
        id: RemoteId(p.id.clone()),
        options: p
            .options
            .iter()
            .map(|o| PollOption {
                text: o.title.clone(),
                votes: o.votes_count,
            })
            .collect(),
        multiple: p.multiple,
        expires_at: p.expires_at.as_deref().and_then(Timestamp::parse_rfc3339),
        voted: p.voted,
        own_votes: p.own_votes.clone(),
        total_votes: p.votes_count,
    }
}

fn map_quote(q: &WireQuote, domain: &str, depth: u8) -> QuotedPost {
    match q.state.as_str() {
        "accepted" => match q.quoted_status.as_deref() {
            Some(inner) if depth < MAX_QUOTE_DEPTH => match map_status(inner, domain, depth + 1) {
                Ok(post) => QuotedPost::Available {
                    post: Box::new(post),
                },
                Err(_) => QuotedPost::Hidden {
                    reason: "unreadable".to_owned(),
                },
            },
            Some(_) => QuotedPost::Hidden {
                reason: "nested quote".to_owned(),
            },
            None => QuotedPost::Deleted,
        },
        "deleted" => QuotedPost::Deleted,
        "blocked_account" | "blocked_domain" => QuotedPost::Blocked,
        other => QuotedPost::Hidden {
            reason: if other.is_empty() {
                "unavailable".to_owned()
            } else {
                other.replace('_', " ")
            },
        },
    }
}

fn map_status(w: &WireStatus, domain: &str, depth: u8) -> Result<Post, MastodonError> {
    if let Some(inner) = w.reblog.as_deref() {
        let mut post = map_status(inner, domain, depth)?;
        post.boosted_by = Some(map_account(&w.account, domain));
        return Ok(post);
    }
    let created_at = Timestamp::parse_rfc3339(&w.created_at)
        .ok_or_else(|| MastodonError::BadResponse("status has an unreadable date".to_owned()))?;
    let content_warning = if !w.spoiler_text.trim().is_empty() || w.sensitive {
        Some(ContentWarning {
            text: w.spoiler_text.trim().to_owned(),
            sensitive_media: w.sensitive,
        })
    } else {
        None
    };
    let text: RichText = html_to_rich_text(&w.content, &pairs(&w.emojis));
    Ok(Post {
        network: Network::Mastodon,
        id: RemoteId(w.id.clone()),
        cid: None,
        url: nonempty(w.url.clone()),
        author: map_account(&w.account, domain),
        created_at,
        edited_at: w.edited_at.as_deref().and_then(Timestamp::parse_rfc3339),
        text,
        languages: w
            .language
            .iter()
            .filter(|l| !l.is_empty())
            .cloned()
            .collect(),
        content_warning,
        media: w.media_attachments.iter().filter_map(map_media).collect(),
        card: w
            .card
            .as_ref()
            .filter(|c| !c.url.is_empty())
            .map(|c| LinkCard {
                url: c.url.clone(),
                title: c.title.clone(),
                description: c.description.clone(),
                image_url: nonempty(c.image.clone()),
            }),
        poll: w.poll.as_ref().map(map_poll),
        quote: w
            .quote
            .as_ref()
            .map(|q| Box::new(map_quote(q, domain, depth))),
        // Mastodon does not say where the thread starts without a second request, so the
        // parent stands in for the root until the thread view loads the context.
        reply: w.in_reply_to_id.as_ref().map(|parent| ReplyRef {
            parent: RemoteId(parent.clone()),
            parent_cid: None,
            root: RemoteId(parent.clone()),
            root_cid: None,
        }),
        boosted_by: None,
        visibility: map_visibility(&w.visibility),
        counts: Counts {
            replies: w.replies_count,
            boosts: w.reblogs_count,
            likes: w.favourites_count,
            quotes: w.quotes_count,
        },
        viewer: PostViewer {
            liked: w.favourited.unwrap_or(false),
            boosted: w.reblogged.unwrap_or(false),
            bookmarked: w.bookmarked.unwrap_or(false),
            muted_thread: w.muted.unwrap_or(false),
            like_record: None,
            boost_record: None,
        },
        labels: Vec::new(),
    })
}
