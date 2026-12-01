use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use super::*;

/// A transport that plays back scripted answers and records what was asked and how long it waited.
struct Fake {
    script: Mutex<VecDeque<Result<Response, NetError>>>,
    sent: Mutex<Vec<Request>>,
    slept: Mutex<Vec<Duration>>,
    now: i64,
}

impl Fake {
    fn new(script: Vec<Result<Response, NetError>>) -> Fake {
        Fake {
            script: Mutex::new(script.into()),
            sent: Mutex::default(),
            slept: Mutex::default(),
            now: 1_000_000,
        }
    }
    fn slept_ms(&self) -> Vec<u128> {
        self.slept
            .lock()
            .unwrap()
            .iter()
            .map(Duration::as_millis)
            .collect()
    }
}

impl Transport for Fake {
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>> {
        self.sent.lock().unwrap().push(req.clone());
        let next = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(NetError::Unreachable("script ran out".into())));
        Box::pin(async move { next })
    }
    fn sleep(&self, d: Duration) -> BoxFuture<'_, ()> {
        self.slept.lock().unwrap().push(d);
        Box::pin(async {})
    }
    fn now_ms(&self) -> i64 {
        self.now
    }
    fn random(&self) -> f64 {
        1.0
    }
}

fn resp(status: u16, headers: &[(&str, &str)]) -> Result<Response, NetError> {
    Ok(Response {
        status,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: Vec::new(),
    })
}

fn client(script: Vec<Result<Response, NetError>>) -> Client<Fake> {
    Client::new(Fake::new(script), "kokofeed-test/0 (+https://example.test)")
}

#[tokio::test]
async fn adds_user_agent_once() {
    let c = client(vec![resp(200, &[])]);
    c.execute(Request::get("https://a.example/x"))
        .await
        .unwrap();
    let headers = c.transport().sent.lock().unwrap()[0].headers.clone();
    assert_eq!(
        headers,
        [(
            "User-Agent".to_string(),
            "kokofeed-test/0 (+https://example.test)".to_string()
        )]
    );
    let c = client(vec![resp(200, &[])]);
    c.execute(Request::get("https://a.example/x").header("user-agent", "mine"))
        .await
        .unwrap();
    assert_eq!(c.transport().sent.lock().unwrap()[0].headers.len(), 1);
}

#[tokio::test]
async fn client_errors_are_returned_not_retried() {
    let c = client(vec![resp(404, &[]), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::get("https://a.example/"))
            .await
            .unwrap()
            .status,
        404
    );
    assert_eq!(c.transport().sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn server_errors_retry_with_growing_jittered_backoff() {
    let c = client(vec![resp(503, &[]), resp(502, &[]), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::get("https://a.example/"))
            .await
            .unwrap()
            .status,
        200
    );
    assert_eq!(c.transport().slept_ms(), [500, 1000]);
}

#[tokio::test]
async fn gives_up_after_the_attempt_limit_and_returns_the_last_answer() {
    let c = client((0..10).map(|_| resp(500, &[])).collect());
    assert_eq!(
        c.execute(Request::get("https://a.example/"))
            .await
            .unwrap()
            .status,
        500
    );
    assert_eq!(
        c.transport().sent.lock().unwrap().len() as u32,
        MAX_ATTEMPTS
    );
}

#[tokio::test]
async fn posts_are_not_repeated_after_a_server_error_unless_marked_safe() {
    let c = client(vec![resp(500, &[]), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::post("https://a.example/", vec![1]))
            .await
            .unwrap()
            .status,
        500
    );
    assert_eq!(c.transport().sent.lock().unwrap().len(), 1);
    let c = client(vec![resp(500, &[]), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::post("https://a.example/", vec![1]).retry_safe())
            .await
            .unwrap()
            .status,
        200
    );
}

#[tokio::test]
async fn network_failures_retry_but_policy_failures_do_not() {
    let c = client(vec![
        Err(NetError::Timeout),
        Err(NetError::Unreachable("reset".into())),
        resp(200, &[]),
    ]);
    assert_eq!(
        c.execute(Request::get("https://a.example/"))
            .await
            .unwrap()
            .status,
        200
    );
    let c = client(vec![Err(NetError::BlockedAddress), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::get("https://a.example/")).await,
        Err(NetError::BlockedAddress)
    );
    let c = client(vec![Err(NetError::TooLarge { limit: 5 })]);
    assert_eq!(
        c.execute(Request::get("https://a.example/")).await,
        Err(NetError::TooLarge { limit: 5 })
    );
}

#[tokio::test]
async fn retry_after_is_honoured_even_for_posts() {
    let c = client(vec![resp(429, &[("Retry-After", "7")]), resp(200, &[])]);
    assert_eq!(
        c.execute(Request::post("https://a.example/", vec![]))
            .await
            .unwrap()
            .status,
        200
    );
    assert_eq!(c.transport().slept_ms(), [7000]);
}

#[tokio::test]
async fn long_waits_are_reported_instead_of_blocking() {
    let c = client(vec![resp(429, &[("retry-after", "3600")])]);
    assert_eq!(
        c.execute(Request::get("https://a.example/")).await,
        Err(NetError::RateLimited {
            retry_after_secs: 3600
        })
    );
    assert!(c.transport().slept_ms().is_empty());
    let c = client((0..5).map(|_| resp(429, &[("retry-after", "1")])).collect());
    assert!(matches!(
        c.execute(Request::get("https://a.example/")).await,
        Err(NetError::RateLimited { .. })
    ));
}

#[tokio::test]
async fn a_reset_time_in_the_past_does_not_delay() {
    // Mastodon style RFC 3339 reset. It is before the fake clock (1_000 s), so nothing waits.
    let reset = "1970-01-01T00:00:06Z";
    let c = client(vec![
        resp(
            200,
            &[("X-RateLimit-Remaining", "0"), ("X-RateLimit-Reset", reset)],
        ),
        resp(200, &[]),
    ]);
    c.execute(Request::get("https://a.example/1"))
        .await
        .unwrap();
    c.execute(Request::get("https://a.example/2"))
        .await
        .unwrap();
    assert!(c.transport().slept_ms().is_empty());
}

#[tokio::test]
async fn bluesky_style_reset_in_epoch_seconds_delays_the_next_request() {
    // The fake clock is at 1_000 s. Reset at 1_004 s means a 4 second wait.
    let c = client(vec![
        resp(
            200,
            &[("ratelimit-remaining", "0"), ("ratelimit-reset", "1004")],
        ),
        resp(200, &[]),
        resp(200, &[]),
    ]);
    c.execute(Request::get("https://pds.example/1"))
        .await
        .unwrap();
    c.execute(Request::get("https://pds.example/2"))
        .await
        .unwrap();
    c.execute(Request::get("https://other.example/3"))
        .await
        .unwrap();
    assert_eq!(c.transport().slept_ms(), [4000]);
}

#[tokio::test]
async fn bad_urls_never_reach_the_transport() {
    let c = client(vec![resp(200, &[])]);
    assert_eq!(
        c.execute(Request::get("nonsense")).await,
        Err(NetError::InvalidUrl)
    );
    assert!(c.transport().sent.lock().unwrap().is_empty());
}
