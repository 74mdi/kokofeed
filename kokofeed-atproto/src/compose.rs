//! Writing a post: links, tags and mentions become facets, images are uploaded first, and a
//! reply or quote carries the content ids the server needs.

use kokofeed_http::Transport;
use kokofeed_model::ReplyRef;
use serde_json::{json, Value};
use url::Url;

use crate::api::{rfc3339, BlueskyApi, RecordRef};
use crate::error::AtprotoError;
use crate::identity::{is_valid_handle, resolve_handle};

const MAX_IMAGES: usize = 4;
const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

/// A picture to attach. The server wants alt text kept with the image, so it travels together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageUpload {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub alt: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Everything one new post needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub reply: Option<ReplyRef>,
    pub quote: Option<RecordRef>,
    pub images: Vec<ImageUpload>,
    pub languages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Span {
    Link(String),
    Tag(String),
    Mention(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub start: usize,
    pub end: usize,
    pub span: Span,
}

fn before(text: &str, at: usize) -> Option<char> {
    text.get(..at).and_then(|s| s.chars().next_back())
}

fn starts_a_word(text: &str, at: usize) -> bool {
    match before(text, at) {
        None => true,
        Some(c) => c.is_whitespace() || "([{\"'".contains(c),
    }
}

fn trim_url_end(url: &str) -> &str {
    let mut end = url.len();
    while let Some(last) = url.get(..end).and_then(|s| s.chars().next_back()) {
        let cut = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' => true,
            ')' | ']' | '}' => {
                let open = match last {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                let kept = url.get(..end).unwrap_or_default();
                kept.matches(last).count() > kept.matches(open).count()
            }
            _ => false,
        };
        if !cut {
            break;
        }
        end -= last.len_utf8();
    }
    url.get(..end).unwrap_or_default()
}

/// Find links, hashtags and mentions. Offsets are UTF-8 byte positions, as the protocol wants.
pub(crate) fn find_spans(text: &str) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let overlaps = |found: &[Found], start: usize, end: usize| {
        found.iter().any(|f| start < f.end && f.start < end)
    };

    let mut from = 0;
    while let Some(rel) = text.get(from..).and_then(|t| t.find("http")) {
        let start = from + rel;
        from = start + 4;
        let tail = text.get(start..).unwrap_or_default();
        if !(tail.starts_with("https://") || tail.starts_with("http://"))
            || !starts_a_word(text, start)
        {
            continue;
        }
        let run = tail.split(char::is_whitespace).next().unwrap_or_default();
        let url = trim_url_end(run);
        if Url::parse(url).is_ok_and(|u| u.host_str().is_some()) {
            let end = start + url.len();
            found.push(Found {
                start,
                end,
                span: Span::Link(url.to_owned()),
            });
            from = end;
        }
    }

    for (at, ch) in text.char_indices() {
        if (ch != '#' && ch != '@') || !starts_a_word(text, at) {
            continue;
        }
        let body_start = at + 1;
        let body: String = text
            .get(body_start..)
            .unwrap_or_default()
            .chars()
            .take_while(|c| {
                c.is_alphanumeric() || *c == '_' || (ch == '@' && (*c == '.' || *c == '-'))
            })
            .collect();
        let body = if ch == '@' {
            body.trim_end_matches(['.', '-']).to_owned()
        } else {
            body
        };
        let end = body_start + body.len();
        if body.is_empty() || overlaps(&found, at, end) {
            continue;
        }
        if ch == '#' {
            if body.chars().count() <= 64 && !body.chars().all(|c| c.is_ascii_digit()) {
                found.push(Found {
                    start: at,
                    end,
                    span: Span::Tag(body),
                });
            }
        } else if is_valid_handle(&body.to_ascii_lowercase()) {
            found.push(Found {
                start: at,
                end,
                span: Span::Mention(body.to_ascii_lowercase()),
            });
        }
    }
    found.sort_by_key(|f| f.start);
    found
}

fn facet(start: usize, end: usize, feature: Value) -> Value {
    json!({ "index": { "byteStart": start, "byteEnd": end }, "features": [feature] })
}

