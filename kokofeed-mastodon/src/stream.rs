//! Streaming events. The socket itself belongs to the platform layer; this module builds the
//! URL and reads the messages that come over it.

use kokofeed_model::{AccountId, Notification, Post, RemoteId};
use url::Url;

use crate::api::parse_notifications;
use crate::error::MastodonError;
use crate::mapping::parse_status;

/// Which stream to listen to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamKind {
    /// Home timeline and notifications.
    User,
    Public,
    PublicLocal,
    Hashtag(String),
    List(RemoteId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    NewPost(Box<Post>),
    PostEdited(Box<Post>),
    PostDeleted(RemoteId),
    Notification(Box<Notification>),
    /// The person changed their filters elsewhere; reload them.
    FiltersChanged,
    /// An event this version does not use.
    Other(String),
}

/// The WebSocket address for one stream. The access token is not in the URL: send it in the
/// `Sec-WebSocket-Protocol` header, so it stays out of proxy and server logs.
pub fn stream_url(streaming_base: &str, kind: &StreamKind) -> Result<String, MastodonError> {
    let mut url = Url::parse(streaming_base)
        .map_err(|_| MastodonError::BadResponse("the streaming address is not a URL".to_owned()))?;
    if !matches!(url.scheme(), "wss" | "https") {
        return Err(MastodonError::BadResponse(
            "streaming must use an encrypted connection".to_owned(),
        ));
    }
    let _ = url.set_scheme("wss");
    url.set_query(None);
    url.set_path("/api/v1/streaming");
    {
        let mut q = url.query_pairs_mut();
        match kind {
            StreamKind::User => q.append_pair("stream", "user"),
            StreamKind::Public => q.append_pair("stream", "public"),
            StreamKind::PublicLocal => q.append_pair("stream", "public:local"),
            StreamKind::Hashtag(tag) => q.append_pair("stream", "hashtag").append_pair("tag", tag),
            StreamKind::List(id) => q.append_pair("stream", "list").append_pair("list", &id.0),
        };
    }
    Ok(url.into())
}

/// Read one WebSocket text message.
pub fn parse_stream_event(
    message: &str,
    domain: &str,
    account: &AccountId,
) -> Result<StreamEvent, MastodonError> {
    let bad = |what: &str| MastodonError::BadResponse(format!("stream message: {what}"));
    let value: serde_json::Value = serde_json::from_str(message).map_err(|_| bad("not JSON"))?;
    let event = value
        .get("event")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| bad("no event name"))?;
    let payload = value
        .get("payload")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    Ok(match event {
        "update" => StreamEvent::NewPost(Box::new(parse_status(payload.as_bytes(), domain)?)),
        "status.update" => {
            StreamEvent::PostEdited(Box::new(parse_status(payload.as_bytes(), domain)?))
        }
        "delete" if !payload.is_empty() => StreamEvent::PostDeleted(RemoteId(payload.to_owned())),
        "notification" => {
            let wrapped = format!("[{payload}]");
            let mut items = parse_notifications(wrapped.as_bytes(), domain, account)?;
            match items.pop() {
                Some(n) => StreamEvent::Notification(Box::new(n)),
                None => return Err(bad("unreadable notification")),
            }
        }
        "filters_changed" => StreamEvent::FiltersChanged,
        other => StreamEvent::Other(other.to_owned()),
    })
}
