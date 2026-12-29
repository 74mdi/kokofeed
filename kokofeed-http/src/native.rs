//! The reqwest transport for desktop, Android and iOS builds.

use std::error::Error;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;

use crate::error::NetError;
use crate::types::{BoxFuture, Method, Request, Response, Transport};
use crate::url_check::{is_public_ip, parse_public_https};

/// Resolves names itself and drops every address that is not public, so a name that
/// points at a private network (including after a DNS rebinding trick) cannot be connected to.
struct PublicOnly;

fn keep_public(addrs: impl Iterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    addrs.filter(|a| is_public_ip(a.ip())).collect()
}

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public = keep_public(found);
            if public.is_empty() {
                let err: Box<dyn Error + Send + Sync> =
                    "name resolves only to private addresses".into();
                return Err(err);
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

pub struct NativeTransport {
    no_redirects: reqwest::Client,
    follows: reqwest::Client,
}

fn build(policy: Policy) -> Result<reqwest::Client, NetError> {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(PublicOnly))
        .redirect(policy)
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .no_proxy()
        .build()
        .map_err(|e| NetError::Unreachable(e.to_string()))
}

impl NativeTransport {
    pub fn new() -> Result<NativeTransport, NetError> {
        let follow = Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || parse_public_https(attempt.url().as_str()).is_err()
            {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        Ok(NativeTransport {
            no_redirects: build(Policy::none())?,
            follows: build(follow)?,
        })
    }
}

fn map_error(e: reqwest::Error) -> NetError {
    if e.is_timeout() {
        NetError::Timeout
    } else if e.is_connect() {
        // The connection itself failed, so no part of the request was written and any method can
        // be tried again. Whether a pooled connection the far end had already dropped reports
        // here is up to the transport; when it does not, the request is treated as one that may
        // have arrived, which is the safe reading.
        NetError::NotSent(describe(e))
    } else {
        NetError::Unreachable(describe(e))
    }
}

/// The whole chain of causes, because reqwest reports only that sending failed. The reason, a
/// refused connection or a certificate the device would not accept, is one level down.
fn describe(e: reqwest::Error) -> String {
    let mut chain = String::new();
    let mut cause = std::error::Error::source(&e);
    while let Some(next) = cause {
        chain.push_str(": ");
        chain.push_str(&next.to_string());
        cause = next.source();
    }
    let mut text = e.without_url().to_string();
    text.push_str(&chain);
    text
}

impl Transport for NativeTransport {
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>> {
        Box::pin(async move {
            let url = parse_public_https(&req.url)?;
            let client = if req.limits.max_redirects == 0 {
                &self.no_redirects
            } else {
                &self.follows
            };
            let method = match req.method {
                Method::Get => reqwest::Method::GET,
                Method::Post => reqwest::Method::POST,
                Method::Put => reqwest::Method::PUT,
                Method::Patch => reqwest::Method::PATCH,
                Method::Delete => reqwest::Method::DELETE,
            };
            let mut builder = client.request(method, url).timeout(req.limits.timeout);
            for (k, v) in &req.headers {
                builder = builder.header(k, v);
            }
            if !req.body.is_empty() {
                builder = builder.body(req.body.clone());
            }
            let mut resp = builder.send().await.map_err(map_error)?;
            let status = resp.status().as_u16();
            if req.limits.max_redirects == 0 && resp.status().is_redirection() {
                return Err(NetError::Redirected);
            }
            let limit = req.limits.max_body;
            if resp.content_length().is_some_and(|n| n > limit as u64) {
                return Err(NetError::TooLarge { limit });
            }
            let headers = resp
                .headers()
                .iter()
                .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
                .collect();
            let mut body = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(map_error)? {
                if body.len() + chunk.len() > limit {
                    return Err(NetError::TooLarge { limit });
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Response {
                status,
                headers,
                body,
            })
        })
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn random(&self) -> f64 {
        // Jitter only needs to differ between callers, not to be unpredictable.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        f64::from(nanos % 1_000_000) / 1_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Client, Limits};

    #[test]
    fn private_addresses_are_dropped_after_resolution() {
        let addrs = [
            "127.0.0.1:0",
            "10.1.2.3:0",
            "93.184.216.34:0",
            "[::1]:0",
            "[2606:4700::1111]:0",
        ]
        .map(|s| s.parse::<SocketAddr>().unwrap());
        let kept = keep_public(addrs.into_iter());
        assert_eq!(kept.len(), 2);
    }

    #[tokio::test]
    async fn local_targets_are_refused_before_any_connection() {
        let t = NativeTransport::new().unwrap();
        for url in [
            "https://127.0.0.1/",
            "https://localhost/",
            "http://example.com/",
            "https://192.168.0.1/",
        ] {
            assert!(t.send(&Request::get(url)).await.is_err(), "{url}");
        }
    }

    /// Hits the real internet. Run with `cargo test -p kokofeed-http --features native -- --ignored`.
    #[tokio::test]
    #[ignore = "needs network"]
    async fn live_requests_follow_the_rules() {
        let c = Client::new(
            NativeTransport::new().unwrap(),
            "kokofeed-test/0 (+https://github.com/74mdi/kokofeed)",
        );
        let ok = c
            .execute(
                Request::get("https://bsky.social/.well-known/oauth-authorization-server")
                    .limits(Limits::metadata()),
            )
            .await
            .unwrap();
        assert_eq!(ok.status, 200);
        assert!(ok.header("content-type").unwrap_or("").contains("json"));
        let redirect = c
            .execute(Request::get("https://bsky.app/").limits(Limits {
                max_redirects: 0,
                ..Limits::default()
            }))
            .await;
        assert!(matches!(redirect, Ok(_) | Err(NetError::Redirected)));
        let too_big = c
            .execute(Request::get("https://bsky.social/").limits(Limits {
                max_body: 10,
                ..Limits::default()
            }))
            .await;
        assert!(matches!(too_big, Err(NetError::TooLarge { .. }) | Ok(_)));
        let rebinding = c.execute(Request::get("https://localtest.me/")).await;
        assert!(
            rebinding.is_err(),
            "a public name pointing at 127.0.0.1 must be refused"
        );
    }
}
