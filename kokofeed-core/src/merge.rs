use std::collections::HashSet;

use kokofeed_model::{AccountId, FeedPage, Network, Post, RemoteId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedItem {
    pub account: AccountId,
    pub post: Post,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPage {
    pub items: Vec<MergedItem>,
    /// Accounts that still have older posts. Ask each of them for its next page with its own
    /// cursor from the matching input page.
    pub more: Vec<AccountId>,
}

/// Merge one page from each account into one list, newest first.
///
/// An account whose page ended early may have a post older than what another account
/// returned. Showing newer posts from a long page would leave a hole when the short account's
/// next page arrives, so the list stops at the newest "last post" among accounts that have
/// more. Everything older waits for the next round.
pub fn merge_home(pages: Vec<(AccountId, FeedPage)>) -> MergedPage {
    let cutoff = pages
        .iter()
        .filter(|(_, p)| p.next_cursor.is_some())
        .filter_map(|(_, p)| p.posts.iter().map(|post| post.created_at).min())
        .max();
    let more = pages
        .iter()
        .filter(|(_, p)| p.next_cursor.is_some())
        .map(|(a, _)| a.clone())
        .collect();

    let mut items: Vec<MergedItem> = pages
        .into_iter()
        .flat_map(|(account, page)| {
            page.posts.into_iter().map(move |post| MergedItem {
                account: account.clone(),
                post,
            })
        })
        .filter(|item| match cutoff {
            None => true,
            Some(c) => item.post.created_at >= c,
        })
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.post.created_at));

    // The same post can arrive through two accounts, or a boost next to the original.
    let mut seen: HashSet<(Network, RemoteId, Option<RemoteId>)> = HashSet::new();
    items.retain(|i| {
        seen.insert((
            i.post.network,
            i.post.id.clone(),
            i.post.boosted_by.as_ref().map(|b| b.remote_id.clone()),
        ))
    });
    MergedPage { items, more }
}
