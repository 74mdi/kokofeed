//! Bluesky lexicon views to the shared model. Servers add fields all the time, so everything
//! here reads what it needs and ignores the rest. One broken post never fails a whole page.

use kokofeed_model::{
    ContentLabel, ContentWarning, Counts, FeedPage, Inline, LinkCard, Media, MediaKind, Network,
    Post, PostViewer, Profile, ProfileViewer, QuotedPost, RemoteId, ReplyRef, RichText, Thread,
    ThreadNode, ThreadReply, Timestamp, Visibility,
};
use serde::Deserialize;
use serde_json::Value;

use crate::error::AtprotoError;

/// A quote inside a quote inside a quote stops being useful. Past this the quote is folded.
const MAX_QUOTE_DEPTH: u8 = 2;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub did: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub description: Option<String>,
    pub followers_count: Option<u64>,
    pub follows_count: Option<u64>,
    pub posts_count: Option<u64>,
    #[serde(default)]
    pub labels: Vec<LabelView>,
    pub viewer: Option<ProfileViewerState>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LabelView {
    pub val: String,
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub neg: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileViewerState {
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub blocked_by: bool,
    pub blocking: Option<String>,
    pub following: Option<String>,
    pub followed_by: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostViewerState {
    pub like: Option<String>,
    pub repost: Option<String>,
    #[serde(default)]
    pub thread_muted: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostView {
    pub uri: String,
    pub cid: String,
    pub author: ProfileView,
    pub record: Value,
    pub embed: Option<Value>,
    #[serde(default)]
    pub reply_count: u64,
    #[serde(default)]
    pub repost_count: u64,
    #[serde(default)]
    pub like_count: u64,
    #[serde(default)]
    pub quote_count: u64,
    pub indexed_at: Option<String>,
    pub viewer: Option<PostViewerState>,
    #[serde(default)]
    pub labels: Vec<LabelView>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeedViewPost {
    pub post: PostView,
    pub reason: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeedResponse {
    #[serde(default)]
    pub feed: Vec<FeedViewPost>,
    pub cursor: Option<String>,
}

/// What a quoted post looks like inside an embed. Same data as a post view, other field names.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewRecord {
    uri: String,
    cid: String,
    author: ProfileView,
    value: Value,
    #[serde(default)]
    embeds: Vec<Value>,
    #[serde(default)]
    labels: Vec<LabelView>,
    indexed_at: Option<String>,
    #[serde(default)]
    reply_count: u64,
    #[serde(default)]
    repost_count: u64,
    #[serde(default)]
    like_count: u64,
    #[serde(default)]
    quote_count: u64,
}

pub fn map_profile(p: &ProfileView) -> Profile {
    let viewer = p.viewer.clone().unwrap_or_default();
    Profile {
        network: Network::Bluesky,
        remote_id: RemoteId(p.did.clone()),
        handle: p.handle.clone(),
        display_name: p.display_name.clone().filter(|n| !n.trim().is_empty()),
        avatar_url: p.avatar.clone(),
        banner_url: p.banner.clone(),
        bio: p
            .description
            .as_deref()
            .filter(|d| !d.trim().is_empty())
            .map(RichText::from_plain),
        followers: p.followers_count,
        following: p.follows_count,
        posts: p.posts_count,
        is_bot: false,
        viewer: ProfileViewer {
            following: viewer.following.is_some(),
            requested: false,
            followed_by: viewer.followed_by.is_some(),
            muted: viewer.muted,
            blocked: viewer.blocking.is_some(),
            blocked_by: viewer.blocked_by,
        },
        labels: labels(&p.labels),
    }
}

fn labels(list: &[LabelView]) -> Vec<ContentLabel> {
    list.iter()
        .filter(|l| !l.neg)
        .map(|l| ContentLabel {
            value: l.val.clone(),
            source: l.src.clone(),
        })
        .collect()
}

pub fn map_post(p: &PostView) -> Result<Post, AtprotoError> {
    let viewer = p.viewer.clone().unwrap_or_default();
    build_post(
        Parts {
            uri: &p.uri,
            cid: &p.cid,
            author: &p.author,
            record: &p.record,
            embed: p.embed.as_ref(),
            indexed_at: p.indexed_at.as_deref(),
            labels: &p.labels,
            counts: Counts {
                replies: p.reply_count,
                boosts: p.repost_count,
                likes: p.like_count,
                quotes: p.quote_count,
            },
            viewer: PostViewer {
                liked: viewer.like.is_some(),
                boosted: viewer.repost.is_some(),
                bookmarked: false,
                muted_thread: viewer.thread_muted,
                like_record: viewer.like,
                boost_record: viewer.repost,
            },
        },
        0,
    )
}

struct Parts<'a> {
    uri: &'a str,
    cid: &'a str,
    author: &'a ProfileView,
    record: &'a Value,
    embed: Option<&'a Value>,
    indexed_at: Option<&'a str>,
    labels: &'a [LabelView],
    counts: Counts,
    viewer: PostViewer,
}

fn build_post(parts: Parts<'_>, depth: u8) -> Result<Post, AtprotoError> {
    let created = parts
        .record
        .get("createdAt")
        .and_then(Value::as_str)
        .and_then(Timestamp::parse_rfc3339)
        .or_else(|| parts.indexed_at.and_then(Timestamp::parse_rfc3339))
        .ok_or_else(|| AtprotoError::BadResponse("a post has no usable time".to_owned()))?;
    let text = parts
        .record
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let embedded = parts.embed.map(|e| embedded(e, depth)).unwrap_or_default();
    let warning = content_warning(parts.labels);
    Ok(Post {
        network: Network::Bluesky,
        id: RemoteId(parts.uri.to_owned()),
        cid: Some(parts.cid.to_owned()),
        url: post_url(parts.uri, &parts.author.handle),
        author: map_profile(parts.author),
        created_at: created,
        edited_at: None,
        text: rich_text(text, parts.record.get("facets")),
        languages: parts
            .record
            .get("langs")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        content_warning: warning,
        media: embedded.media,
        card: embedded.card,
        poll: None,
        quote: embedded.quote,
        reply: reply_ref(parts.record),
        boosted_by: None,
        visibility: Visibility::Public,
        counts: parts.counts,
        viewer: parts.viewer,
        labels: labels(parts.labels),
    })
}

/// `https://bsky.app/profile/<handle>/post/<rkey>` for an `at://` post URI.
fn post_url(uri: &str, handle: &str) -> Option<String> {
    let rest = uri.strip_prefix("at://")?;
    let mut parts = rest.split('/');
    let _repo = parts.next()?;
    if parts.next()? != "app.bsky.feed.post" {
        return None;
    }
    let rkey = parts.next().filter(|r| !r.is_empty())?;
    Some(format!("https://bsky.app/profile/{handle}/post/{rkey}"))
}

fn content_warning(list: &[LabelView]) -> Option<ContentWarning> {
    let text = list
        .iter()
        .filter(|l| !l.neg)
        .find_map(|l| match l.val.as_str() {
            "porn" | "sexual" => Some("Adult content"),
            "nudity" => Some("Nudity"),
            "graphic-media" | "gore" => Some("Graphic media"),
            _ => None,
        })?;
    Some(ContentWarning {
        text: text.to_owned(),
        sensitive_media: true,
    })
}

fn reply_ref(record: &Value) -> Option<ReplyRef> {
    let reply = record.get("reply")?;
    let pick = |name: &str| -> Option<(String, Option<String>)> {
        let r = reply.get(name)?;
        let uri = r.get("uri")?.as_str()?.to_owned();
        Some((uri, r.get("cid").and_then(Value::as_str).map(str::to_owned)))
    };
    let (parent, parent_cid) = pick("parent")?;
    let (root, root_cid) = pick("root")?;
    Some(ReplyRef {
        parent: RemoteId(parent),
        parent_cid,
        root: RemoteId(root),
        root_cid,
    })
}

#[derive(Default)]
struct Embedded {
    media: Vec<Media>,
    card: Option<LinkCard>,
    quote: Option<Box<QuotedPost>>,
}

fn embedded(embed: &Value, depth: u8) -> Embedded {
    let kind = embed.get("$type").and_then(Value::as_str).unwrap_or("");
    let mut out = Embedded::default();
    if kind.starts_with("app.bsky.embed.images") {
        out.media = images(embed);
    } else if kind.starts_with("app.bsky.embed.video") {
        out.media = video(embed).into_iter().collect();
    } else if kind.starts_with("app.bsky.embed.external") {
        out.card = card(embed);
    } else if kind.starts_with("app.bsky.embed.recordWithMedia") {
        if let Some(media) = embed.get("media") {
            let inner = embedded(media, depth);
            out.media = inner.media;
            out.card = inner.card;
        }
        out.quote = embed.get("record").and_then(|r| quote(r, depth));
    } else if kind.starts_with("app.bsky.embed.record") {
        out.quote = quote(embed, depth);
    }
    out
}

fn dimensions(v: &Value) -> (Option<u32>, Option<u32>) {
    let side = |name: &str| {
        v.get("aspectRatio")
            .and_then(|a| a.get(name))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    (side("width"), side("height"))
}

fn alt(v: &Value) -> Option<String> {
    v.get("alt")
        .and_then(Value::as_str)
        .filter(|a| !a.trim().is_empty())
        .map(str::to_owned)
}

fn images(embed: &Value) -> Vec<Media> {
    embed
        .get("images")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|img| {
                    let url = img.get("fullsize")?.as_str()?.to_owned();
                    let (width, height) = dimensions(img);
                    Some(Media {
                        kind: MediaKind::Image,
                        url,
                        preview_url: img.get("thumb").and_then(Value::as_str).map(str::to_owned),
                        alt: alt(img),
                        width,
                        height,
                        duration_ms: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn video(embed: &Value) -> Option<Media> {
    let (width, height) = dimensions(embed);
    Some(Media {
        kind: MediaKind::Video,
        url: embed.get("playlist")?.as_str()?.to_owned(),
        preview_url: embed
            .get("thumbnail")
            .and_then(Value::as_str)
            .map(str::to_owned),
        alt: alt(embed),
        width,
        height,
        duration_ms: None,
    })
}

fn card(embed: &Value) -> Option<LinkCard> {
    let ext = embed.get("external")?;
    let text = |name: &str| {
        ext.get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let url = text("uri");
    if url.is_empty() {
        return None;
    }
    Some(LinkCard {
        url,
        title: text("title"),
        description: text("description"),
        image_url: ext.get("thumb").and_then(Value::as_str).map(str::to_owned),
    })
}

fn quote(embed: &Value, depth: u8) -> Option<Box<QuotedPost>> {
    let record = embed.get("record")?;
    let kind = record.get("$type").and_then(Value::as_str).unwrap_or("");
    let state = if kind.ends_with("#viewRecord") {
        if depth >= MAX_QUOTE_DEPTH {
            QuotedPost::Hidden {
                reason: "A quote nested too deep to show here.".to_owned(),
            }
        } else {
            let view: ViewRecord = serde_json::from_value(record.clone()).ok()?;
            let post = build_post(
                Parts {
                    uri: &view.uri,
                    cid: &view.cid,
                    author: &view.author,
                    record: &view.value,
                    embed: view.embeds.first(),
                    indexed_at: view.indexed_at.as_deref(),
                    labels: &view.labels,
                    counts: Counts {
                        replies: view.reply_count,
                        boosts: view.repost_count,
                        likes: view.like_count,
                        quotes: view.quote_count,
                    },
                    viewer: PostViewer::default(),
                },
                depth + 1,
            )
            .ok()?;
            QuotedPost::Available {
                post: Box::new(post),
            }
        }
    } else if kind.ends_with("#viewNotFound") {
        QuotedPost::Deleted
    } else if kind.ends_with("#viewBlocked") {
        QuotedPost::Blocked
    } else if kind.ends_with("#viewDetached") {
        QuotedPost::Hidden {
            reason: "The author removed this quote.".to_owned(),
        }
    } else {
        return None;
    };
    Some(Box::new(state))
}

struct Facet<'a> {
    start: usize,
    end: usize,
    feature: &'a Value,
}

/// Turn post text and its facets into rich text. Facet offsets count UTF-8 bytes. A facet
/// that is out of range, cuts a character in half, or overlaps an earlier one is ignored.
pub fn rich_text(text: &str, facets: Option<&Value>) -> RichText {
    let mut list: Vec<Facet<'_>> = facets
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|f| {
                    let index = f.get("index")?;
                    let start = usize::try_from(index.get("byteStart")?.as_u64()?).ok()?;
                    let end = usize::try_from(index.get("byteEnd")?.as_u64()?).ok()?;
                    let feature = f.get("features")?.as_array()?.first()?;
                    (start < end && text.is_char_boundary(start) && text.is_char_boundary(end))
                        .then_some(Facet {
                            start,
                            end,
                            feature,
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|f| f.start);

    let mut inlines = Vec::new();
    let mut cursor = 0;
    for facet in list {
        if facet.start < cursor || facet.end > text.len() {
            continue;
        }
        let Some(label) = text.get(facet.start..facet.end) else {
            continue;
        };
        push_plain(
            &mut inlines,
            text.get(cursor..facet.start).unwrap_or_default(),
        );
        inlines.push(facet_inline(facet.feature, label));
        cursor = facet.end;
    }
    push_plain(&mut inlines, text.get(cursor..).unwrap_or_default());
    if inlines.is_empty() {
        return RichText::default();
    }
    RichText {
        blocks: vec![kokofeed_model::Block::Paragraph { inlines }],
    }
}

fn facet_inline(feature: &Value, label: &str) -> Inline {
    let kind = feature.get("$type").and_then(Value::as_str).unwrap_or("");
    let field = |name: &str| feature.get(name).and_then(Value::as_str);
    if kind.ends_with("#link") {
        if let Some(uri) =
            field("uri").filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        {
            return Inline::Link {
                text: label.to_owned(),
                url: uri.to_owned(),
            };
        }
    } else if kind.ends_with("#mention") {
        if let Some(did) = field("did") {
            return Inline::Mention {
                label: label.to_owned(),
                target: did.to_owned(),
            };
        }
    } else if kind.ends_with("#tag") {
        if let Some(tag) = field("tag") {
            // Bluesky's own appview is where a tag is listed, and the facet carries no link of its own.
            return Inline::Hashtag {
                tag: tag.to_owned(),
                target: format!("https://bsky.app/hashtag/{}", tag.to_owned()),
            };
        }
    }
    Inline::plain(label)
}

fn push_plain(out: &mut Vec<Inline>, text: &str) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push(Inline::LineBreak);
        }
        if !line.is_empty() {
            out.push(Inline::plain(line));
        }
    }
}

pub fn map_feed(response: &FeedResponse) -> FeedPage {
    let posts = response
        .feed
        .iter()
        .filter_map(|item| {
            let mut post = map_post(&item.post).ok()?;
            if let Some(by) = item
                .reason
                .as_ref()
                .filter(|r| {
                    r.get("$type")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t.ends_with("#reasonRepost"))
                })
                .and_then(|r| r.get("by"))
                .and_then(|b| serde_json::from_value::<ProfileView>(b.clone()).ok())
            {
                post.boosted_by = Some(map_profile(&by));
            }
            Some(post)
        })
        .collect();
    FeedPage {
        posts,
        next_cursor: response.cursor.clone().filter(|c| !c.is_empty()),
    }
}

fn thread_node(v: &Value) -> ThreadNode {
    let kind = v.get("$type").and_then(Value::as_str).unwrap_or("");
    if kind.ends_with("#threadViewPost") {
        let post = v
            .get("post")
            .and_then(|p| serde_json::from_value::<PostView>(p.clone()).ok())
            .and_then(|p| map_post(&p).ok());
        return match post {
            Some(post) => ThreadNode::Post {
                post: Box::new(post),
            },
            None => ThreadNode::NotFound,
        };
    }
    if kind.ends_with("#blockedPost") {
        ThreadNode::Blocked
    } else {
        ThreadNode::NotFound
    }
}

fn thread_replies(v: &Value) -> Vec<ThreadReply> {
    v.get("replies")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|r| ThreadReply {
                    node: thread_node(r),
                    replies: thread_replies(r),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Map a `getPostThread` answer. Ancestors run from the root down to the post's parent.
pub fn map_thread(thread: &Value) -> Thread {
    let mut ancestors = Vec::new();
    let mut up = thread.get("parent");
    while let Some(parent) = up {
        ancestors.push(thread_node(parent));
        up = parent.get("parent");
    }
    ancestors.reverse();
    Thread {
        ancestors,
        focus: thread_node(thread),
        replies: thread_replies(thread),
    }
}
