//! A [`Transport`] over the global `fetch`, so it works in pages, workers and Node.

use std::time::Duration;

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use kokofeed_http::{BoxFuture, Method, NetError, Request, Response, Transport};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub struct WebTransport;

fn global_fn(name: &str) -> Result<Function, NetError> {
    Reflect::get(&js_sys::global(), &JsValue::from_str(name))
        .ok()
        .and_then(|f| f.dyn_into::<Function>().ok())
        .ok_or_else(|| NetError::Unreachable(format!("this browser has no {name}")))
}

fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), NetError> {
    Reflect::set(target, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|_| NetError::Unreachable("could not build the request".to_owned()))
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

fn unreachable(e: JsValue) -> NetError {
    let text = e
        .as_string()
        .or_else(|| {
            Reflect::get(&e, &JsValue::from_str("message"))
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| "the request failed".to_owned());
    NetError::Unreachable(text)
}

async fn fetch(req: &Request) -> Result<Response, NetError> {
    let init = Object::new();
    set(&init, "method", &JsValue::from_str(method_name(req.method)))?;
    set(&init, "redirect", &JsValue::from_str("manual"))?;
    let headers = Object::new();
    for (name, value) in &req.headers {
        // Browsers refuse to let a page set its own User-Agent.
        if !name.eq_ignore_ascii_case("user-agent") {
            set(&headers, name, &JsValue::from_str(value))?;
        }
    }
    set(&init, "headers", &headers)?;
    if !req.body.is_empty() {
        set(&init, "body", &Uint8Array::from(req.body.as_slice()))?;
    }

    let controller = Reflect::get(&js_sys::global(), &JsValue::from_str("AbortController"))
        .ok()
        .and_then(|c| c.dyn_into::<Function>().ok())
        .and_then(|c| Reflect::construct(&c, &Array::new()).ok());
    let mut timer = None;
    if let Some(controller) = &controller {
        let signal = Reflect::get(controller, &JsValue::from_str("signal")).map_err(unreachable)?;
        set(&init, "signal", &signal)?;
        let abort = Reflect::get(controller, &JsValue::from_str("abort"))
            .ok()
            .and_then(|f| f.dyn_into::<Function>().ok());
        if let Some(abort) = abort {
            let bound = abort.bind0(controller);
            let ms = JsValue::from_f64(req.limits.timeout.as_millis() as f64);
            timer = global_fn("setTimeout")?
                .call2(&JsValue::NULL, &bound, &ms)
                .ok();
        }
    }

    let outcome = async {
        let promise = global_fn("fetch")?
            .call2(&JsValue::NULL, &JsValue::from_str(&req.url), &init)
            .map_err(unreachable)?;
        let response = JsFuture::from(Promise::from(promise)).await.map_err(|e| {
            if Reflect::get(&e, &JsValue::from_str("name"))
                .ok()
                .and_then(|n| n.as_string())
                .as_deref()
                == Some("AbortError")
            {
                NetError::Timeout
            } else {
                unreachable(e)
            }
        })?;
        read(&response, req).await
    }
    .await;

    if let (Some(timer), Ok(clear)) = (timer, global_fn("clearTimeout")) {
        // Nothing to do if clearing fails: the timer only aborts a finished request.
        let _ = clear.call1(&JsValue::NULL, &timer);
    }
    outcome
}

async fn read(response: &JsValue, req: &Request) -> Result<Response, NetError> {
    let get = |name: &str| Reflect::get(response, &JsValue::from_str(name)).map_err(unreachable);
    let status = get("status")?.as_f64().unwrap_or(0.0) as u16;
    let kind = get("type")?.as_string().unwrap_or_default();

    let mut headers = Vec::new();
    let list = get("headers")?;
    let entries = Reflect::get(&list, &JsValue::from_str("entries"))
        .ok()
        .and_then(|f| f.dyn_into::<Function>().ok())
        .and_then(|f| f.call0(&list).ok());
    if let Some(entries) = entries {
        if let Ok(iter) = js_sys::try_iter(&entries) {
            for pair in iter.into_iter().flatten().flatten() {
                let pair = Array::from(&pair);
                if let (Some(k), Some(v)) = (pair.get(0).as_string(), pair.get(1).as_string()) {
                    headers.push((k, v));
                }
            }
        }
    }

    let redirected = kind == "opaqueredirect"
        || ((300..400).contains(&status)
            && headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("location")));
    if redirected && req.limits.max_redirects == 0 {
        return Err(NetError::Redirected);
    }

    let buffer = get("arrayBuffer")?
        .dyn_into::<Function>()
        .map_err(|_| NetError::Unreachable("the response has no body reader".to_owned()))?
        .call0(response)
        .map_err(unreachable)?;
    let bytes = JsFuture::from(Promise::from(buffer))
        .await
        .map_err(unreachable)?;
    let body = Uint8Array::new(&bytes).to_vec();
    if body.len() > req.limits.max_body {
        return Err(NetError::TooLarge {
            limit: req.limits.max_body,
        });
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

impl Transport for WebTransport {
    fn send<'a>(&'a self, req: &'a Request) -> BoxFuture<'a, Result<Response, NetError>> {
        Box::pin(fetch(req))
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let ms = JsValue::from_f64(duration.as_millis() as f64);
            let promise = Promise::new(&mut |resolve, _| {
                if let Ok(set_timeout) = global_fn("setTimeout") {
                    // A failed timer would leave the future waiting forever, so resolve now.
                    if set_timeout.call2(&JsValue::NULL, &resolve, &ms).is_err() {
                        let _ = resolve.call0(&JsValue::NULL);
                    }
                } else {
                    let _ = resolve.call0(&JsValue::NULL);
                }
            });
            let _ = JsFuture::from(promise).await;
        })
    }

    fn now_ms(&self) -> i64 {
        js_sys::Date::now() as i64
    }

    fn random(&self) -> f64 {
        js_sys::Math::random()
    }
}
