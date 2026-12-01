use kokofeed_model::*;

use super::*;

fn account(id: &str) -> Account {
    Account {
        id: AccountId(id.into()),
        network: Network::Mastodon,
        server: "mastodon.example".into(),
        handle: format!("{id}@mastodon.example"),
        remote_id: RemoteId("1".into()),
        display_name: None,
        avatar_url: None,
        state: SessionState::Active,
    }
}

fn profile(handle: &str) -> Profile {
    Profile {
        network: Network::Mastodon,
        remote_id: RemoteId(handle.into()),
        handle: handle.into(),
        display_name: Some("Ana Ünal".into()),
        avatar_url: None,
        banner_url: None,
        bio: None,
        followers: None,
        following: None,
        posts: None,
        is_bot: false,
        viewer: ProfileViewer::default(),
        labels: vec![],
    }
}

fn post(id: &str, text: &str, at: i64) -> Post {
    Post {
        network: Network::Mastodon,
        id: RemoteId(id.into()),
        cid: None,
        url: None,
        author: profile("ana@mastodon.example"),
        created_at: Timestamp(at),
        edited_at: None,
        text: RichText::from_plain(text),
        languages: vec![],
        content_warning: None,
        media: vec![],
        card: None,
        poll: None,
        quote: None,
        reply: None,
        boosted_by: None,
        visibility: Visibility::Public,
        counts: Counts::default(),
        viewer: PostViewer::default(),
        labels: vec![],
    }
}

fn store_with(ids: &[&str]) -> Store {
    let s = Store::open_in_memory().unwrap();
    for id in ids {
        s.upsert_account(&account(id)).unwrap();
    }
    s
}

#[test]
fn accounts_keep_their_order_and_update_in_place() {
    let s = store_with(&["b", "a", "c"]);
    let mut a = account("a");
    a.state = SessionState::Expired;
    s.upsert_account(&a).unwrap();
    let all = s.accounts().unwrap();
    assert_eq!(
        all.iter().map(|x| x.id.0.as_str()).collect::<Vec<_>>(),
        ["b", "a", "c"]
    );
    assert_eq!(all[1].state, SessionState::Expired);
}

#[test]
fn timeline_pages_append_and_refresh_replaces() {
    let s = store_with(&["a"]);
    let id = AccountId("a".into());
    s.cache_page(
        &id,
        "home",
        &[post("3", "three", 3), post("2", "two", 2)],
        Some("c2"),
        true,
    )
    .unwrap();
    s.cache_page(&id, "home", &[post("1", "one", 1)], None, false)
        .unwrap();
    let ids: Vec<_> = s
        .read_feed(&id, "home", 10)
        .unwrap()
        .into_iter()
        .map(|p| p.id.0)
        .collect();
    assert_eq!(ids, ["3", "2", "1"]);
    assert_eq!(
        s.feed_state(&id, "home").unwrap().unwrap().next_cursor,
        None
    );
    s.cache_page(&id, "home", &[post("4", "four", 4)], Some("c9"), true)
        .unwrap();
    let ids: Vec<_> = s
        .read_feed(&id, "home", 10)
        .unwrap()
        .into_iter()
        .map(|p| p.id.0)
        .collect();
    assert_eq!(ids, ["4"]);
    assert_eq!(
        s.feed_state(&id, "home")
            .unwrap()
            .unwrap()
            .next_cursor
            .as_deref(),
        Some("c9")
    );
}

#[test]
fn scroll_position_survives_new_pages() {
    let s = store_with(&["a"]);
    let id = AccountId("a".into());
    s.cache_page(&id, "home", &[post("2", "x", 2)], Some("c"), true)
        .unwrap();
    s.save_scroll(&id, "home", "2", 41.5).unwrap();
    s.cache_page(&id, "home", &[post("1", "y", 1)], Some("d"), false)
        .unwrap();
    let st = s.feed_state(&id, "home").unwrap().unwrap();
    assert_eq!(
        (st.scroll_post_id.as_deref(), st.scroll_offset),
        (Some("2"), 41.5)
    );
    assert_eq!(st.next_cursor.as_deref(), Some("d"));
    assert_eq!(s.feed_state(&id, "none").unwrap(), None);
}

#[test]
fn a_post_in_two_feeds_is_stored_once() {
    let s = store_with(&["a"]);
    let id = AccountId("a".into());
    s.cache_page(&id, "home", &[post("1", "same", 1)], None, true)
        .unwrap();
    s.cache_page(&id, "local", &[post("1", "same edited", 1)], None, true)
        .unwrap();
    assert_eq!(
        s.read_feed(&id, "home", 10).unwrap()[0].text.to_plain(),
        "same edited"
    );
    assert_eq!(s.search_cached("same", 10).unwrap().len(), 1);
}

