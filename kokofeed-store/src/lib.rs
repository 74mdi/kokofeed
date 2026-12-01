//! Local storage: the account list, cached posts and timelines, full-text
//! search over the cache, drafts and the outbox. Tokens and keys are never
//! stored here. They live in the operating system's keystore.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod error;
mod outbox;
mod schema;
mod search;
mod timeline;

use std::path::Path;

use kokofeed_model::{Account, AccountId};
use rusqlite::{params, Connection};

pub use error::{Result, StoreError};
pub use outbox::{OutboxEntry, OutboxState, RETRY_LIMIT};
pub use search::SearchHit;
pub use timeline::FeedState;

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open or create the database at `path` and bring it up to date.
    pub fn open(path: &Path) -> Result<Store> {
        Store::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        schema::migrate(&conn)?;
        Ok(Store { conn })
    }

    /// Add an account at the end of the list, or update it in place.
    pub fn upsert_account(&self, account: &Account) -> Result<()> {
        let json = serde_json::to_string(account)?;
        self.conn.execute(
            "INSERT INTO accounts (id, position, json)
             VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM accounts), ?2)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            params![account.id.0, json],
        )?;
        Ok(())
    }

    /// Accounts in the order the person arranged them.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self
            .conn
            .prepare("SELECT json FROM accounts ORDER BY position")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|json| Ok(serde_json::from_str(&json?)?)).collect()
    }

    /// Remove an account and everything cached for it. Its outbox entries and
    /// drafts stay out of this call: the caller decides whether to keep them.
    pub fn remove_account(&self, id: &AccountId) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM post_fts WHERE account_id = ?1", params![id.0])?;
        tx.execute(
            "DELETE FROM feed_items WHERE account_id = ?1",
            params![id.0],
        )?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", params![id.0])?;
        tx.commit()?;
        Ok(())
    }

    /// Store a draft as opaque JSON owned by the compose screen. Returns its id.
    pub fn save_draft(&self, id: Option<i64>, json: &str, now: i64) -> Result<i64> {
        match id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE drafts SET json = ?1, updated_at = ?2 WHERE id = ?3",
                    params![json, now, id],
                )?;
                Ok(id)
            }
            None => {
                self.conn.execute(
                    "INSERT INTO drafts (updated_at, json) VALUES (?1, ?2)",
                    params![now, json],
                )?;
                Ok(self.conn.last_insert_rowid())
            }
        }
    }

    /// Drafts, newest first, as (id, json).
    pub fn drafts(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, json FROM drafts ORDER BY updated_at DESC, id DESC")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn delete_draft(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM drafts WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }
}

#[cfg(test)]
mod tests;
