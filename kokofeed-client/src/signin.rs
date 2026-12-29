//! Signing in from the desktop: open the server's page in the browser and catch the redirect on
//! a loopback port, the way RFC 8252 describes for native apps.

use std::time::Duration;

use kokofeed_atproto::{DpopKey, LoginRandom, OAuthClient};
use kokofeed_core::Credentials;
use kokofeed_http::{Client, NativeTransport};
use kokofeed_model::{Account, AccountId, Network, RemoteId, SessionState};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const USER_AGENT: &str = concat!("Kokofeed/", env!("CARGO_PKG_VERSION"));
const BLUESKY_CLIENT_ID: &str = "https://kokofeed.pages.dev/oauth/client-metadata-desktop.json";
const WAIT: Duration = Duration::from_secs(300);

#[derive(Debug, Error)]
pub enum SignInError {
    #[error("{0}")]
    Message(String),
    #[error("the browser did not come back within five minutes")]
    TimedOut,
}

impl SignInError {
    fn from(e: impl std::fmt::Display) -> SignInError {
        SignInError::Message(e.to_string())
    }

    /// The failure written the way the window says it: the sentence a person can act on, then a
    /// colon and the plumbing, which the window keeps behind the details button.
    ///
    /// A sign-in failure carries another crate's error as text, so the cause is read back from the
    /// words that error prints. `kokofeed_http::advice_for` owns those words and a test there holds
    /// the two together, so this cannot drift without the build saying so.
    pub fn spoken(&self) -> String {
        let text = self.to_string();
        match text.split_once(": ") {
            Some((cause, rest)) => match kokofeed_http::advice_for(cause) {
                Some(advice) => format!("{advice}: {rest}"),
                None => text,
            },
            None => text,
        }
    }
}

fn random<const N: usize>() -> Result<[u8; N], SignInError> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(SignInError::from)?;
    Ok(out)
}

pub fn random_hex(len: usize) -> Result<String, SignInError> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(SignInError::from)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub struct Finished {
    pub account: Account,
    pub credentials: Credentials,
}

async fn listen() -> Result<(TcpListener, String), SignInError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(SignInError::from)?;
    let port = listener.local_addr().map_err(SignInError::from)?.port();
    Ok((listener, format!("http://127.0.0.1:{port}/oauth/callback")))
}

/// Wait for the browser's redirect and answer it with a short page. Returns the full address.
async fn catch(listener: TcpListener, redirect: &str) -> Result<String, SignInError> {
    let accept = async {
        loop {
            let (mut socket, _) = listener.accept().await.map_err(SignInError::from)?;
            let mut buffer = vec![0u8; 8192];
            let read = socket.read(&mut buffer).await.map_err(SignInError::from)?;
            let head = String::from_utf8_lossy(buffer.get(..read).unwrap_or_default()).into_owned();
            let target = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_owned();
            let ours = target.starts_with("/oauth/callback");
            let (status, body) = if ours {
                ("200 OK", "<!doctype html><meta charset=utf-8><title>Kokofeed</title><body style=\"font:14px monospace;margin:3rem\">You can close this tab and go back to Kokofeed.")
            } else {
                ("404 Not Found", "Not found")
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
                body.len()
            );
            // The browser already has what we need; a failed reply only affects the tab it shows.
            let _ = socket.write_all(reply.as_bytes()).await;
            if ours {
                let base = redirect.split("/oauth/callback").next().unwrap_or("");
                return Ok(format!("{base}{target}"));
            }
        }
    };
    tokio::time::timeout(WAIT, accept)
        .await
        .map_err(|_| SignInError::TimedOut)?
}

fn open(url: &str) -> Result<(), SignInError> {
    webbrowser::open(url)
        .map_err(|e| SignInError::Message(format!("could not open the browser: {e}")))
}

