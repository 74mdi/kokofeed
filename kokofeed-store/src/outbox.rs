use rusqlite::{params, OptionalExtension};

use crate::error::Result;
use crate::Store;

/// After this many failed attempts an entry stops retrying and waits for the person.
pub const RETRY_LIMIT: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxState {
    Pending,
    Sending,
    Sent,
    /// Gave up. The person can retry or discard it.
    Failed,
}

impl OutboxState {
    fn parse(s: &str) -> OutboxState {
        match s {
            "sending" => OutboxState::Sending,
            "sent" => OutboxState::Sent,
            "failed" => OutboxState::Failed,
            _ => OutboxState::Pending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxEntry {
    pub id: i64,
    pub idempotency_key: String,
    pub account_id: String,
    pub payload: String,
    pub state: OutboxState,
    pub attempts: u32,
    pub next_attempt_at: i64,
    pub last_error: Option<String>,
}

const COLUMNS: &str =
    "id, idempotency_key, account_id, payload, state, attempts, next_attempt_at, last_error";

fn entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<OutboxEntry> {
    Ok(OutboxEntry {
        id: r.get(0)?,
        idempotency_key: r.get(1)?,
        account_id: r.get(2)?,
        payload: r.get(3)?,
        state: OutboxState::parse(&r.get::<_, String>(4)?),
        attempts: r.get(5)?,
        next_attempt_at: r.get(6)?,
        last_error: r.get(7)?,
    })
}

impl Store {
    /// Queue a post. The key is chosen when the person taps send and travels with
    /// every retry, so a double tap or a crash cannot post twice. Queuing the same
    /// key again returns the existing entry's id.
    pub fn enqueue(&self, key: &str, account_id: &str, payload: &str, now: i64) -> Result<i64> {
        self.conn().execute(
            "INSERT OR IGNORE INTO outbox (idempotency_key, account_id, payload, state, next_attempt_at, created_at)
             VALUES (?1, ?2, ?3, 'pending', ?4, ?4)",
            params![key, account_id, payload, now],
        )?;
        Ok(self.conn().query_row(
            "SELECT id FROM outbox WHERE idempotency_key = ?1",
            params![key],
            |r| r.get(0),
        )?)
    }

    /// Take the oldest entry that is due and mark it as sending, or `None`.
    pub fn claim_next(&self, now: i64) -> Result<Option<OutboxEntry>> {
        let tx = self.conn().unchecked_transaction()?;
        let found = tx
            .query_row(
                &format!("SELECT {COLUMNS} FROM outbox WHERE state = 'pending' AND next_attempt_at <= ?1 ORDER BY next_attempt_at, id LIMIT 1"),
                params![now],
                entry,
            )
            .optional()?;
        let claimed = match found {
            Some(mut e) => {
                tx.execute(
                    "UPDATE outbox SET state = 'sending' WHERE id = ?1",
                    params![e.id],
                )?;
                e.state = OutboxState::Sending;
                Some(e)
            }
            None => None,
        };
        tx.commit()?;
        Ok(claimed)
    }

    pub fn mark_sent(&self, id: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE outbox SET state = 'sent', last_error = NULL WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    /// Record a failed attempt. With `retry_at` the entry goes back to pending until
    /// `RETRY_LIMIT` attempts; with `None` (a permanent error such as a rejected post) it fails at once.
    pub fn mark_failed(&self, id: i64, error: &str, retry_at: Option<i64>) -> Result<()> {
        self.conn().execute(
            "UPDATE outbox SET attempts = attempts + 1, last_error = ?2,
               state = CASE WHEN ?3 IS NULL OR attempts + 1 >= ?4 THEN 'failed' ELSE 'pending' END,
               next_attempt_at = COALESCE(?3, next_attempt_at)
             WHERE id = ?1",
            params![id, error, retry_at, RETRY_LIMIT],
        )?;
        Ok(())
    }

    /// Put entries left in `sending` by a crash back in line. Run once at startup.
    /// The idempotency key keeps a retry of an already-delivered post from doubling.
    pub fn recover_sending(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE outbox SET state = 'pending' WHERE state = 'sending'",
            [],
        )?)
    }

    /// Let the person retry a failed entry now.
    pub fn retry_now(&self, id: i64, now: i64) -> Result<()> {
        self.conn().execute("UPDATE outbox SET state = 'pending', attempts = 0, next_attempt_at = ?2 WHERE id = ?1 AND state = 'failed'", params![id, now])?;
        Ok(())
    }

    pub fn discard(&self, id: i64) -> Result<()> {
        self.conn().execute(
            "DELETE FROM outbox WHERE id = ?1 AND state != 'sending'",
            params![id],
        )?;
        Ok(())
    }

    /// Everything not yet sent, oldest first.
    pub fn outbox(&self) -> Result<Vec<OutboxEntry>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT {COLUMNS} FROM outbox WHERE state != 'sent' ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([], entry)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Remove sent entries older than `before`.
    pub fn purge_sent(&self, before: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM outbox WHERE state = 'sent' AND created_at < ?1",
            params![before],
        )?)
    }
}
