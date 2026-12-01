use kokofeed_http::{Client, Limits, Request, Transport};
use kokofeed_model::Capabilities;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::error::{http_error, MastodonError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Software {
    Mastodon,
    GoToSocial,
    Pleroma,
    Akkoma,
    /// A server that speaks the API but says nothing about what it is. Treated conservatively.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaLimits {
    pub image_size_limit: Option<u64>,
    pub video_size_limit: Option<u64>,
    pub image_matrix_limit: Option<u64>,
    pub supported_mime_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceInfo {
    pub domain: String,
    pub title: String,
    pub software: Software,
    /// The server's own version string, shown as is.
    pub version: String,
    /// The Mastodon-API version number when the string starts with one.
    pub api_version: Option<Version>,
    pub streaming_url: Option<String>,
    /// The server's Web Push public key (base64url), when it offers push.
    pub vapid_key: Option<String>,
    pub capabilities: Capabilities,
    pub media: MediaLimits,
    pub chars_reserved_per_url: u32,
    /// Post formats the server accepts, such as `text/markdown` on GoToSocial. Empty means plain text.
    pub post_formats: Vec<String>,
}

/// A field that does not match the shape we expect becomes `None` instead of failing the whole document.
fn tolerant<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

#[derive(Deserialize, Default)]
struct Raw {
    #[serde(default, deserialize_with = "tolerant")]
    domain: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    uri: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    title: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    version: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    source_url: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    configuration: Option<RawConfig>,
    #[serde(default, deserialize_with = "tolerant")]
    urls: Option<RawUrls>,
    #[serde(default, deserialize_with = "tolerant")]
    max_toot_chars: Option<u32>,
}

#[derive(Deserialize, Default)]
struct RawConfig {
    #[serde(default, deserialize_with = "tolerant")]
    urls: Option<RawUrls>,
    #[serde(default, deserialize_with = "tolerant")]
    statuses: Option<RawStatuses>,
    #[serde(default, deserialize_with = "tolerant")]
    media_attachments: Option<RawMedia>,
    #[serde(default, deserialize_with = "tolerant")]
    polls: Option<RawPolls>,
    #[serde(default, deserialize_with = "tolerant")]
    vapid: Option<RawVapid>,
}

#[derive(Deserialize, Default)]
struct RawUrls {
    #[serde(default, deserialize_with = "tolerant")]
    streaming: Option<String>,
    #[serde(default, deserialize_with = "tolerant")]
    streaming_api: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawStatuses {
    #[serde(default, deserialize_with = "tolerant")]
    max_characters: Option<u32>,
    #[serde(default, deserialize_with = "tolerant")]
    max_media_attachments: Option<u8>,
    #[serde(default, deserialize_with = "tolerant")]
    characters_reserved_per_url: Option<u32>,
    #[serde(default, deserialize_with = "tolerant")]
    supported_mime_types: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
struct RawMedia {
    #[serde(default, deserialize_with = "tolerant")]
    description_limit: Option<u32>,
    #[serde(default, deserialize_with = "tolerant")]
    image_size_limit: Option<u64>,
    #[serde(default, deserialize_with = "tolerant")]
    image_matrix_limit: Option<u64>,
    #[serde(default, deserialize_with = "tolerant")]
    video_size_limit: Option<u64>,
    #[serde(default, deserialize_with = "tolerant")]
    supported_mime_types: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
struct RawPolls {
    #[serde(default, deserialize_with = "tolerant")]
    max_options: Option<u8>,
}

#[derive(Deserialize, Default)]
struct RawVapid {
    #[serde(default, deserialize_with = "tolerant")]
    public_key: Option<String>,
}

/// `4.3.0`, `5.0.0-rc.3+pr-1`, `2.7.2 (compatible; Pleroma 2.6.1)` all start with a version.
pub fn parse_version(text: &str) -> Option<Version> {
    let head: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut parts = head.split('.').map(|p| p.parse::<u32>().ok());
    let major = parts.next()??;
    Some(Version {
        major,
        minor: parts.next().flatten().unwrap_or(0),
        patch: parts.next().flatten().unwrap_or(0),
    })
}

fn detect_software(version: &str, source_url: &str) -> Software {
    let hint = format!("{version} {source_url}").to_ascii_lowercase();
    if hint.contains("gotosocial") {
        Software::GoToSocial
    } else if hint.contains("akkoma") {
        Software::Akkoma
    } else if hint.contains("pleroma") {
        Software::Pleroma
    } else if parse_version(version).is_some_and(|v| v.major == 0) {
        // Mastodon has never had a 0.x release, so this is some other implementation.
        Software::Other
    } else {
        Software::Mastodon
    }
}

/// Read an `/api/v2/instance` document, or the older `/api/v1/instance`. Unknown and
/// malformed fields fall back to Mastodon's defaults. Limits the server reports replace those defaults.
pub fn parse_instance(body: &[u8]) -> Result<InstanceInfo, MastodonError> {
    let raw: Raw = serde_json::from_slice(body).map_err(|_| MastodonError::NotMastodon)?;
    let domain = raw
        .domain
        .or(raw.uri)
        .filter(|d| !d.is_empty())
        .ok_or(MastodonError::NotMastodon)?;
    let version = raw
        .version
        .filter(|v| !v.is_empty())
        .ok_or(MastodonError::NotMastodon)?;
    let software = detect_software(&version, raw.source_url.as_deref().unwrap_or(""));
    let api_version = parse_version(&version);
    let config = raw.configuration.unwrap_or_default();
    let statuses = config.statuses.unwrap_or_default();
    let media = config.media_attachments.unwrap_or_default();
    let urls = config.urls.or(raw.urls).unwrap_or_default();
    let mime = media.supported_mime_types.unwrap_or_default();

    let mut caps = Capabilities::mastodon_default();
    caps.max_chars = statuses
        .max_characters
        .or(raw.max_toot_chars)
        .unwrap_or(caps.max_chars);
    caps.max_media = statuses.max_media_attachments.unwrap_or(caps.max_media);
    caps.max_alt_chars = media.description_limit.unwrap_or(caps.max_alt_chars);
    caps.max_poll_options = config.polls.and_then(|p| p.max_options).unwrap_or(0);
    caps.polls = caps.max_poll_options > 0;
    caps.video = mime.iter().any(|m| m.starts_with("video/"));
    // Features below are known for Mastodon by version. Other software gets the safe
    // answer, so the UI hides a feature we cannot confirm instead of failing on it.
    let mastodon_at_least = |major, minor| {
        software == Software::Mastodon
            && api_version.is_some_and(|v| {
                v >= Version {
                    major,
                    minor,
                    patch: 0,
                }
            })
    };
    caps.edit_posts = mastodon_at_least(3, 5);
    caps.scheduled_posts = mastodon_at_least(2, 7);
    caps.follow_hashtags = mastodon_at_least(4, 0);
    // Mastodon 4.5 added quote posts.
    caps.quotes = mastodon_at_least(4, 5);
    caps.federated_timeline = software != Software::GoToSocial;
    caps.bookmarks = software != Software::GoToSocial || api_version.is_some();

    Ok(InstanceInfo {
        domain,
        title: raw.title.unwrap_or_default(),
        software,
        version,
        api_version,
        streaming_url: urls.streaming.or(urls.streaming_api),
        vapid_key: config.vapid.and_then(|v| v.public_key),
        capabilities: caps,
        media: MediaLimits {
            image_size_limit: media.image_size_limit,
            video_size_limit: media.video_size_limit,
            image_matrix_limit: media.image_matrix_limit,
            supported_mime_types: mime,
        },
        chars_reserved_per_url: statuses.characters_reserved_per_url.unwrap_or(23),
        post_formats: statuses.supported_mime_types.unwrap_or_default(),
    })
}

fn instance_limits() -> Limits {
    Limits {
        max_body: 1024 * 1024,
        timeout: std::time::Duration::from_secs(15),
        max_redirects: 0,
    }
}

/// Ask a server what it is. `origin` must come from `origin_from_input`.
pub async fn fetch_instance<T: Transport>(
    client: &Client<T>,
    origin: &Url,
) -> Result<InstanceInfo, MastodonError> {
    let get = |path: &str| -> Result<Request, MastodonError> {
        let url = origin
            .join(path)
            .map_err(|_| kokofeed_http::NetError::InvalidUrl)?;
        Ok(Request::get(url.as_str())
            .header("Accept", "application/json")
            .limits(instance_limits()))
    };
    let v2 = client.execute(get("/api/v2/instance")?).await?;
    if v2.is_success() {
        return parse_instance(&v2.body);
    }
    if v2.status != 404 {
        return Err(http_error(v2.status, &v2.body));
    }
    let v1 = client.execute(get("/api/v1/instance")?).await?;
    if v1.is_success() {
        parse_instance(&v1.body)
    } else if v1.status == 404 {
        Err(MastodonError::NotMastodon)
    } else {
        Err(http_error(v1.status, &v1.body))
    }
}