pub async fn bluesky(handle: &str) -> Result<Finished, SignInError> {
    let (listener, redirect) = listen().await?;
    let app = OAuthClient {
        client_id: BLUESKY_CLIENT_ID.to_owned(),
        redirect_uri: redirect.clone(),
    };
    let client = Client::new(
        NativeTransport::new().map_err(SignInError::from)?,
        USER_AGENT,
    );
    let key = DpopKey::from_random(&random::<32>()?).map_err(SignInError::from)?;
    let login_random = LoginRandom {
        pkce_verifier: random::<32>()?,
        state: random::<16>()?,
    };
    let mut jtis = || kokofeed_atproto::new_jti(&random::<16>().unwrap_or([0; 16]));
    let (url, pending) =
        kokofeed_atproto::begin_login(&client, &app, handle, &key, &login_random, &mut jtis)
            .await
            .map_err(SignInError::from)?;
    open(&url)?;
    let callback = catch(listener, &redirect).await?;
    let session =
        kokofeed_atproto::finish_login(&client, &app, &pending, &callback, &key, &mut jtis)
            .await
            .map_err(SignInError::from)?;
    let server = session
        .pds
        .split("://")
        .nth(1)
        .unwrap_or(&session.pds)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let account = Account {
        id: AccountId(format!("acct-{}", random_hex(8)?)),
        network: Network::Bluesky,
        server,
        handle: session
            .handle
            .clone()
            .unwrap_or_else(|| session.did.clone()),
        remote_id: RemoteId(session.did.clone()),
        display_name: None,
        avatar_url: None,
        state: SessionState::Active,
    };
    Ok(Finished {
        account,
        credentials: Credentials::Bluesky {
            session: Box::new(session),
            dpop_key: key.private_bytes(),
        },
    })
}

pub async fn mastodon(instance: &str) -> Result<Finished, SignInError> {
    let (listener, redirect) = listen().await?;
    let origin = kokofeed_http::origin_from_input(instance).map_err(SignInError::from)?;
    let client = Client::new(
        NativeTransport::new().map_err(SignInError::from)?,
        USER_AGENT,
    );
    let creds = kokofeed_mastodon::register_app(
        &client,
        &origin,
        "Kokofeed",
        &redirect,
        "https://kokofeed.pages.dev",
    )
    .await
    .map_err(SignInError::from)?;
    let pkce = kokofeed_mastodon::Pkce::from_random(&random::<32>()?);
    let state = kokofeed_mastodon::state_from_random(&random::<16>()?);
    let url = kokofeed_mastodon::authorize_url(&origin, &creds, &redirect, &state, &pkce)
        .map_err(SignInError::from)?;
    open(&url)?;
    let callback = catch(listener, &redirect).await?;
    let code = kokofeed_mastodon::parse_callback(&callback, &state).map_err(SignInError::from)?;
    let token = kokofeed_mastodon::exchange_code(&client, &origin, &creds, &redirect, &code, &pkce)
        .await
        .map_err(SignInError::from)?;
    let id = AccountId(format!("acct-{}", random_hex(8)?));
    let api = kokofeed_mastodon::MastodonApi::new(
        client,
        origin.clone(),
        id.clone(),
        token.access_token.clone(),
    )
    .map_err(SignInError::from)?;
    let profile = api.verify_credentials().await.map_err(SignInError::from)?;
    Ok(Finished {
        account: Account {
            id,
            network: Network::Mastodon,
            server: origin.host_str().unwrap_or_default().to_owned(),
            handle: profile.handle,
            remote_id: profile.remote_id,
            display_name: profile.display_name,
            avatar_url: profile.avatar_url,
            state: SessionState::Active,
        },
        credentials: Credentials::Mastodon {
            origin: origin.as_str().trim_end_matches('/').to_owned(),
            client_id: creds.client_id,
            client_secret: creds.client_secret,
            access_token: token.access_token,
            scope: token.scope,
        },
    })
}

#[cfg(test)]
mod spoken_tests {
    use super::*;

    #[test]
    fn a_name_that_does_not_resolve_gets_its_advice_and_keeps_the_detail() {
        let error = SignInError::from(kokofeed_http::NetError::NoSuchAddress(
            "dns error: Name or service not known".to_owned(),
        ));
        let spoken = error.spoken();
        assert!(
            spoken.starts_with("That address does not exist. Check the server name and try again."),
            "{spoken}"
        );
        assert!(spoken.contains("Name or service not known"), "{spoken}");
    }

    #[test]
    fn a_refusal_gets_its_own_advice() {
        let error = SignInError::from(kokofeed_http::NetError::Refused(
            "Connection refused".to_owned(),
        ));
        assert!(
            error
                .spoken()
                .starts_with("That server refused the connection. It may be down"),
            "{}",
            error.spoken()
        );
    }

    #[test]
    fn a_failure_with_nothing_to_advise_reads_as_it_did() {
        assert_eq!(
            SignInError::TimedOut.spoken(),
            "the browser did not come back within five minutes"
        );
    }
}
