use kokofeed_atproto::Session;
use kokofeed_model::{
    Account, AccountId, Counts, FeedPage, Network, Post, PostViewer, Profile, ProfileViewer,
    RemoteId, RichText, SessionState, Timestamp, Visibility,
};

use crate::{merge_home, AccountBook, CoreError, Credentials, MemorySecrets, SecretStore};

fn account(id: &str, network: Network) -> Account {
    Account {
        id: AccountId(id.to_owned()),
        network,
        server: "example.social".to_owned(),
        handle: format!("{id}@example.social"),
        remote_id: RemoteId("1".to_owned()),
        display_name: None,
        avatar_url: None,
        state: SessionState::Active,
    }
}

fn mastodon(token: &str) -> Credentials {
    Credentials::Mastodon {
        origin: "https://example.social".to_owned(),
        client_id: "cid".to_owned(),
        client_secret: "csecret".to_owned(),
        access_token: token.to_owned(),
        scope: "read write follow push".to_owned(),
    }
}

fn bluesky() -> Credentials {
    Credentials::Bluesky {
        session: Box::new(Session {
            did: "did:plc:abcdefghijklmnopqrstuvwx".to_owned(),
            handle: Some("me.test".to_owned()),
            pds: "https://pds.example".to_owned(),
            issuer: "https://bsky.social".to_owned(),
            token_endpoint: "https://bsky.social/oauth/token".to_owned(),
            revocation_endpoint: None,
            access_token: "bsky-access".to_owned(),
            refresh_token: "bsky-refresh".to_owned(),
            expires_at_ms: 5,
            scope: "atproto".to_owned(),
            auth_nonce: None,
            pds_nonce: None,
        }),
        dpop_key: vec![9; 32],
    }
}

#[test]
fn accounts_round_trip_in_the_order_they_were_added() {
    let book = AccountBook::new(MemorySecrets::default());
    assert!(book.list().unwrap().is_empty());
    book.add(account("b", Network::Bluesky), bluesky()).unwrap();
    book.add(account("m", Network::Mastodon), mastodon("t1"))
        .unwrap();
    let ids: Vec<String> = book.list().unwrap().into_iter().map(|a| a.id.0).collect();
    assert_eq!(ids, ["b", "m"]);
    assert_eq!(
        book.credentials(&AccountId("m".to_owned())).unwrap(),
        mastodon("t1")
    );
    assert_eq!(
        book.credentials(&AccountId("b".to_owned())).unwrap(),
        bluesky()
    );
    assert_eq!(
        book.add(account("m", Network::Mastodon), mastodon("t2")),
        Err(CoreError::Duplicate)
    );
}

#[test]
fn credentials_can_be_replaced_and_state_changed() {
    let book = AccountBook::new(MemorySecrets::default());
    let id = AccountId("m".to_owned());
    book.add(account("m", Network::Mastodon), mastodon("old"))
        .unwrap();
    book.update_credentials(&id, mastodon("new")).unwrap();
    book.set_state(&id, SessionState::Expired).unwrap();
    assert_eq!(book.credentials(&id).unwrap(), mastodon("new"));
    assert_eq!(book.list().unwrap()[0].state, SessionState::Expired);
    assert_eq!(
        book.set_state(&AccountId("nope".to_owned()), SessionState::Revoked),
        Err(CoreError::UnknownAccount)
    );
}

#[test]
fn removing_forgets_the_secrets_too() {
    let secrets = MemorySecrets::default();
    let book = AccountBook::new(secrets);
    let id = AccountId("m".to_owned());
    book.add(account("m", Network::Mastodon), mastodon("t"))
        .unwrap();
    book.remove(&id).unwrap();
    book.remove(&id).unwrap();
    assert!(book.list().unwrap().is_empty());
    assert_eq!(book.credentials(&id), Err(CoreError::UnknownAccount));
}

#[test]
fn a_damaged_entry_is_reported_not_skipped() {
    let secrets = MemorySecrets::default();
    secrets.set("accounts", br#"["m"]"#).unwrap();
    secrets.set("account/m", b"{not json").unwrap();
    let book = AccountBook::new(secrets);
    assert!(matches!(book.list(), Err(CoreError::Corrupt(_))));
}

#[test]
fn debug_output_hides_every_secret() {
    let text = format!("{:?} {:?}", mastodon("tok-123"), bluesky());
    for secret in ["tok-123", "csecret", "bsky-access", "bsky-refresh"] {
        assert!(!text.contains(secret), "{secret} leaked");
    }
}

fn post(id: &str, at: i64, network: Network) -> Post {
    let author = Profile {
        network,
        remote_id: RemoteId("a".to_owned()),
        handle: "a".to_owned(),
        display_name: None,
        avatar_url: None,
        banner_url: None,
        bio: None,
        followers: None,
        following: None,
        posts: None,
        is_bot: false,
        viewer: ProfileViewer::default(),
        labels: vec![],
    };
    Post {
        network,
        id: RemoteId(id.to_owned()),
        cid: None,
        url: None,
        author,
        created_at: Timestamp(at),
        edited_at: None,
        text: RichText::default(),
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

fn page(posts: Vec<Post>, more: bool) -> FeedPage {
    FeedPage {
        posts,
        next_cursor: more.then(|| "next".to_owned()),
    }
}

fn ids(m: &crate::MergedPage) -> Vec<&str> {
    m.items.iter().map(|i| i.post.id.0.as_str()).collect()
}

#[test]
fn complete_pages_merge_newest_first() {
    let a = AccountId("a".to_owned());
    let b = AccountId("b".to_owned());
    let merged = merge_home(vec![
        (
            a,
            page(
                vec![
                    post("a2", 50, Network::Mastodon),
                    post("a1", 10, Network::Mastodon),
                ],
                false,
            ),
        ),
        (
            b,
            page(
                vec![
                    post("b2", 40, Network::Bluesky),
                    post("b1", 20, Network::Bluesky),
                ],
                false,
            ),
        ),
    ]);
    assert_eq!(ids(&merged), ["a2", "b2", "b1", "a1"]);
    assert!(merged.more.is_empty());
}

#[test]
fn a_long_page_waits_for_a_short_one_so_nothing_is_skipped() {
    let a = AccountId("a".to_owned());
    let b = AccountId("b".to_owned());
    // Account a has more history after its oldest post here (t=30). Account b's posts older
    // than 30 must wait, or a's next page could slot in above them.
    let merged = merge_home(vec![
        (
            a.clone(),
            page(
                vec![
                    post("a2", 60, Network::Mastodon),
                    post("a1", 30, Network::Mastodon),
                ],
                true,
            ),
        ),
        (
            AccountId("b".to_owned()),
            page(
                vec![
                    post("b3", 55, Network::Bluesky),
                    post("b2", 25, Network::Bluesky),
                    post("b1", 5, Network::Bluesky),
                ],
                true,
            ),
        ),
    ]);
    assert_eq!(ids(&merged), ["a2", "b3", "a1"]);
    assert_eq!(merged.more, vec![a, b]);
}

#[test]
fn duplicates_collapse_but_a_boost_stays_separate() {
    let mut boosted = post("x", 20, Network::Mastodon);
    boosted.boosted_by = Some(post("y", 0, Network::Mastodon).author);
    let merged = merge_home(vec![
        (
            AccountId("a".to_owned()),
            page(vec![post("x", 20, Network::Mastodon)], false),
        ),
        (
            AccountId("b".to_owned()),
            page(vec![post("x", 20, Network::Mastodon), boosted], false),
        ),
    ]);
    assert_eq!(merged.items.len(), 2);
}
