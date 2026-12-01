//! A scripted transport for tests in this crate and in the protocol crates.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use crate::error::NetError;
use crate::types::{BoxFuture, Method, Request, Response, Transport};

/// One expected request and the answer to give. With `expect` set, the request
/// line (`"GET https://host/path"`) must match exactly or the test fails loudly.
pub struct Step {
    pub expect: Option<String>,
    pub result: Result<Response, NetError>,
}

impl Step {
    pub fn any(result: Result<Response, NetError>) -> Step {
        Step {
            expect: None,
            result,
        }
    }

    pub fn on(request_line: &str, result: Result<Response, NetError>) -> Step {
        Step {
            expect: Some(request_line.to_owned()),
            result,
        }
    }
}

/// Plays back steps in order, records every request and every sleep, and uses a fixed clock.
pub struct ScriptedTransport {
    steps: Mutex<VecDeque<Step>>,
    sent: Mutex<Vec<Request>>,
    slept: Mutex<Vec<Duration>>,
    now_ms: i64,
}

impl ScriptedTransport {
    pub fn new(steps: Vec<Step>) -> ScriptedTransport {
        ScriptedTransport {
            steps: Mutex::new(steps.into()),
            sent: Mutex::default(),
            slept: Mutex::default(),
            now_ms: 1_000_000,
        }
    }

    pub fn with_clock(mut self, now_ms: i64) -> ScriptedTransport {
        self.now_ms = now_ms;
        self
    }

    pub fn requests(&self) -> Vec<Request> {
        self.sent.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn slept_ms(&self) -> Vec<u128> {
        self.slept
            .lock()
            .map(|v| v.iter().map(Duration::as_millis).collect())
            .unwrap_or_default()
    }

    /// Steps not used yet. A test that expects every step to run asserts this is zero.
    pub fn remaining(&self) -> usize {
        self.steps.lock().map(|s| s.len()).unwrap_or(0)
    }
}

/// A JSON response with status 200.
pub fn json_ok(body: &str) -> Result<Response, NetError> {
    status(200, &[("content-type", "application/json")], body)
}

pub fn status(code: u16, headers: &[(&str, &str)], body: &str) -> Result<Response, NetError> {
    Ok(Response {
        status: code,
        headers: headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
    })
}

fn method_name(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
    }
}

impl Transport for ScriptedTransport {
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>> {
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(req.clone());
        }
        let line = format!("{} {}", method_name(req.method), req.url);
        let step = self.steps.lock().ok().and_then(|mut s| s.pop_front());
        let answer = match step {
            None => Err(NetError::Unreachable(format!("unscripted request: {line}"))),
            Some(Step {
                expect: Some(want), ..
            }) if want != line => Err(NetError::Unreachable(format!(
                "unexpected request: {line}, wanted {want}"
            ))),
            Some(step) => step.result,
        };
        Box::pin(async move { answer })
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        if let Ok(mut slept) = self.slept.lock() {
            slept.push(duration);
        }
        Box::pin(async {})
    }

    fn now_ms(&self) -> i64 {
        self.now_ms
    }

    fn random(&self) -> f64 {
        1.0
    }
}
