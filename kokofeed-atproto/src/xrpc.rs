//! Signed-in XRPC calls: DPoP proofs bound to the access token, server nonces, and one shared
//! token refresh no matter how many calls notice an expired token at once.

use async_lock::Mutex;
use kokofeed_http::{Client, Method, Request, Response, Transport};
use serde::de::DeserializeOwned;
use serde::Serialize;
use url::Url;

use crate::dpop::{DpopKey, ProofParams};
use crate::error::{http_error, AtprotoError};
use crate::oauth::{is_nonce_error, refresh_session, JtiSource, OAuthClient, Session};

/// Refresh this long before the access token runs out, so a call never starts with a token
/// that dies in flight.
const REFRESH_MARGIN_MS: i64 = 60_000;

type Persist = Box<dyn Fn(&Session) -> Result<(), String> + Send + Sync>;

/// One signed-in account talking to its own server.
pub struct AuthedClient<T: Transport> {
    client: Client<T>,
    app: OAuthClient,
    key: DpopKey,
    session: Mutex<Session>,
    jtis: Mutex<Box<dyn JtiSource + Send>>,
    persist: Persist,
}

impl<T: Transport> AuthedClient<T> {
    /// `persist` is called with every rotated session. If saving fails the call reports it; the
    /// new tokens stay in memory so the next call works.
    pub fn new(
        client: Client<T>,
        app: OAuthClient,
        key: DpopKey,
        session: Session,
        jtis: Box<dyn JtiSource + Send>,
        persist: Persist,
    ) -> AuthedClient<T> {
        AuthedClient {
            client,
            app,
            key,
            session: Mutex::new(session),
            jtis: Mutex::new(jtis),
            persist,
        }
    }

    pub async fn session(&self) -> Session {
        self.session.lock().await.clone()
    }

    pub fn http(&self) -> &Client<T> {
        &self.client
    }

    /// A query call (GET).
    pub async fn query<R: DeserializeOwned>(
        &self,
        nsid: &str,
        params: &[(&str, &str)],
    ) -> Result<R, AtprotoError> {
        let url = self.endpoint(nsid, params).await?;
        decode(self.send(Method::Get, &url, None).await?)
    }

    /// A procedure call (POST with a JSON body).
    pub async fn procedure<B: Serialize, R: DeserializeOwned>(
        &self,
        nsid: &str,
        body: &B,
    ) -> Result<R, AtprotoError> {
        let url = self.endpoint(nsid, &[]).await?;
        let bytes = serde_json::to_vec(body)
            .map_err(|e| AtprotoError::BadResponse(format!("request body: {e}")))?;
        decode(
            self.send(Method::Post, &url, Some((bytes, "application/json")))
                .await?,
        )
    }

    /// Upload raw bytes, such as an image, with their own content type.
    pub async fn upload<R: DeserializeOwned>(
        &self,
        nsid: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<R, AtprotoError> {
        let url = self.endpoint(nsid, &[]).await?;
        decode(
            self.send(Method::Post, &url, Some((bytes, content_type)))
                .await?,
        )
    }

    /// A procedure whose answer carries nothing the caller needs. Many write calls answer with
    /// an empty body.
    pub async fn procedure_empty<B: Serialize>(
        &self,
        nsid: &str,
        body: &B,
    ) -> Result<(), AtprotoError> {
        let url = self.endpoint(nsid, &[]).await?;
        let bytes = serde_json::to_vec(body)
            .map_err(|e| AtprotoError::BadResponse(format!("request body: {e}")))?;
        let res = self
            .send(Method::Post, &url, Some((bytes, "application/json")))
            .await?;
        if res.is_success() {
            Ok(())
        } else {
            Err(http_error(res.status, &res.body))
        }
    }

    async fn endpoint(&self, nsid: &str, params: &[(&str, &str)]) -> Result<String, AtprotoError> {
        let pds = self.session.lock().await.pds.clone();
        let mut url = Url::parse(&format!("{pds}/xrpc/{nsid}")).map_err(|_| {
            AtprotoError::BadResponse("the account server address is not valid".to_owned())
        })?;
        if !params.is_empty() {
            url.query_pairs_mut().extend_pairs(params);
        }
        Ok(url.into())
    }

    async fn send(
        &self,
        method: Method,
        url: &str,
        body: Option<(Vec<u8>, &str)>,
    ) -> Result<Response, AtprotoError> {
        let mut refreshed = false;
        let mut nonce_retried = false;
        let mut snap = self.session().await;
        if snap.expires_at_ms <= self.client.transport().now_ms() + REFRESH_MARGIN_MS {
            snap = self.refresh(&snap.access_token).await?;
            refreshed = true;
        }
        loop {
            let jti = self.jtis.lock().await.next_jti();
            let proof = self.key.proof(&ProofParams {
                method: method_name(method),
                url,
                issued_at: self.client.transport().now_ms().div_euclid(1000),
                jti: &jti,
                nonce: snap.pds_nonce.as_deref(),
                access_token: Some(&snap.access_token),
            })?;
            let mut req = match &body {
                Some((b, content_type)) => {
                    Request::post(url, b.clone()).header("Content-Type", content_type)
                }
                None => Request::get(url),
            };
            req = req
                .header("Accept", "application/json")
                .header("Authorization", &format!("DPoP {}", snap.access_token))
                .header("DPoP", &proof);
            let res = self.client.execute(req).await?;
            if let Some(n) = res.header("dpop-nonce") {
                snap.pds_nonce = Some(n.to_owned());
                self.session.lock().await.pds_nonce = Some(n.to_owned());
            }
            if !nonce_retried && is_nonce_error(&res) {
                nonce_retried = true;
                continue;
            }
            if !refreshed && token_expired(&res) {
                snap = self.refresh(&snap.access_token).await?;
                refreshed = true;
                continue;
            }
            return Ok(res);
        }
    }

    /// Replace the tokens, once. Callers that saw `seen` as the current access token wait on
    /// the lock; the first one in refreshes and the rest find the new tokens already there.
    async fn refresh(&self, seen: &str) -> Result<Session, AtprotoError> {
        let mut guard = self.session.lock().await;
        if guard.access_token != seen {
            return Ok(guard.clone());
        }
        let mut jtis = self.jtis.lock().await;
        let next = refresh_session(&self.client, &self.app, &guard, &self.key, &mut *jtis).await?;
        // The new tokens are kept in memory first: the old refresh token is already spent, so
        // a failed save must not also lose the working ones.
        *guard = next.clone();
        (self.persist)(&next).map_err(AtprotoError::Persist)?;
        Ok(next)
    }
}

fn method_name(method: Method) -> &'static str {
    match method {
        Method::Get => "GET",
        _ => "POST",
    }
}

fn token_expired(res: &Response) -> bool {
    (res.status == 400 || res.status == 401)
        && (serde_json::from_slice::<serde_json::Value>(&res.body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_owned)))
            .as_deref()
            == Some("ExpiredToken")
            || res
                .header("www-authenticate")
                .is_some_and(|h| h.contains("invalid_token")))
}

fn decode<R: DeserializeOwned>(res: Response) -> Result<R, AtprotoError> {
    if !res.is_success() {
        return Err(http_error(res.status, &res.body));
    }
    serde_json::from_slice(&res.body)
        .map_err(|e| AtprotoError::BadResponse(format!("unexpected answer: {e}")))
}
