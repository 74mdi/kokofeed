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

mod hub_tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use std::sync::Arc;

    use kokofeed_atproto::{AtprotoError, DpopKey, OAuthClient, Session};
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_model::{Account, AccountId, FeedKind, Network, RemoteId, SessionState};

    use crate::{
        AccountBook, CoreError, Credentials, Entropy, Hub, Interaction, MemorySecrets, Outgoing,
        SecretError, SecretStore,
    };

    const BSKY_FEED: &str =
        include_str!("../../kokofeed-atproto/tests/fixtures/feed-bsky-app.json");
    const MASTO_STATUS: &str =
        include_str!("../../kokofeed-mastodon/tests/fixtures/status-reply.json");
    const DID: &str = "did:plc:abcdefghijklmnopqrstuvwx";
    const NOW: i64 = 1_700_000_000_000;

    struct Counter(AtomicU8);

    impl Entropy for Counter {
        fn fill(&self, bytes: &mut [u8]) {
            let n = self.0.fetch_add(1, Ordering::SeqCst);
            bytes.fill(n);
        }
    }

    /// Wraps a store so a test can make saving fail.
    struct Flaky {
        inner: MemorySecrets,
        fail: Arc<AtomicBool>,
    }

    impl SecretStore for Flaky {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
            self.inner.get(key)
        }

        fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
            if self.fail.load(Ordering::SeqCst) {
                return Err(SecretError("disk full".to_owned()));
            }
            self.inner.set(key, value)
        }

        fn remove(&self, key: &str) -> Result<(), SecretError> {
            self.inner.remove(key)
        }
    }

    fn account(id: &str, network: Network) -> Account {
        Account {
            id: AccountId(id.to_owned()),
            network,
            server: "example".to_owned(),
            handle: id.to_owned(),
            remote_id: kokofeed_model::RemoteId("1".to_owned()),
            display_name: None,
            avatar_url: None,
            state: SessionState::Active,
        }
    }

    fn bluesky_creds(expires_at_ms: i64) -> Credentials {
        Credentials::Bluesky {
            session: Box::new(Session {
                did: DID.to_owned(),
                handle: Some("me.test".to_owned()),
                pds: "https://pds.example".to_owned(),
                issuer: "https://bsky.social".to_owned(),
                token_endpoint: "https://bsky.social/oauth/token".to_owned(),
                revocation_endpoint: None,
                access_token: "at-old".to_owned(),
                refresh_token: "rt-old".to_owned(),
                expires_at_ms,
                scope: "atproto".to_owned(),
                auth_nonce: None,
                pds_nonce: None,
            }),
            dpop_key: DpopKey::from_random(&[42; 32]).unwrap().private_bytes(),
        }
    }

    fn mastodon_creds() -> Credentials {
        Credentials::Mastodon {
            origin: "https://example.social".to_owned(),
            client_id: "cid".to_owned(),
            client_secret: "cs".to_owned(),
            access_token: "masto-token".to_owned(),
            scope: "read write follow push".to_owned(),
        }
    }

    fn hub<S: SecretStore + 'static>(steps: Vec<Step>, secrets: S) -> Hub<ScriptedTransport, S> {
        Hub::new(
            ScriptedTransport::new(steps).with_clock(NOW),
            AccountBook::new(secrets),
            Arc::new(Counter(AtomicU8::new(1))),
            "kokofeed-test/0",
            OAuthClient {
                client_id: "https://kokofeed.pages.dev/oauth/client-metadata-web.json".to_owned(),
                redirect_uri: "https://kokofeed.pages.dev/oauth/callback".to_owned(),
            },
        )
    }

    fn rotated() -> String {
        format!(
            r#"{{"access_token":"at-new","token_type":"DPoP","refresh_token":"rt-new","expires_in":1800,"scope":"atproto","sub":"{DID}"}}"#
        )
    }

    fn id(s: &str) -> AccountId {
        AccountId(s.to_owned())
    }

    #[tokio::test]
    async fn a_mastodon_account_fetches_with_its_token_and_returns_a_cursor() {
        let body = format!("[{MASTO_STATUS}]");
        let link = r#"<https://example.social/api/v1/timelines/home?max_id=99>; rel="next""#;
        let h = hub(
            vec![Step::any(status(200, &[("Link", link)], &body))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let page = h.fetch(&id("m"), &FeedKind::Home, None).await.unwrap();
        assert_eq!(page.posts.len(), 1);
        assert_eq!(page.next_cursor.as_deref(), Some("99"));
    }

    #[tokio::test]
    async fn a_mastodon_profile_carries_the_relationship_the_account_answer_lacks() {
        // The account answer on Mastodon has no relationship in it, so the button on a profile
        // this account already follows used to read "follow". The relationship is a second
        // request and its answer is the one the profile shows.
        let who = r#"{"id":"2","username":"ana","acct":"ana","display_name":"Ana","locked":false,"bot":false,"created_at":"2026-12-01T00:00:00.000Z","note":"","url":"https://example.social/@ana","avatar":"","header":"","followers_count":6,"following_count":1,"statuses_count":1,"emojis":[],"fields":[]}"#;
        let rel = r#"[{"id":"2","following":true,"showing_reblogs":true,"notifying":false,"followed_by":false,"blocking":false,"blocked_by":false,"muting":false,"muting_notifications":false,"requested":false,"domain_blocking":false,"endorsed":false,"note":"","languages":null}]"#;
        let h = hub(
            vec![Step::any(json_ok(who)), Step::any(json_ok(rel))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let profile = h
            .profile(&id("m"), Network::Mastodon, &RemoteId("2".to_owned()))
            .await
            .unwrap();
        assert!(
            profile.viewer.following,
            "the profile did not carry the relationship"
        );
    }

    #[tokio::test]
    async fn an_expired_bluesky_session_is_refreshed_and_saved_before_the_feed_loads() {
        let h = hub(
            vec![
                Step::any(status(200, &[], &rotated())),
                Step::any(json_ok(BSKY_FEED)),
            ],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(5))
            .unwrap();
        let page = h.fetch(&id("b"), &FeedKind::Home, None).await.unwrap();
        assert_eq!(page.posts.len(), 6);
        match h.book().credentials(&id("b")).unwrap() {
            Credentials::Bluesky { session, .. } => {
                assert_eq!(
                    (
                        session.access_token.as_str(),
                        session.refresh_token.as_str()
                    ),
                    ("at-new", "rt-new")
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_session_the_server_ended_is_marked_expired() {
        let h = hub(
            vec![Step::any(status(400, &[], r#"{"error":"invalid_grant"}"#))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(5))
            .unwrap();
        let err = h.fetch(&id("b"), &FeedKind::Home, None).await.unwrap_err();
        assert_eq!(err, CoreError::Bluesky(AtprotoError::SessionEnded));
        assert_eq!(h.book().list().unwrap()[0].state, SessionState::Expired);
    }

    #[tokio::test]
    async fn a_failed_save_of_new_tokens_is_reported() {
        let fail = Arc::new(AtomicBool::new(false));
        let store = Flaky {
            inner: MemorySecrets::default(),
            fail: Arc::clone(&fail),
        };
        let h = hub(vec![Step::any(status(200, &[], &rotated()))], store);
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(5))
            .unwrap();
        fail.store(true, Ordering::SeqCst);
        let err = h.fetch(&id("b"), &FeedKind::Home, None).await.unwrap_err();
        assert!(
            matches!(err, CoreError::Bluesky(AtprotoError::Persist(ref m)) if m.contains("disk full"))
        );
    }

    #[tokio::test]
    async fn one_failing_account_does_not_hide_the_others() {
        let h = hub(
            vec![
                Step::any(json_ok(BSKY_FEED)),
                Step::any(status(
                    401,
                    &[],
                    r#"{"error":"The access token is invalid"}"#,
                )),
            ],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let home = h.home_unified(&HashMap::new()).await.unwrap();
        assert_eq!(home.page.items.len(), 6);
        assert_eq!(home.failures.len(), 1);
        assert_eq!(home.failures[0].0, id("m"));
        assert!(home.cursors.contains_key(&id("b")));
        assert!(home.page.items.iter().all(|i| i.account == id("b")));
    }

    #[tokio::test]
    async fn liking_and_unliking_on_bluesky_keep_the_record_and_counts_in_step() {
        let h = hub(
            vec![
                Step::any(json_ok(BSKY_FEED)),
                Step::any(json_ok(&format!(
                    r#"{{"uri":"at://{DID}/app.bsky.feed.like/1","cid":"c"}}"#
                ))),
                Step::any(json_ok("{}")),
            ],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        let post = h
            .fetch(&id("b"), &FeedKind::Home, None)
            .await
            .unwrap()
            .posts
            .remove(0);
        let liked = h
            .interact(&id("b"), &post, Interaction::Like)
            .await
            .unwrap();
        assert!(liked.viewer.liked);
        assert_eq!(liked.counts.likes, post.counts.likes + 1);
        let record = liked.viewer.like_record.clone().unwrap();
        assert!(record.ends_with("/app.bsky.feed.like/1"));
        let undone = h
            .interact(&id("b"), &liked, Interaction::Unlike)
            .await
            .unwrap();
        assert!(!undone.viewer.liked && undone.viewer.like_record.is_none());
        assert_eq!(undone.counts.likes, post.counts.likes);
        let again = h.interact(&id("b"), &undone, Interaction::Unlike).await;
        assert_eq!(again.unwrap_err(), CoreError::MissingRecord);
    }

    #[tokio::test]
    async fn a_post_from_another_network_is_refused() {
        let h = hub(
            vec![Step::any(json_ok(BSKY_FEED))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let post = h
            .fetch(&id("b"), &FeedKind::Home, None)
            .await
            .unwrap()
            .posts
            .remove(0);
        let err = h
            .interact(&id("m"), &post, Interaction::Like)
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }

    #[tokio::test]
    async fn publishing_on_mastodon_sends_the_text_and_key_and_returns_the_id() {
        let h = hub(
            vec![Step::on(
                "POST https://example.social/api/v1/statuses",
                json_ok(MASTO_STATUS),
            )],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let out = Outgoing {
            text: "hello".to_owned(),
            idempotency_key: "outbox-1".to_owned(),
            ..Outgoing::default()
        };
        let posted = h.publish(&id("m"), &out).await.unwrap();
        assert!(!posted.is_empty());
    }

    #[tokio::test]
    async fn a_content_warning_is_refused_on_bluesky() {
        let h = hub(vec![], MemorySecrets::default());
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        let out = Outgoing {
            text: "hello".to_owned(),
            content_warning: Some("spoilers".to_owned()),
            ..Outgoing::default()
        };
        let err = h.publish(&id("b"), &out).await.unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }

    #[tokio::test]
    async fn publishing_on_bluesky_returns_the_record_address() {
        let uri = format!("at://{DID}/app.bsky.feed.post/3k");
        let h = hub(
            vec![Step::any(json_ok(&format!(
                r#"{{"uri":"{uri}","cid":"c"}}"#
            )))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        let out = Outgoing {
            text: "hello".to_owned(),
            ..Outgoing::default()
        };
        assert_eq!(h.publish(&id("b"), &out).await.unwrap(), uri);
    }

    const THREAD: &str = include_str!("../../kokofeed-atproto/tests/fixtures/thread.json");

    #[tokio::test]
    async fn a_bluesky_thread_comes_back_as_a_tree() {
        let h = hub(
            vec![Step::any(json_ok(BSKY_FEED)), Step::any(json_ok(THREAD))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        let post = h
            .fetch(&id("b"), &FeedKind::Home, None)
            .await
            .unwrap()
            .posts
            .remove(0);
        let thread = h.thread(&id("b"), &post).await.unwrap();
        assert!(matches!(
            thread.focus,
            kokofeed_model::ThreadNode::Post { .. }
        ));
    }

    #[tokio::test]
    async fn a_thread_for_a_post_from_another_network_is_refused() {
        let h = hub(
            vec![Step::any(json_ok(BSKY_FEED))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let post = h
            .fetch(&id("b"), &FeedKind::Home, None)
            .await
            .unwrap()
            .posts
            .remove(0);
        let err = h.thread(&id("m"), &post).await.unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }

    fn someone(network: Network) -> kokofeed_model::Profile {
        kokofeed_model::Profile {
            network,
            remote_id: kokofeed_model::RemoteId("5".to_owned()),
            handle: "them@example.social".to_owned(),
            display_name: None,
            avatar_url: None,
            banner_url: None,
            bio: None,
            followers: None,
            following: None,
            posts: None,
            is_bot: false,
            viewer: kokofeed_model::ProfileViewer::default(),
            labels: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_mastodon_search_returns_hashtags_and_no_cursor_when_there_are_no_posts() {
        let h = hub(
            vec![Step::any(json_ok(
                r#"{"accounts":[],"statuses":[],"hashtags":[{"name":"rust"}]}"#,
            ))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let page = h.search(&id("m"), "rust", None).await.unwrap();
        assert_eq!(page.hashtags, ["rust"]);
        assert_eq!(page.cursor, None);
    }

    #[tokio::test]
    async fn a_bluesky_search_asks_for_people_and_posts() {
        let h = hub(
            vec![
                Step::any(json_ok(r#"{"actors":[]}"#)),
                Step::any(json_ok(r#"{"posts":[]}"#)),
            ],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("b", Network::Bluesky), bluesky_creds(NOW + 900_000))
            .unwrap();
        let page = h.search(&id("b"), "rust", None).await.unwrap();
        assert!(page.people.is_empty() && page.posts.is_empty());
    }

    #[tokio::test]
    async fn following_on_mastodon_answers_the_new_relationship() {
        let h = hub(
            vec![Step::any(json_ok(
                r#"{"id":"5","following":true,"followed_by":false,"blocking":false,"blocked_by":false,"muting":false}"#,
            ))],
            MemorySecrets::default(),
        );
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let viewer = h
            .relate(
                &id("m"),
                &someone(Network::Mastodon),
                crate::Relation::Follow,
            )
            .await
            .unwrap();
        assert!(viewer.following && !viewer.muted);
    }

    #[tokio::test]
    async fn following_someone_from_the_other_network_is_refused() {
        let h = hub(vec![], MemorySecrets::default());
        h.book()
            .add(account("m", Network::Mastodon), mastodon_creds())
            .unwrap();
        let err = h
            .relate(
                &id("m"),
                &someone(Network::Bluesky),
                crate::Relation::Follow,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }
}
