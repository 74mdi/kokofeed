use kokofeed_model::{AccountId, Post};
use rusqlite::{params, OptionalExtension};

use crate::error::Result;
use crate::Store;

/// Where the person was in a feed, and where the next page starts.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedState {
    pub next_cursor: Option<String>,
    pub scroll_post_id: Option<String>,
    pub scroll_offset: f32,
}

impl Store {
    /// Cache a page. With `replace`, the feed is rebuilt from this page
    /// (a refresh). Without it, the page is appended after what is cached
    /// (scrolling down). Posts are upserted and searchable.
    pub fn cache_page(
        &self,
        account: &AccountId,
        feed_key: &str,
        posts: &[Post],
        next_cursor: Option<&str>,
        replace: bool,
    ) -> Result<()> {
        let tx = self.conn().unchecked_transaction()?;
        if replace {
            tx.execute(
                "DELETE FROM feed_items WHERE account_id = ?1 AND feed_key = ?2",
                params![account.0, feed_key],
            )?;
        }
        let start: i64 =
            tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM feed_items WHERE account_id = ?1 AND feed_key = ?2", params![account.0, feed_key], |r| r.get(0))?;
        for (position, post) in (start..).zip(posts) {
            let json = serde_json::to_string(post)?;
            tx.execute(
                "INSERT INTO posts (account_id, post_id, created_at, json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account_id, post_id) DO UPDATE SET json = excluded.json, created_at = excluded.created_at",
                params![account.0, post.id.0, post.created_at.0, json],
            )?;
            tx.execute(
                "DELETE FROM post_fts WHERE account_id = ?1 AND post_id = ?2",
                params![account.0, post.id.0],
            )?;
            tx.execute(
                "INSERT INTO post_fts (body, author, account_id, post_id) VALUES (?1, ?2, ?3, ?4)",
                params![
                    post.text.to_plain(),
                    format!(
                        "{} {}",
                        post.author.handle,
                        post.author.display_name.as_deref().unwrap_or("")
                    ),
                    account.0,
                    post.id.0
                ],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO feed_items (account_id, feed_key, position, post_id) VALUES (?1, ?2, ?3, ?4)",
                params![account.0, feed_key, position, post.id.0],
            )?;
        }
        tx.execute(
            "INSERT INTO feed_state (account_id, feed_key, next_cursor) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id, feed_key) DO UPDATE SET next_cursor = excluded.next_cursor",
            params![account.0, feed_key, next_cursor],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cached posts of a feed in display order. Reads never need the network, so this works offline.
    pub fn read_feed(
        &self,
        account: &AccountId,
        feed_key: &str,
        limit: usize,
    ) -> Result<Vec<Post>> {
        let mut stmt = self.conn().prepare(
            "SELECT p.json FROM feed_items f JOIN posts p ON p.account_id = f.account_id AND p.post_id = f.post_id
             WHERE f.account_id = ?1 AND f.feed_key = ?2 ORDER BY f.position LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![account.0, feed_key, limit as i64], |r| {
            r.get::<_, String>(0)
        })?;
        rows.map(|json| Ok(serde_json::from_str(&json?)?)).collect()
    }

    pub fn save_scroll(
        &self,
        account: &AccountId,
        feed_key: &str,
        post_id: &str,
        offset: f32,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO feed_state (account_id, feed_key, scroll_post_id, scroll_offset) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, feed_key) DO UPDATE SET scroll_post_id = excluded.scroll_post_id, scroll_offset = excluded.scroll_offset",
            params![account.0, feed_key, post_id, offset],
        )?;
        Ok(())
    }

    pub fn feed_state(&self, account: &AccountId, feed_key: &str) -> Result<Option<FeedState>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT next_cursor, scroll_post_id, scroll_offset FROM feed_state WHERE account_id = ?1 AND feed_key = ?2",
                params![account.0, feed_key],
                |r| Ok(FeedState { next_cursor: r.get(0)?, scroll_post_id: r.get(1)?, scroll_offset: r.get(2)? }),
            )
            .optional()?)
    }
}