#[test]
fn search_finds_text_and_authors_with_prefix_and_diacritics() {
    let s = store_with(&["a"]);
    let id = AccountId("a".into());
    s.cache_page(
        &id,
        "home",
        &[
            post("1", "Learning Rust today", 1),
            post("2", "Bread recipe", 2),
        ],
        None,
        true,
    )
    .unwrap();
    assert_eq!(s.search_cached("rus", 10).unwrap()[0].post_id.0, "1");
    assert_eq!(s.search_cached("unal", 10).unwrap().len(), 2);
    assert!(s.search_cached("\" OR ) * (", 10).unwrap().is_empty());
    assert!(s.search_cached("", 10).unwrap().is_empty());
    assert!(s.search_cached("nothinghere", 10).unwrap().is_empty());
}

#[test]
fn removing_an_account_clears_its_cache_and_search() {
    let s = store_with(&["a", "b"]);
    let (a, b) = (AccountId("a".into()), AccountId("b".into()));
    s.cache_page(&a, "home", &[post("1", "alpha", 1)], None, true)
        .unwrap();
    s.cache_page(&b, "home", &[post("1", "alpha", 1)], None, true)
        .unwrap();
    s.remove_account(&a).unwrap();
    assert!(s.read_feed(&a, "home", 10).unwrap().is_empty());
    assert_eq!(s.feed_state(&a, "home").unwrap(), None);
    let hits = s.search_cached("alpha", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].account, b);
    assert_eq!(s.accounts().unwrap().len(), 1);
}

#[test]
fn drafts_save_update_and_delete() {
    let s = store_with(&[]);
    let id = s.save_draft(None, "{\"t\":1}", 10).unwrap();
    let other = s.save_draft(None, "{\"t\":2}", 20).unwrap();
    s.save_draft(Some(id), "{\"t\":3}", 30).unwrap();
    let drafts = s.drafts().unwrap();
    assert_eq!(drafts.iter().map(|d| d.0).collect::<Vec<_>>(), [id, other]);
    s.delete_draft(id).unwrap();
    assert_eq!(s.drafts().unwrap().len(), 1);
}

#[test]
fn outbox_is_idempotent_and_retries_with_a_limit() {
    let s = store_with(&[]);
    let id = s.enqueue("k1", "a", "{}", 100).unwrap();
    assert_eq!(s.enqueue("k1", "a", "{}", 105).unwrap(), id);
    assert_eq!(s.outbox().unwrap().len(), 1);
    assert!(s.claim_next(99).unwrap().is_none());
    let e = s.claim_next(100).unwrap().unwrap();
    assert_eq!(e.state, OutboxState::Sending);
    assert!(
        s.claim_next(1000).unwrap().is_none(),
        "a claimed entry is not handed out twice"
    );
    s.mark_failed(id, "offline", Some(200)).unwrap();
    assert!(s.claim_next(150).unwrap().is_none());
    for _ in 1..RETRY_LIMIT {
        s.claim_next(10_000).unwrap().unwrap();
        s.mark_failed(id, "offline", Some(300)).unwrap();
    }
    let e = &s.outbox().unwrap()[0];
    assert_eq!((e.state, e.attempts), (OutboxState::Failed, RETRY_LIMIT));
    assert_eq!(e.last_error.as_deref(), Some("offline"));
    s.retry_now(id, 500).unwrap();
    assert_eq!(s.claim_next(500).unwrap().unwrap().attempts, 0);
}

#[test]
fn permanent_errors_fail_at_once_and_sent_entries_leave_the_queue() {
    let s = store_with(&[]);
    let a = s.enqueue("a", "x", "{}", 1).unwrap();
    let b = s.enqueue("b", "x", "{}", 2).unwrap();
    s.claim_next(5).unwrap();
    s.mark_failed(a, "rejected", None).unwrap();
    s.claim_next(5).unwrap();
    s.mark_sent(b).unwrap();
    let left = s.outbox().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].state, OutboxState::Failed);
    assert_eq!(s.purge_sent(10).unwrap(), 1);
    s.discard(a).unwrap();
    assert!(s.outbox().unwrap().is_empty());
}

#[test]
fn crash_recovery_requeues_sending_entries() {
    let s = store_with(&[]);
    s.enqueue("k", "a", "{}", 1).unwrap();
    s.claim_next(1).unwrap().unwrap();
    assert_eq!(s.recover_sending().unwrap(), 1);
    assert!(s.claim_next(1).unwrap().is_some());
}

#[test]
fn data_survives_reopening_and_newer_schemas_are_refused() {
    let dir = std::env::temp_dir().join(format!("kokofeed-store-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("db.sqlite");
    {
        let s = Store::open(&path).unwrap();
        s.upsert_account(&account("a")).unwrap();
        s.enqueue("k", "a", "{}", 1).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.accounts().unwrap().len(), 1);
    assert_eq!(s.outbox().unwrap().len(), 1);
    drop(s);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::NewerSchema { found: 99, .. })
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}
