use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::error::NetError;

/// A boxed future. Native builds need `Send` so the core can run on a thread pool.
/// The web build runs on one thread and its futures cannot be `Send`.
#[cfg(not(target_arch = "wasm32"))]
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
#[cfg(target_arch = "wasm32")]
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    /// Repeating the request cannot change the outcome.
    pub fn is_idempotent(self) -> bool {
        !matches!(self, Method::Post | Method::Patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// A POST that can be sent twice without changing the outcome: either it carries an
    /// idempotency key, or it sets a state the server ends in the same way however often it
    /// arrives.
    pub retry_safe: bool,
    pub limits: Limits,
}

impl Request {
    pub fn get(url: &str) -> Request {
        Request {
            method: Method::Get,
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            retry_safe: false,
            limits: Limits::default(),
        }
    }

    pub fn post(url: &str, body: Vec<u8>) -> Request {
        Request {
            method: Method::Post,
            body,
            ..Request::get(url)
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Mark the request safe to repeat: an idempotency key the server honours, or an action that
    /// ends in the same state however many times it arrives.
    pub fn retry_safe(mut self) -> Request {
        self.retry_safe = true;
        self
    }

    pub fn limits(mut self, limits: Limits) -> Request {
        self.limits = limits;
        self
    }
}

/// Per-request bounds the transport must enforce while reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_body: usize,
    pub timeout: Duration,
    /// Redirects followed, over https only. Zero makes any redirect an error.
    pub max_redirects: u8,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_body: 8 * 1024 * 1024,
            timeout: Duration::from_secs(30),
            max_redirects: 5,
        }
    }
}

impl Limits {
    /// Small JSON documents such as server metadata: 256 KiB, 10 seconds, no redirects.
    pub fn metadata() -> Limits {
        Limits {
            max_body: 256 * 1024,
            timeout: Duration::from_secs(10),
            max_redirects: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What a platform has to provide. Native builds use reqwest, the web build uses `fetch`,
/// and tests use a scripted fake, so protocol code never touches a socket directly.
pub trait Transport: Send + Sync {
    /// Send one request. The transport enforces `req.limits` and the address rules.
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>>;
    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()>;
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
    /// A random number in `0.0..1.0`, used for backoff jitter.
    fn random(&self) -> f64;
}

/// One transport shared by several clients, for example one per signed-in account.
impl<T: Transport + ?Sized> Transport for std::sync::Arc<T> {
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>> {
        (**self).send(req)
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        (**self).sleep(duration)
    }

    fn now_ms(&self) -> i64 {
        (**self).now_ms()
    }

    fn random(&self) -> f64 {
        (**self).random()
    }
}