impl<T: Transport> BlueskyApi<'_, T> {
    /// Upload one image and return the blob the post record points to.
    async fn upload_image(&self, image: &ImageUpload) -> Result<Value, AtprotoError> {
        let answer: Value = self
            .client
            .upload(
                "com.atproto.repo.uploadBlob",
                &image.mime,
                image.bytes.clone(),
            )
            .await?;
        let blob = answer
            .get("blob")
            .cloned()
            .ok_or_else(|| AtprotoError::BadResponse("the upload answer had no blob".to_owned()))?;
        let mut entry = json!({ "alt": image.alt, "image": blob });
        if let (Some(w), Some(h), Some(map)) = (image.width, image.height, entry.as_object_mut()) {
            if w > 0 && h > 0 {
                map.insert("aspectRatio".to_owned(), json!({ "width": w, "height": h }));
            }
        }
        Ok(entry)
    }

    async fn facets(&self, text: &str) -> Result<Vec<Value>, AtprotoError> {
        let mut out = Vec::new();
        for f in find_spans(text) {
            let feature = match f.span {
                Span::Link(uri) => json!({ "$type": "app.bsky.richtext.facet#link", "uri": uri }),
                Span::Tag(tag) => json!({ "$type": "app.bsky.richtext.facet#tag", "tag": tag }),
                Span::Mention(handle) => match resolve_handle(self.client.http(), &handle).await {
                    Ok(did) => json!({ "$type": "app.bsky.richtext.facet#mention", "did": did }),
                    // A name nobody owns stays plain text. Anything else, like a dropped
                    // connection, is a reason not to post something half right.
                    Err(AtprotoError::HandleNotFound | AtprotoError::InvalidHandle) => continue,
                    Err(e) => return Err(e),
                },
            };
            out.push(facet(f.start, f.end, feature));
        }
        Ok(out)
    }

    /// Publish a post. Returns its record, which is also what deletes it.
    pub async fn create_post(&self, draft: &Draft) -> Result<RecordRef, AtprotoError> {
        check_draft(draft)?;
        let mut record = json!({
            "$type": "app.bsky.feed.post",
            "text": draft.text,
            "createdAt": rfc3339(self.client.http().transport().now_ms()),
        });
        let facets = self.facets(&draft.text).await?;
        let mut images = Vec::new();
        for image in &draft.images {
            images.push(self.upload_image(image).await?);
        }
        if let Some(map) = record.as_object_mut() {
            if !facets.is_empty() {
                map.insert("facets".to_owned(), Value::Array(facets));
            }
            if !draft.languages.is_empty() {
                map.insert("langs".to_owned(), json!(draft.languages));
            }
            if let Some(reply) = &draft.reply {
                if let (Some(pc), Some(rc)) = (&reply.parent_cid, &reply.root_cid) {
                    map.insert(
                        "reply".to_owned(),
                        json!({
                            "root": { "uri": reply.root.0, "cid": rc },
                            "parent": { "uri": reply.parent.0, "cid": pc },
                        }),
                    );
                }
            }
            let media = (!images.is_empty())
                .then(|| json!({ "$type": "app.bsky.embed.images", "images": images }));
            let quote = draft.quote.as_ref().map(|q| {
                json!({ "$type": "app.bsky.embed.record", "record": { "uri": q.uri, "cid": q.cid } })
            });
            let embed = match (media, quote) {
                (Some(media), Some(record)) => Some(json!({
                    "$type": "app.bsky.embed.recordWithMedia",
                    "media": media,
                    "record": record,
                })),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            };
            if let Some(embed) = embed {
                map.insert("embed".to_owned(), embed);
            }
        }
        let did = self.client.session().await.did;
        self.client
            .procedure(
                "com.atproto.repo.createRecord",
                &json!({ "repo": did, "collection": "app.bsky.feed.post", "record": record }),
            )
            .await
    }

    pub async fn delete_post(&self, uri: &str) -> Result<(), AtprotoError> {
        self.delete_record(uri).await
    }
}

fn check_draft(draft: &Draft) -> Result<(), AtprotoError> {
    let bad = |why: &str| Err(AtprotoError::InvalidPost(why.to_owned()));
    if draft.text.trim().is_empty() && draft.images.is_empty() {
        return bad("there is nothing to post");
    }
    if draft.images.len() > MAX_IMAGES {
        return bad("a post can carry four images at most");
    }
    if draft
        .images
        .iter()
        .any(|i| i.bytes.is_empty() || !IMAGE_TYPES.contains(&i.mime.as_str()))
    {
        return bad("images must be JPEG, PNG, WebP or GIF and not empty");
    }
    if draft
        .reply
        .as_ref()
        .is_some_and(|r| r.parent_cid.is_none() || r.root_cid.is_none())
    {
        return bad("a reply needs the content ids of both the post and its thread root");
    }
    Ok(())
}
