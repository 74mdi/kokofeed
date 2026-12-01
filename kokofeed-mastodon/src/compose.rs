//! Media upload and scheduled posts.

use kokofeed_http::{Method, Request, Transport};
use kokofeed_model::{RemoteId, Timestamp};
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::api::{MastodonApi, NewPost};
use crate::error::MastodonError;

/// An uploaded file. Mastodon processes video and large images in the background, so an
/// upload can be accepted before it is ready to attach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedMedia {
    pub id: RemoteId,
    pub ready: bool,
}

/// A post waiting for its time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledPost {
    pub id: RemoteId,
    pub at: Timestamp,
    pub text: String,
}

/// A multipart body with one file part and some text fields.
pub(crate) fn multipart(
    filename: &str,
    mime: &str,
    data: &[u8],
    fields: &[(&str, &str)],
) -> (String, Vec<u8>) {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
            .collect()
    };
    let mut n = 0u32;
    loop {
        let boundary = format!("kokofeed-boundary-{n:08x}");
        let marker = format!("--{boundary}");
        let mut body = Vec::with_capacity(data.len() + 512);
        for (name, value) in fields {
            body.extend_from_slice(
                format!(
                    "{marker}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n",
                    clean(name),
                    value.replace("\r\n", "\n")
                )
                .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!(
                "{marker}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                clean(filename),
                clean(mime)
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n{marker}--\r\n").as_bytes());
        let clash = data.windows(marker.len()).any(|w| w == marker.as_bytes())
            || fields.iter().any(|(_, v)| v.contains(&marker));
        if !clash {
            return (format!("multipart/form-data; boundary={boundary}"), body);
        }
        n += 1;
    }
}

/// RFC 3339 in UTC with millisecond precision, for example `2026-12-01T13:25:00.000Z`.
pub(crate) fn format_rfc3339(t: Timestamp) -> String {
    let ms = t.0.rem_euclid(1000);
    let secs = t.0.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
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
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[derive(Deserialize)]
struct WireMediaId {
    id: String,
}

#[derive(Deserialize)]
struct WireScheduled {
    id: String,
    scheduled_at: String,
    #[serde(default)]
    params: WireParams,
}

#[derive(Deserialize, Default)]
struct WireParams {
    #[serde(default)]
    text: String,
}

fn scheduled_from(w: WireScheduled) -> Result<ScheduledPost, MastodonError> {
    let at = Timestamp::parse_rfc3339(&w.scheduled_at).ok_or_else(|| {
        MastodonError::BadResponse("scheduled post has an unreadable time".to_owned())
    })?;
    Ok(ScheduledPost {
        id: RemoteId(w.id),
        at,
        text: w.params.text,
    })
}

impl<T: Transport> MastodonApi<T> {
    /// Upload a file. The server answers 200 when the file is ready and 202 while it is still
    /// processing; call [`MastodonApi::media_ready`] until it says ready.
    pub async fn upload_media(
        &self,
        filename: &str,
        mime: &str,
        data: &[u8],
        alt: Option<&str>,
    ) -> Result<UploadedMedia, MastodonError> {
        let mut fields = Vec::new();
        if let Some(alt) = alt.filter(|a| !a.is_empty()) {
            fields.push(("description", alt));
        }
        let (content_type, body) = multipart(filename, mime, data, &fields);
        let url = self.url(&["api", "v2", "media"], &[])?;
        let mut req = Request::post(&url, body).header("Content-Type", &content_type);
        req.limits.timeout = Duration::from_secs(180);
        let res = self.send(req).await?;
        let wire: WireMediaId = serde_json::from_slice(&res.body)
            .map_err(|e| MastodonError::BadResponse(format!("media: {e}")))?;
        Ok(UploadedMedia {
            id: RemoteId(wire.id),
            ready: res.status == 200,
        })
    }

    /// Whether an upload has finished processing. A 206 means it has not.
    pub async fn media_ready(&self, id: &RemoteId) -> Result<bool, MastodonError> {
        let res = self.get(&["api", "v1", "media", &id.0], &[]).await?;
        Ok(res.status == 200)
    }

    /// Change the description of an upload that is not attached to a post yet.
    pub async fn set_media_alt(&self, id: &RemoteId, alt: &str) -> Result<(), MastodonError> {
        #[derive(Serialize)]
        struct Body<'a> {
            description: &'a str,
        }
        let url = self.url(&["api", "v1", "media", &id.0], &[])?;
        let req = self.json_request(Method::Put, &url, &Body { description: alt })?;
        self.send(req).await.map(|_| ())
    }

    /// Queue a post for later. Scheduling needs the server's scheduled-posts feature, and the
    /// time has to be at least five minutes ahead.
    pub async fn schedule(
        &self,
        post: &NewPost,
        at: Timestamp,
        idempotency_key: &str,
    ) -> Result<ScheduledPost, MastodonError> {
        let mut body = serde_json::to_value(self.status_body(post))
            .map_err(|e| MastodonError::BadResponse(format!("request body: {e}")))?;
        if let Some(map) = body.as_object_mut() {
            map.insert("scheduled_at".to_owned(), format_rfc3339(at).into());
        }
        let url = self.url(&["api", "v1", "statuses"], &[])?;
        let req = self
            .json_request(Method::Post, &url, &body)?
            .header("Idempotency-Key", idempotency_key)
            .retry_safe();
        let res = self.send(req).await?;
        let wire: WireScheduled = serde_json::from_slice(&res.body)
            .map_err(|e| MastodonError::BadResponse(format!("scheduled post: {e}")))?;
        scheduled_from(wire)
    }

    pub async fn scheduled_posts(&self) -> Result<Vec<ScheduledPost>, MastodonError> {
        let res = self.get(&["api", "v1", "scheduled_statuses"], &[]).await?;
        let wire: Vec<WireScheduled> = serde_json::from_slice(&res.body)
            .map_err(|e| MastodonError::BadResponse(format!("scheduled posts: {e}")))?;
        wire.into_iter().map(scheduled_from).collect()
    }

    pub async fn cancel_scheduled(&self, id: &RemoteId) -> Result<(), MastodonError> {
        let mut req = Request::get(&self.url(&["api", "v1", "scheduled_statuses", &id.0], &[])?);
        req.method = Method::Delete;
        self.send(req).await.map(|_| ())
    }
}
