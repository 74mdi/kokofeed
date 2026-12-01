use kokofeed_atproto::Session;
use kokofeed_model::{Account, AccountId, SessionState};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::secrets::{SecretError, SecretStore};

const INDEX_KEY: &str = "accounts";

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum CoreError {
    #[error(transparent)]
    Secrets(#[from] SecretError),
    #[error("no signed-in account with that id")]
    UnknownAccount,
    #[error("the saved data for an account could not be read: {0}")]
    Corrupt(String),
    #[error("an account with that id is already saved")]
    Duplicate,
    #[error(transparent)]
    Bluesky(#[from] kokofeed_atproto::AtprotoError),
    #[error(transparent)]
    Mastodon(#[from] kokofeed_mastodon::MastodonError),
    #[error("{0}")]
    Unsupported(&'static str),
    #[error("this post has no record to undo, so refresh it first")]
    MissingRecord,
}

/// Everything needed to act as an account. Saved only in the secret store.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "network", rename_all = "snake_case")]
pub enum Credentials {
    Mastodon {
        /// The instance, for example `https://mastodon.social`.
        origin: String,
        client_id: String,
        client_secret: String,
        access_token: String,
        scope: String,
    },
    Bluesky {
        session: Box<Session>,
        /// The DPoP private key. Tokens are bound to it, so they are saved together.
        dpop_key: Vec<u8>,
    },
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Credentials::Mastodon { origin, scope, .. } => f
                .debug_struct("Credentials::Mastodon")
                .field("origin", origin)
                .field("scope", scope)
                .field("secrets", &"[hidden]")
                .finish(),
            Credentials::Bluesky { session, .. } => f
                .debug_struct("Credentials::Bluesky")
                .field("did", &session.did)
                .field("secrets", &"[hidden]")
                .finish(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    account: Account,
    credentials: Credentials,
}

/// The signed-in accounts, kept in a [`SecretStore`] so nothing sensitive touches a database
/// or a log.
pub struct AccountBook<S: SecretStore> {
    secrets: S,
}

fn key(id: &AccountId) -> String {
    format!("account/{}", id.0)
}

impl<S: SecretStore> AccountBook<S> {
    pub fn new(secrets: S) -> AccountBook<S> {
        AccountBook { secrets }
    }

    fn ids(&self) -> Result<Vec<AccountId>, CoreError> {
        match self.secrets.get(INDEX_KEY)? {
            None => Ok(Vec::new()),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| CoreError::Corrupt(format!("account list: {e}"))),
        }
    }

    fn save_ids(&self, ids: &[AccountId]) -> Result<(), CoreError> {
        let bytes = serde_json::to_vec(ids).map_err(|e| CoreError::Corrupt(e.to_string()))?;
        Ok(self.secrets.set(INDEX_KEY, &bytes)?)
    }

    fn load(&self, id: &AccountId) -> Result<Stored, CoreError> {
        let bytes = self
            .secrets
            .get(&key(id))?
            .ok_or(CoreError::UnknownAccount)?;
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Corrupt(format!("{}: {e}", id.0)))
    }

    fn store(&self, stored: &Stored) -> Result<(), CoreError> {
        let bytes = serde_json::to_vec(stored).map_err(|e| CoreError::Corrupt(e.to_string()))?;
        Ok(self.secrets.set(&key(&stored.account.id), &bytes)?)
    }

    pub fn add(&self, account: Account, credentials: Credentials) -> Result<(), CoreError> {
        let mut ids = self.ids()?;
        if ids.contains(&account.id) {
            return Err(CoreError::Duplicate);
        }
        ids.push(account.id.clone());
        self.store(&Stored {
            account,
            credentials,
        })?;
        self.save_ids(&ids)
    }

    /// Accounts in the order they were added.
    pub fn list(&self) -> Result<Vec<Account>, CoreError> {
        self.ids()?
            .iter()
            .map(|id| self.load(id).map(|s| s.account))
            .collect()
    }

    pub fn credentials(&self, id: &AccountId) -> Result<Credentials, CoreError> {
        Ok(self.load(id)?.credentials)
    }

    /// Replace the saved credentials, for example after a token refresh.
    pub fn update_credentials(
        &self,
        id: &AccountId,
        credentials: Credentials,
    ) -> Result<(), CoreError> {
        let mut stored = self.load(id)?;
        stored.credentials = credentials;
        self.store(&stored)
    }

    pub fn set_state(&self, id: &AccountId, state: SessionState) -> Result<(), CoreError> {
        let mut stored = self.load(id)?;
        stored.account.state = state;
        self.store(&stored)
    }

    /// Forget an account and its secrets. Removing one that is not there is not an error.
    pub fn remove(&self, id: &AccountId) -> Result<(), CoreError> {
        let mut ids = self.ids()?;
        ids.retain(|i| i != id);
        self.save_ids(&ids)?;
        Ok(self.secrets.remove(&key(id))?)
    }
}
