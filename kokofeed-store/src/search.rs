use kokofeed_model::{AccountId, RemoteId};
use rusqlite::params;

use crate::error::Result;
use crate::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub account: AccountId,
    pub post_id: RemoteId,
}

/// Turn what a person typed into a safe FTS5 query: each word quoted, the last one a prefix.
/// Returns `None` when nothing searchable is left.
fn match_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let last = words.len().checked_sub(1)?;
    let parts: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == last {
                format!("\"{w}\"*")
            } else {
                format!("\"{w}\"")
            }
        })
        .collect();
    Some(parts.join(" "))
}

impl Store {
    /// Search cached posts and authors. Works offline. Best matches first.
    pub fn search_cached(&self, input: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(query) = match_query(input) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn().prepare("SELECT account_id, post_id FROM post_fts WHERE post_fts MATCH ?1 ORDER BY rank LIMIT ?2")?;
        let rows = stmt.query_map(params![query, limit as i64], |r| {
            Ok(SearchHit {
                account: AccountId(r.get(0)?),
                post_id: RemoteId(r.get(1)?),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::match_query;

    #[test]
    fn builds_safe_queries() {
        assert_eq!(
            match_query("rust lang").as_deref(),
            Some("\"rust\" \"lang\"*")
        );
        assert_eq!(
            match_query("a\" OR b*").as_deref(),
            Some("\"a\" \"OR\" \"b\"*")
        );
        assert_eq!(match_query("   ").as_deref(), None);
        assert_eq!(match_query("\"*()").as_deref(), None);
    }
}
