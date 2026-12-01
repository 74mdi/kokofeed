use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// Each entry upgrades the database by one version. Never edit one after release; add another.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE accounts (
        id TEXT PRIMARY KEY,
        position INTEGER NOT NULL,
        json TEXT NOT NULL
    );
    CREATE TABLE posts (
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        post_id TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (account_id, post_id)
    );
    CREATE TABLE feed_items (
        account_id TEXT NOT NULL,
        feed_key TEXT NOT NULL,
        position INTEGER NOT NULL,
        post_id TEXT NOT NULL,
        PRIMARY KEY (account_id, feed_key, position),
        FOREIGN KEY (account_id, post_id) REFERENCES posts(account_id, post_id) ON DELETE CASCADE
    );
    CREATE TABLE feed_state (
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        feed_key TEXT NOT NULL,
        next_cursor TEXT,
        scroll_post_id TEXT,
        scroll_offset REAL NOT NULL DEFAULT 0,
        PRIMARY KEY (account_id, feed_key)
    );
    CREATE VIRTUAL TABLE post_fts USING fts5(body, author, account_id UNINDEXED, post_id UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');
    CREATE TABLE drafts (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        updated_at INTEGER NOT NULL,
        json TEXT NOT NULL
    );
    CREATE TABLE outbox (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        idempotency_key TEXT NOT NULL UNIQUE,
        account_id TEXT NOT NULL,
        payload TEXT NOT NULL,
        state TEXT NOT NULL,
        attempts INTEGER NOT NULL DEFAULT 0,
        next_attempt_at INTEGER NOT NULL,
        last_error TEXT,
        created_at INTEGER NOT NULL
    );
    CREATE INDEX outbox_due ON outbox(state, next_attempt_at);
    ",
];

pub fn migrate(conn: &Connection) -> Result<()> {
    let supported = MIGRATIONS.len() as i64;
    let found: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if found > supported {
        return Err(StoreError::NewerSchema { found, supported });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
