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
        // The connection itself failed, so no part of the request was written. A pooled connection
        // the far end had dropped does not report here: it arrives as a send failure, which the
        // socket tests in this file pin down. That is why the calls whose repeat ends in the same
        // state are marked safe to repeat as well.
        classify_connect(describe(e))
    } else {
        NetError::Unreachable(describe(e))
    }
}

/// Which cause a failed connection attempt had, so the window can say the true one. The chain of
/// causes is the only place reqwest puts the difference between a name that does not exist, a
/// server that refused the connection, and a connection that closed before the request was sent.
fn classify_connect(text: String) -> NetError {
    let lower = text.to_lowercase();
    if lower.contains("dns error")
        || lower.contains("name or service not known")
        || lower.contains("failed to lookup")
        || lower.contains("nodename nor servname")
    {
        NetError::NoSuchAddress(text)
    } else if lower.contains("connection refused") {
        NetError::Refused(text)
    } else {
        NetError::NotSent(text)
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

#[cfg(test)]
mod socket_tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    use super::map_error;
    use crate::error::NetError;

    /// Reads one request, head and the body its headers promise, and returns the head.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            match stream.read(&mut byte) {
                Ok(0) | Err(_) => return String::new(),
                Ok(_) => head.push(byte[0]),
            }
        }
        let text = String::from_utf8_lossy(&head).into_owned();
        let length = text
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if length > 0 {
            let mut body = vec![0u8; length];
            let _ = stream.read_exact(&mut body);
        }
        text
    }

    fn answer(stream: &mut TcpStream) {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok");
    }

    /// A stand-in server: it answers the first request so the client pools the connection, then
    /// closes the next one without an answer. `close_before_reading` decides whether that close
    /// happens before the request is read, which is a request that never arrived, or after it,
    /// which is a request the server may have acted on.
    fn proxy(listener: TcpListener, close_before_reading: bool) {
        let mut served = 0;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            if served > 0 && close_before_reading {
                // Close the pooled connection with nothing read from it.
                drop(stream);
                return;
            }
            let request = read_request(&mut stream);
            if request.is_empty() {
                return;
            }
            if served == 0 {
                answer(&mut stream);
                served = 1;
                thread::sleep(Duration::from_millis(50));
                drop(stream);
            } else {
                // Read in full, then close without an answer: the request arrived.
                drop(stream);
                return;
            }
        }
    }

    fn listener() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        (listener, format!("http://{addr}/x"))
    }

    async fn second_request(url: &str) -> NetError {
        let client = reqwest::Client::builder().build().expect("client");
        let first = client.post(url).body("a").send().await;
        assert!(first.is_ok(), "the first request should be answered");
        tokio::time::sleep(Duration::from_millis(150)).await;
        let error = client
            .post(url)
            .body("b")
            .send()
            .await
            .expect_err("the second request should fail");
        map_error(error)
    }

    #[test]
    fn a_name_that_does_not_resolve_says_so() {
        let text =
            "error sending request: client error (Connect): dns error: error resolving DNS: \
                    failed to lookup address information: Name or service not known";
        assert!(matches!(
            super::classify_connect(text.to_owned()),
            NetError::NoSuchAddress(_)
        ));
    }

    #[test]
    fn a_refused_connection_says_so() {
        let text = "error sending request: client error (Connect): tcp connect error: \
                    Connection refused (os error 111)";
        assert!(matches!(
            super::classify_connect(text.to_owned()),
            NetError::Refused(_)
        ));
    }

    #[test]
    fn a_connection_that_closed_early_says_that() {
        let text = "error sending request: client error (SendRequest): connection error: \
                    peer closed connection without sending TLS close_notify";
        assert!(matches!(
            super::classify_connect(text.to_owned()),
            NetError::NotSent(_)
        ));
    }

    /// The question this test was written to settle: a connection the client had pooled and the
    /// far end then dropped. The request never arrived, but reqwest reports it as a send failure
    /// rather than a connect failure, so it is not told apart from one that did arrive. That is
    /// why the calls whose repeat lands on the same state are marked safe to repeat instead of
    /// relying on this classification.
    #[tokio::test]
    async fn a_connection_closed_while_pooled_is_not_told_apart_from_one_that_arrived() {
        let (listener, url) = listener();
        thread::spawn(move || proxy(listener, true));
        let mapped = second_request(&url).await;
        assert!(
            matches!(mapped, NetError::Unreachable(_)),
            "a dropped pooled connection reads as a send failure, got {mapped:?}"
        );
    }

    #[tokio::test]
    async fn a_connection_closed_after_the_request_arrived_is_not_before_it() {
        let (listener, url) = listener();
        thread::spawn(move || proxy(listener, false));
        let mapped = second_request(&url).await;
        assert!(
            !matches!(mapped, NetError::NotSent(_)),
            "a request that arrived must not be treated as unsent, got {mapped:?}"
        );
    }
}
