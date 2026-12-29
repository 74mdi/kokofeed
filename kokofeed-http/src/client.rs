use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use kokofeed_model::Timestamp;

use crate::error::NetError;
use crate::types::{Request, Response, Transport};

pub const MAX_ATTEMPTS: u32 = 4;
const BACKOFF_BASE_MS: u64 = 500;
const BACKOFF_CAP_MS: u64 = 30_000;
/// A wait longer than this is reported to the person instead of blocking a request.
const MAX_WAIT_SECS: u64 = 60;

/// Adds a User-Agent, retries with backoff and jitter, and honours the
/// rate-limit headers of Mastodon and Bluesky servers.
pub struct Client<T: Transport> {
    transport: T,
    user_agent: String,
    /// Host to the time (ms since epoch) before which we hold requests back.
    cooldowns: Mutex<HashMap<String, i64>>,
}

impl<T: Transport> Client<T> {
    /// `user_agent` should name the app, its version and a contact URL.
    pub fn new(transport: T, user_agent: &str) -> Client<T> {
        Client {
            transport,
            user_agent: user_agent.to_owned(),
            cooldowns: Mutex::new(HashMap::new()),
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub async fn execute(&self, mut req: Request) -> Result<Response, NetError> {
        if !req
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
        {
            req.headers
                .push(("User-Agent".into(), self.user_agent.clone()));
        }
        let host = url::Url::parse(&req.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .ok_or(NetError::InvalidUrl)?;
        self.wait_for_cooldown(&host).await?;
        let may_repeat = req.method.is_idempotent() || req.retry_safe;
        let mut attempt = 1;
        loop {
            let last = attempt >= MAX_ATTEMPTS;
            match self.transport.send(&req).await {
                Ok(resp) if resp.status == 429 => {
                    let wait = retry_after_secs(&resp)
                        .unwrap_or_else(|| self.backoff_ms(attempt) / 1000 + 1);
                    if last || wait > MAX_WAIT_SECS {
                        return Err(NetError::RateLimited {
                            retry_after_secs: wait,
                        });
                    }
                    self.transport.sleep(Duration::from_secs(wait)).await;
                }
                Ok(resp) if resp.status >= 500 && may_repeat && !last => {
                    self.transport
                        .sleep(Duration::from_millis(self.backoff_ms(attempt)))
                        .await;
                }
                Ok(resp) => {
                    self.note_rate_limit(&host, &resp);
                    return Ok(resp);
                }
                Err(NetError::NotSent(_)) if !last => {
                    self.transport
                        .sleep(Duration::from_millis(self.backoff_ms(attempt)))
                        .await;
                }
                Err(NetError::Unreachable(_) | NetError::Timeout) if may_repeat && !last => {
                    self.transport
                        .sleep(Duration::from_millis(self.backoff_ms(attempt)))
                        .await;
                }
                Err(e) => return Err(e),
            }
            attempt += 1;
        }
    }

    /// Exponential backoff with jitter: half to all of the step, capped.
    fn backoff_ms(&self, attempt: u32) -> u64 {
        let step = BACKOFF_BASE_MS
            .saturating_mul(1u64 << (attempt - 1).min(16))
            .min(BACKOFF_CAP_MS);
        let jitter = self.transport.random().clamp(0.0, 1.0);
        (step as f64 * (0.5 + jitter / 2.0)) as u64
    }

    async fn wait_for_cooldown(&self, host: &str) -> Result<(), NetError> {
        let until = self
            .cooldowns
            .lock()
            .map(|m| m.get(host).copied())
            .unwrap_or(None);
        let Some(until) = until else { return Ok(()) };
        let wait_ms = until - self.transport.now_ms();
        if wait_ms <= 0 {
            return Ok(());
        }
        let secs = (wait_ms as u64).div_ceil(1000);
        if secs > MAX_WAIT_SECS {
            return Err(NetError::RateLimited {
                retry_after_secs: secs,
            });
        }
        self.transport
            .sleep(Duration::from_millis(wait_ms as u64))
            .await;
        Ok(())
    }

    /// When a server says no requests are left, hold the next ones until its window resets.
    fn note_rate_limit(&self, host: &str, resp: &Response) {
        let remaining = resp
            .header("x-ratelimit-remaining")
            .or_else(|| resp.header("ratelimit-remaining"))
            .and_then(|v| v.trim().parse::<u64>().ok());
        if remaining != Some(0) {
            return;
        }
        let reset_ms = resp
            .header("x-ratelimit-reset")
            .and_then(|v| Timestamp::parse_rfc3339(v.trim()))
            .map(|t| t.0)
            .or_else(|| {
                resp.header("ratelimit-reset")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .map(|s| s.saturating_mul(1000))
            });
        if let (Some(reset), Ok(mut map)) = (reset_ms, self.cooldowns.lock()) {
            map.insert(host.to_owned(), reset);
        }
    }
}

/// `Retry-After` in whole seconds. The HTTP-date form is ignored and backoff is used instead.
fn retry_after_secs(resp: &Response) -> Option<u64> {
    resp.header("retry-after")?.trim().parse().ok()
}
