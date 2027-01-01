use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
use kokofeed_http::{origin_from_input, Client, NetError};

use super::*;

const MASTODON: &str = include_str!("../tests/fixtures/v2-mastodon.social.json");
const GTS_V2: &str = include_str!("../tests/fixtures/v2-gotosocial.json");
const GTS_V1: &str = include_str!("../tests/fixtures/v1-gotosocial.json");

#[test]
fn reads_a_recorded_mastodon_v2_document() {
    let i = parse_instance(MASTODON.as_bytes()).unwrap();
    assert_eq!(
        (i.domain.as_str(), i.software.clone()),
        ("mastodon.social", Software::Mastodon)
    );
    assert_eq!(
        i.api_version,
        Some(Version {
            major: 5,
            minor: 0,
            patch: 0
        })
    );
    let c = &i.capabilities;
    assert_eq!(
        (
            c.max_chars,
            c.max_media,
            c.max_alt_chars,
            c.max_poll_options
        ),
        (500, 4, 10_000, 4)
    );
    assert!(
        c.polls
            && c.edit_posts
            && c.scheduled_posts
            && c.follow_hashtags
            && c.quotes
            && c.video
            && c.content_warnings
    );
    assert_eq!(
        i.streaming_url.as_deref(),
        Some("wss://streaming.mastodon.social")
    );
    assert!(i.vapid_key.as_deref().unwrap().starts_with("BCk-"));
    assert_eq!(i.media.image_size_limit, Some(16_777_216));
    assert_eq!(i.chars_reserved_per_url, 23);
}

#[test]
fn reads_a_recorded_gotosocial_document_conservatively() {
    let i = parse_instance(GTS_V2.as_bytes()).unwrap();
    assert_eq!(i.software, Software::GoToSocial);
    let c = &i.capabilities;
    assert_eq!(
        (c.max_chars, c.max_media, c.max_poll_options),
        (10_000, 6, 12)
    );
    assert_eq!(i.post_formats, ["text/plain", "text/markdown"]);
    assert!(
        !c.edit_posts
            && !c.scheduled_posts
            && !c.follow_hashtags
            && !c.federated_timeline
            && !c.quotes
    );
    assert_eq!(i.chars_reserved_per_url, 25);
}

#[test]
fn reads_the_older_v1_shape() {
    let i = parse_instance(GTS_V1.as_bytes()).unwrap();
    assert_eq!(i.domain, "gts.superseriousbusiness.org");
    assert_eq!(i.capabilities.max_chars, 10_000);
}

#[test]
fn odd_fields_fall_back_instead_of_failing() {
    let doc = r#"{"domain":"x.example","version":"3.1.2","configuration":{"statuses":"nope","polls":{"max_options":"four"},"urls":[1]},"max_toot_chars":777}"#;
    let i = parse_instance(doc.as_bytes()).unwrap();
    assert_eq!(i.capabilities.max_chars, 777);
    assert_eq!(i.capabilities.max_media, 4);
    assert!(!i.capabilities.polls);
    assert!(!i.capabilities.edit_posts, "3.1 predates editing");
}

#[test]
fn detects_other_software_from_the_version_string() {
    let pleroma = r#"{"domain":"p.example","version":"2.7.2 (compatible; Pleroma 2.6.1)"}"#;
    let i = parse_instance(pleroma.as_bytes()).unwrap();
    assert_eq!(i.software, Software::Pleroma);
    assert_eq!(
        i.api_version,
        Some(Version {
            major: 2,
            minor: 7,
            patch: 2
        })
    );
    let akkoma = r#"{"domain":"a.example","version":"2.7.2 (compatible; Akkoma 3.10)"}"#;
    assert_eq!(
        parse_instance(akkoma.as_bytes()).unwrap().software,
        Software::Akkoma
    );
}

#[test]
fn not_mastodon_is_a_clear_error() {
    for body in [
        "",
        "<html></html>",
        "[]",
        r#"{"hello":"world"}"#,
        r#"{"domain":"x.example"}"#,
        "null",
    ] {
        assert_eq!(
            parse_instance(body.as_bytes()),
            Err(MastodonError::NotMastodon),
            "{body}"
        );
    }
}

#[test]
fn versions_parse() {
    assert_eq!(
        parse_version("4.3.0"),
        Some(Version {
            major: 4,
            minor: 3,
            patch: 0
        })
    );
    assert_eq!(
        parse_version("4.5.0-rc.1+glitch"),
        Some(Version {
            major: 4,
            minor: 5,
            patch: 0
        })
    );
    assert_eq!(
        parse_version("0.22.3+git-5a6c8e2"),
        Some(Version {
            major: 0,
            minor: 22,
            patch: 3
        })
    );
    assert_eq!(
        parse_version("3"),
        Some(Version {
            major: 3,
            minor: 0,
            patch: 0
        })
    );
    assert_eq!(parse_version("nightly"), None);
}

fn client(steps: Vec<Step>) -> Client<ScriptedTransport> {
    Client::new(ScriptedTransport::new(steps), "kokofeed-test/0")
}

#[tokio::test]
async fn fetches_v2_first() {
    let c = client(vec![Step::on(
        "GET https://mastodon.social/api/v2/instance",
        json_ok(MASTODON),
    )]);
    let origin = origin_from_input("mastodon.social").unwrap();
    let info = fetch_instance(&c, &origin).await.unwrap();
    assert_eq!(info.title, "Mastodon.social");
    assert_eq!(c.transport().remaining(), 0);
    assert_eq!(c.transport().requests()[0].limits.max_redirects, 0);
}

#[tokio::test]
async fn falls_back_to_v1_on_404() {
    let c = client(vec![
        Step::on(
            "GET https://old.example/api/v2/instance",
            status(404, &[], "Not found"),
        ),
        Step::on("GET https://old.example/api/v1/instance", json_ok(GTS_V1)),
    ]);
    let info = fetch_instance(&c, &origin_from_input("old.example").unwrap())
        .await
        .unwrap();
    assert_eq!(info.domain, "gts.superseriousbusiness.org");
    assert_eq!(
        info.software,
        Software::Other,
        "v1 names no software and has a 0.x version"
    );
}

#[tokio::test]
async fn reports_errors_in_plain_terms() {
    let origin = origin_from_input("x.example").unwrap();
    let both_404 = client(vec![
        Step::any(status(404, &[], "no")),
        Step::any(status(404, &[], "no")),
    ]);
    assert_eq!(
        fetch_instance(&both_404, &origin).await,
        Err(MastodonError::NotMastodon)
    );
    let denied = client(vec![Step::any(status(
        401,
        &[],
        r#"{"error":"This API requires an authenticated user"}"#,
    ))]);
    assert_eq!(
        fetch_instance(&denied, &origin).await,
        Err(MastodonError::Http {
            status: 401,
            message: "This API requires an authenticated user".into()
        })
    );
    let redirected = client(vec![Step::any(Err(NetError::Redirected))]);
    assert_eq!(
        fetch_instance(&redirected, &origin).await,
        Err(MastodonError::Net(NetError::Redirected))
    );
    let html = client(vec![Step::any(json_ok("<!doctype html>"))]);
    assert_eq!(
        fetch_instance(&html, &origin).await,
        Err(MastodonError::NotMastodon)
    );
}

mod oauth_tests {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use url::Url;

    use super::*;

    const REDIRECT: &str = "dev.pages.kokofeed:/oauth/mastodon";

    fn creds() -> AppCredentials {
        AppCredentials {
            client_id: "cid".to_owned(),
            client_secret: "csecret".to_owned(),
        }
    }

    fn pkce() -> Pkce {
        Pkce::from_random(&[7; 32])
    }

    fn body_of(c: &Client<ScriptedTransport>, i: usize) -> String {
        String::from_utf8(c.transport().requests()[i].body.clone()).unwrap()
    }

    #[test]
    fn pkce_matches_the_rfc_7636_vector() {
        let bytes = URL_SAFE_NO_PAD
            .decode("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
            .unwrap();
        let arr: [u8; 32] = bytes.try_into().unwrap();
        let p = Pkce::from_random(&arr);
        assert_eq!(p.verifier, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(p.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn authorize_url_carries_pkce_and_state() {
        let origin = origin_from_input("mastodon.social").unwrap();
        let u = authorize_url(&origin, &creds(), REDIRECT, "st", &pkce()).unwrap();
        let url = Url::parse(&u).unwrap();
        assert_eq!(url.path(), "/oauth/authorize");
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["scope"], "read write follow push");
        assert_eq!(q["state"], "st");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], pkce().challenge);
        assert_eq!(q["redirect_uri"], REDIRECT);
    }

    #[test]
    fn callback_checks_state_before_anything_else() {
        let ok = format!("{REDIRECT}?code=abc&state=st");
        assert_eq!(parse_callback(&ok, "st").unwrap(), "abc");
        assert_eq!(
            parse_callback(&ok, "other"),
            Err(MastodonError::StateMismatch)
        );
        let no_state = format!("{REDIRECT}?code=abc");
        assert_eq!(
            parse_callback(&no_state, "st"),
            Err(MastodonError::StateMismatch)
        );
        let denied = format!("{REDIRECT}?error=access_denied&state=st");
        assert_eq!(
            parse_callback(&denied, "st"),
            Err(MastodonError::Denied("access_denied".to_owned()))
        );
        let empty = format!("{REDIRECT}?state=st");
        assert!(matches!(
            parse_callback(&empty, "st"),
            Err(MastodonError::BadResponse(_))
        ));
        assert!(parse_callback("not a url", "st").is_err());
    }

    #[tokio::test]
    async fn registers_an_app_with_the_full_scope_set() {
        let c = client(vec![Step::on(
            "POST https://mastodon.social/api/v1/apps",
            json_ok(r#"{"id":"1","client_id":"cid","client_secret":"csecret","name":"Kokofeed"}"#),
        )]);
        let origin = origin_from_input("mastodon.social").unwrap();
        let got = register_app(
            &c,
            &origin,
            "Kokofeed",
            REDIRECT,
            "https://kokofeed.pages.dev",
        )
        .await
        .unwrap();
        assert_eq!(got, creds());
        let body = body_of(&c, 0);
        assert!(body.contains("scopes=read+write+follow+push"));
        assert!(body.contains("redirect_uris=dev.pages.kokofeed"));
    }

    #[tokio::test]
    async fn registration_rejects_empty_credentials_and_errors() {
        let origin = origin_from_input("example.social").unwrap();
        let c = client(vec![Step::any(json_ok(
            r#"{"client_id":"","client_secret":"x"}"#,
        ))]);
        assert!(matches!(
            register_app(&c, &origin, "K", REDIRECT, "https://x.example").await,
            Err(MastodonError::BadResponse(_))
        ));
        let c = client(vec![Step::any(status(
            422,
            &[],
            r#"{"error":"Validation failed"}"#,
        ))]);
        assert_eq!(
            register_app(&c, &origin, "K", REDIRECT, "https://x.example").await,
            Err(MastodonError::Http {
                status: 422,
                message: "Validation failed".to_owned()
            })
        );
    }

    #[tokio::test]
    async fn exchanges_the_code_with_the_verifier() {
        let c = client(vec![Step::on(
            "POST https://mastodon.social/oauth/token",
            json_ok(
                r#"{"access_token":"tok","token_type":"Bearer","scope":"read write follow push","created_at":1700000000}"#,
            ),
        )]);
        let origin = origin_from_input("mastodon.social").unwrap();
        let t = exchange_code(&c, &origin, &creds(), REDIRECT, "abc", &pkce())
            .await
            .unwrap();
        assert_eq!(t.access_token, "tok");
        assert_eq!(t.created_at, Some(1_700_000_000));
        let body = body_of(&c, 0);
        assert!(body.contains("grant_type=authorization_code"));
        assert!(body.contains(&format!("code_verifier={}", pkce().verifier)));
    }

    #[tokio::test]
    async fn a_failed_exchange_is_an_error_and_secrets_stay_out_of_debug() {
        let origin = origin_from_input("mastodon.social").unwrap();
        let c = client(vec![Step::any(status(
            400,
            &[],
            r#"{"error":"invalid_grant"}"#,
        ))]);
        assert!(
            exchange_code(&c, &origin, &creds(), REDIRECT, "bad", &pkce())
                .await
                .is_err()
        );
        let t = Token {
            access_token: "tok-secret".to_owned(),
            scope: "read".to_owned(),
            created_at: None,
        };
        assert!(!format!("{t:?}").contains("tok-secret"));
        assert!(!format!("{:?}", creds()).contains("csecret"));
    }

    #[tokio::test]
    async fn revokes_the_token() {
        let c = client(vec![Step::on(
            "POST https://mastodon.social/oauth/revoke",
            json_ok("{}"),
        )]);
        let origin = origin_from_input("mastodon.social").unwrap();
        let t = Token {
            access_token: "tok".to_owned(),
            scope: String::new(),
            created_at: None,
        };
        revoke(&c, &origin, &creds(), &t).await.unwrap();
        assert!(body_of(&c, 0).contains("token=tok"));
    }
}

mod html_tests {
    use kokofeed_model::{Block, Inline, RichText};

    use crate::html_to_rich_text;

    fn parse(html: &str) -> RichText {
        html_to_rich_text(html, &[])
    }

    fn only_paragraph(rt: &RichText) -> &Vec<Inline> {
        match rt.blocks.as_slice() {
            [Block::Paragraph { inlines }] => inlines,
            other => panic!("expected one paragraph, got {other:?}"),
        }
    }

    #[test]
    fn plain_paragraphs_and_breaks() {
        let rt = parse("<p>one<br>two</p><p>three</p>");
        assert_eq!(rt.to_plain(), "one\ntwo\n\nthree");
    }

    #[test]
    fn entities_decode_and_markup_is_not_text() {
        let rt = parse("<p>a &amp; b &lt;script&gt; &#65;&#x42; &bogus;</p>");
        assert_eq!(rt.to_plain(), "a & b <script> AB &bogus;");
    }

    #[test]
    fn mastodon_mention_and_hashtag() {
        let html = concat!(
            r#"<p><span class="h-card"><a href="https://example.social/@ana" class="u-url mention">@<span>ana</span></a></span> hi "#,
            r##"<a href="https://example.social/tags/rust" class="mention hashtag" rel="tag">#<span>rust</span></a></p>"##
        );
        let rt = parse(html);
        let inlines = only_paragraph(&rt);
        assert!(inlines.contains(&Inline::Mention {
            label: "@ana".to_owned(),
            target: "https://example.social/@ana".to_owned()
        }));
        assert!(inlines.contains(&Inline::Hashtag {
            tag: "rust".to_owned(),
            target: "https://example.social/tags/rust".to_owned()
        }));
    }

    #[test]
    fn long_links_show_the_short_form_the_server_chose() {
        let html = r#"<p><a href="https://example.com/a/very/long/path" rel="nofollow noopener"><span class="invisible">https://</span><span class="ellipsis">example.com/a/ver</span><span class="invisible">y/long/path</span></a></p>"#;
        let rt = parse(html);
        assert_eq!(
            only_paragraph(&rt),
            &vec![Inline::Link {
                text: "example.com/a/ver\u{2026}".to_owned(),
                url: "https://example.com/a/very/long/path".to_owned()
            }]
        );
    }

    #[test]
    fn unsafe_schemes_become_plain_text() {
        let rt = parse(
            r#"<p><a href="javascript:alert(1)">click</a> <a href="data:text/html,x">d</a></p>"#,
        );
        assert!(!format!("{rt:?}").contains("javascript"));
        assert!(only_paragraph(&rt)
            .iter()
            .all(|i| matches!(i, Inline::Text { .. })));
        assert_eq!(rt.to_plain(), "click d");
    }

    #[test]
    fn scripts_styles_images_and_handlers_are_dropped() {
        let rt = parse(
            r#"<p onclick="evil()">hi<script>alert(1)</script><style>p{}</style><img src="https://x.example/a.png" onerror="x"> there</p>"#,
        );
        assert_eq!(rt.to_plain(), "hi there");
    }

    #[test]
    fn styles_quotes_code_and_lists() {
        let rt = parse("<p><strong>bold</strong> <em>it</em> <code>c</code></p><blockquote><p>quoted</p></blockquote><pre><code>let a = 1;\nlet b = 2;</code></pre><ul><li>x</li><li>y<ul><li>z</li></ul></li></ul><ol><li>one</li></ol>");
        assert_eq!(rt.blocks.len(), 5);
        match &rt.blocks[0] {
            Block::Paragraph { inlines } => {
                assert!(matches!(&inlines[0], Inline::Text { style, .. } if style.bold));
                assert!(matches!(&inlines[2], Inline::Text { style, .. } if style.italic));
                assert!(matches!(&inlines[4], Inline::Text { style, .. } if style.code));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&rt.blocks[1], Block::Quote { blocks } if blocks.len() == 1));
        assert_eq!(
            rt.blocks[2],
            Block::Code {
                text: "let a = 1;\nlet b = 2;".to_owned()
            }
        );
        assert!(matches!(&rt.blocks[3], Block::List { ordered: false, items } if items.len() == 3));
        assert!(matches!(&rt.blocks[4], Block::List { ordered: true, items } if items.len() == 1));
    }

    #[test]
    fn custom_emoji_need_a_known_https_url() {
        let emojis = vec![
            (
                "blobcat".to_owned(),
                "https://cdn.example/blobcat.png".to_owned(),
            ),
            ("bad".to_owned(), "http://cdn.example/bad.png".to_owned()),
        ];
        let rt = html_to_rich_text("<p>hi :blobcat: and :bad: and :nope:</p>", &emojis);
        let inlines = only_paragraph(&rt);
        assert!(inlines.contains(&Inline::Emoji {
            shortcode: "blobcat".to_owned(),
            url: "https://cdn.example/blobcat.png".to_owned()
        }));
        assert_eq!(rt.to_plain(), "hi :blobcat: and :bad: and :nope:");
        assert_eq!(
            inlines
                .iter()
                .filter(|i| matches!(i, Inline::Emoji { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn deep_quotes_do_not_nest_forever() {
        let html = format!(
            "{}x{}",
            "<blockquote>".repeat(500),
            "</blockquote>".repeat(500)
        );
        let rt = parse(&html);
        let mut depth = 0;
        let mut blocks = &rt.blocks;
        while let Some(Block::Quote { blocks: inner }) = blocks.first() {
            depth += 1;
            blocks = inner;
        }
        assert!(depth <= 7, "depth {depth}");
        assert_eq!(rt.to_plain(), "x");
    }

    const SAMPLE: &str = r##"<p>Hello <span class="h-card"><a href="https://a.example/@b" class="u-url mention">@<span>b</span></a></span> &amp; co <a href="https://c.example/x?y=1&amp;z=2"><span class="invisible">https://</span><span class="ellipsis">c.example/x?y=1&amp;z=</span><span class="invisible">2</span></a> <a href="https://a.example/tags/t" class="mention hashtag">#<span>t</span></a></p><blockquote><p>q<br>r</p></blockquote><pre><code>a &lt; b</code></pre><ul><li>i</li></ul><!-- c -->"##;

    fn check_links(rt: &RichText) {
        fn inlines(list: &[Inline]) {
            for i in list {
                match i {
                    Inline::Link { url, .. } | Inline::Mention { target: url, .. } => {
                        assert!(url.starts_with("http://") || url.starts_with("https://"));
                    }
                    Inline::Emoji { url, .. } => assert!(url.starts_with("https://")),
                    _ => {}
                }
            }
        }
        fn blocks(list: &[Block]) {
            for b in list {
                match b {
                    Block::Paragraph { inlines: i } => inlines(i),
                    Block::Quote { blocks: inner } => blocks(inner),
                    Block::List { items, .. } => items.iter().for_each(|i| inlines(i)),
                    Block::Code { .. } => {}
                }
            }
        }
        blocks(&rt.blocks);
    }

    #[test]
    fn every_prefix_of_a_real_post_parses() {
        for end in 0..=SAMPLE.len() {
            if SAMPLE.is_char_boundary(end) {
                check_links(&parse(&SAMPLE[..end]));
            }
        }
        assert!(parse(SAMPLE).to_plain().contains("Hello @b & co"));
    }

    /// A seeded generator, so the same inputs run every time and a failure can be replayed.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn random_markup_never_panics_and_never_keeps_bad_links() {
        const PIECES: &[&str] = &[
            "<",
            ">",
            "</",
            "<p>",
            "</p>",
            "<a href=\"",
            "<a href='javascript:x'>",
            "</a>",
            "<span class=\"invisible\">",
            "</span>",
            "<span class=ellipsis>",
            "<blockquote>",
            "</blockquote>",
            "<pre>",
            "</pre>",
            "<ul>",
            "<li>",
            "</li>",
            "</ul>",
            "<ol>",
            "<script>",
            "</script>",
            "<style>",
            "<!--",
            "-->",
            "&",
            "&amp;",
            "&#x110000;",
            "&#0;",
            "&#99999999999;",
            "\"",
            "'",
            "=",
            "/",
            " ",
            "\n",
            "x",
            "é",
            "😀",
            ":a:",
            "https://e.example/",
            "<br/>",
            "<strong>",
            "</em>",
            "<code>",
            "class=\"mention hashtag\"",
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let emojis = vec![("a".to_owned(), "https://e.example/a.png".to_owned())];
        for _ in 0..4000 {
            let n = (rng.next() % 40) as usize;
            let mut s = String::new();
            for _ in 0..n {
                s.push_str(PIECES[(rng.next() % PIECES.len() as u64) as usize]);
            }
            check_links(&html_to_rich_text(&s, &emojis));
        }
    }

    #[test]
    fn huge_input_is_cut_and_finishes() {
        let rt = parse(&"<a ".repeat(300_000));
        assert!(rt.blocks.is_empty());
        let rt = parse(&"x".repeat(500_000));
        assert!(rt.to_plain().chars().count() <= 200_000);
    }
}

mod mapping_tests {
    use kokofeed_model::{Block, Inline, QuotedPost, Visibility};

    use crate::{next_cursor, parse_account, parse_status, parse_statuses};

    const REPLY: &str = include_str!("../tests/fixtures/status-reply.json");
    const QUOTE: &str = include_str!("../tests/fixtures/status-quote.json");
    const CARD: &str = include_str!("../tests/fixtures/status-card.json");
    const BOOST: &str = include_str!("../tests/fixtures/status-boost.json");

    #[test]
    fn a_recorded_reply_maps_with_a_full_handle() {
        let p = parse_status(REPLY.as_bytes(), "mastodon.social").unwrap();
        assert_eq!(p.author.handle, "Gargron@mastodon.social");
        assert_eq!(p.visibility, Visibility::Public);
        assert_eq!(p.id.0, "117707547882968751");
        let reply = p.reply.unwrap();
        assert_eq!(reply.parent.0, "117707547026457457");
        assert!(p.boosted_by.is_none());
        assert!(!p.text.blocks.is_empty());
    }

    #[test]
    fn a_recorded_boost_shows_the_original_with_the_booster() {
        let p = parse_status(BOOST.as_bytes(), "mastodon.social").unwrap();
        assert_eq!(p.boosted_by.unwrap().handle, "Gargron@mastodon.social");
        assert_ne!(p.author.remote_id.0, "1");
    }

    #[test]
    fn a_recorded_native_quote_is_available() {
        let p = parse_status(QUOTE.as_bytes(), "mastodon.social").unwrap();
        match p.quote.as_deref() {
            Some(QuotedPost::Available { post }) => {
                assert_eq!(post.id.0, "117424335791768954");
                assert_eq!(post.text.to_plain(), "There is no ethical use of \"AI\".");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_recorded_link_card_maps() {
        let p = parse_status(CARD.as_bytes(), "mastodon.social").unwrap();
        let card = p.card.unwrap();
        assert_eq!(card.url, "https://sightlessscribbles.com/");
        assert_eq!(card.title, "Sightless Scribbles");
    }

    #[test]
    fn quote_states_map_to_the_model() {
        let with_state = |state: &str| {
            let mut v: serde_json::Value = serde_json::from_str(QUOTE).unwrap();
            v["quote"]["state"] = state.into();
            parse_status(v.to_string().as_bytes(), "mastodon.social")
                .unwrap()
                .quote
                .map(|q| *q)
        };
        assert_eq!(with_state("deleted"), Some(QuotedPost::Deleted));
        assert_eq!(with_state("blocked_domain"), Some(QuotedPost::Blocked));
        assert_eq!(
            with_state("revoked"),
            Some(QuotedPost::Hidden {
                reason: "revoked".to_owned()
            })
        );
    }

    #[test]
    fn media_poll_and_warning_fields_map() {
        let json = r#"{
            "id":"9","created_at":"2026-12-01T10:00:00.000Z","visibility":"private",
            "sensitive":true,"spoiler_text":"food","content":"<p>:cat: yum</p>",
            "emojis":[{"shortcode":"cat","url":"https://cdn.example/cat.png"}],
            "favourited":true,"reblogged":false,"bookmarked":true,
            "media_attachments":[
              {"type":"image","url":"https://m.example/a.jpg","preview_url":"https://m.example/a_s.jpg","description":"a plate","meta":{"original":{"width":800,"height":600}}},
              {"type":"gifv","url":"https://m.example/b.mp4","meta":{"original":{"width":320,"height":240,"duration":2.5}}},
              {"type":"unknown","url":"https://m.example/c.bin"}],
            "poll":{"id":"p1","multiple":true,"votes_count":5,"voted":true,"own_votes":[1],"expires_at":"2026-12-02T10:00:00.000Z",
              "options":[{"title":"a","votes_count":2},{"title":"b","votes_count":null}]},
            "account":{"id":"7","username":"zed","acct":"zed@other.example","display_name":" ","bot":true,"note":"","followers_count":3}
        }"#;
        let p = parse_status(json.as_bytes(), "mastodon.social").unwrap();
        assert_eq!(p.visibility, Visibility::FollowersOnly);
        let cw = p.content_warning.unwrap();
        assert_eq!((cw.text.as_str(), cw.sensitive_media), ("food", true));
        assert_eq!(p.media.len(), 2);
        assert_eq!(p.media[0].alt.as_deref(), Some("a plate"));
        assert_eq!(p.media[1].duration_ms, Some(2500));
        let poll = p.poll.unwrap();
        assert_eq!(poll.options[1].votes, None);
        assert_eq!((poll.total_votes, poll.own_votes), (5, vec![1]));
        assert!(poll.expires_at.is_some());
        assert!(p.viewer.liked && p.viewer.bookmarked && !p.viewer.boosted);
        assert_eq!(p.author.handle, "zed@other.example");
        assert_eq!(p.author.display_name, None);
        assert!(p.author.is_bot);
        match &p.text.blocks[0] {
            Block::Paragraph { inlines } => {
                assert!(
                    matches!(&inlines[0], Inline::Emoji { shortcode, .. } if shortcode == "cat")
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_bad_entry_is_skipped_and_counted() {
        let list = format!(
            "[{REPLY}, {{\"id\":\"1\",\"created_at\":\"nope\",\"account\":{{\"id\":\"2\"}}}}, {{\"oops\":true}}]"
        );
        let parsed = parse_statuses(list.as_bytes(), "mastodon.social").unwrap();
        assert_eq!((parsed.posts.len(), parsed.skipped), (1, 2));
        assert!(parse_statuses(b"{}", "mastodon.social").is_err());
    }

    #[test]
    fn accounts_map_and_quote_nesting_is_capped() {
        let a = parse_account(
            br#"{"id":"5","username":"amy","acct":"amy","display_name":"Amy","note":"<p>hi</p>","avatar":"https://a.example/a.png","header":"","followers_count":10,"following_count":2,"statuses_count":7}"#,
            "example.social",
        )
        .unwrap();
        assert_eq!(a.handle, "amy@example.social");
        assert_eq!(a.banner_url, None);
        assert_eq!(a.bio.unwrap().to_plain(), "hi");
        assert_eq!(
            (a.followers, a.following, a.posts),
            (Some(10), Some(2), Some(7))
        );

        let mut json = r#"{"id":"1","created_at":"2026-12-01T10:00:00Z","content":"x","account":{"id":"1","acct":"a"}}"#.to_owned();
        for n in 2..9 {
            json = format!(
                r#"{{"id":"{n}","created_at":"2026-12-01T10:00:00Z","content":"x","account":{{"id":"1","acct":"a"}},"quote":{{"state":"accepted","quoted_status":{json}}}}}"#
            );
        }
        let p = parse_status(json.as_bytes(), "example.social").unwrap();
        let mut depth = 0;
        let mut cur = p.quote.as_deref().cloned();
        while let Some(QuotedPost::Available { post }) = cur {
            depth += 1;
            cur = post.quote.map(|q| *q);
        }
        assert_eq!(depth, 3);
        assert!(matches!(cur, Some(QuotedPost::Hidden { .. })));
    }

    #[test]
    fn next_cursor_reads_the_link_header() {
        let h = r#"<https://mastodon.social/api/v1/timelines/home?max_id=1234>; rel="next", <https://mastodon.social/api/v1/timelines/home?min_id=9999>; rel="prev""#;
        assert_eq!(next_cursor(Some(h)).as_deref(), Some("1234"));
        assert_eq!(
            next_cursor(Some(r#"<https://x.example/?min_id=1>; rel="prev""#)),
            None
        );
        assert_eq!(next_cursor(None), None);
        assert_eq!(next_cursor(Some("garbage")), None);
    }
}

mod api_tests {
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::{origin_from_input, Client};
    use kokofeed_model::{
        AccountId, FeedKind, NotificationKind, ProfileView, RemoteId, ThreadNode, Visibility,
    };

    use crate::{MastodonApi, MastodonError, NewPoll, NewPost};

    const REPLY: &str = include_str!("../tests/fixtures/status-reply.json");

    fn api(steps: Vec<Step>) -> MastodonApi<ScriptedTransport> {
        let client = Client::new(ScriptedTransport::new(steps), "kokofeed-test/0");
        MastodonApi::new(
            client,
            origin_from_input("mastodon.social").unwrap(),
            AccountId("acc1".to_owned()),
            "secret-token".to_owned(),
        )
        .unwrap()
    }

    fn list(items: &[&str]) -> String {
        format!("[{}]", items.join(","))
    }

    #[tokio::test]
    async fn home_timeline_sends_the_token_and_reads_the_cursor() {
        let link = r#"<https://mastodon.social/api/v1/timelines/home?max_id=777>; rel="next""#;
        let a = api(vec![Step::on(
            "GET https://mastodon.social/api/v1/timelines/home?limit=20&max_id=900",
            status(200, &[("Link", link)], &list(&[REPLY])),
        )]);
        let page = a.timeline(&FeedKind::Home, Some("900"), 20).await.unwrap();
        assert_eq!(page.posts.len(), 1);
        assert_eq!(page.next_cursor.as_deref(), Some("777"));
        let sent = &a.client().transport().requests()[0];
        assert!(sent
            .headers
            .contains(&("Authorization".to_owned(), "Bearer secret-token".to_owned())));
    }

    #[tokio::test]
    async fn timeline_kinds_use_the_right_endpoints() {
        let cases: Vec<(FeedKind, &str)> = vec![
            (
                FeedKind::Local,
                "GET https://mastodon.social/api/v1/timelines/public?limit=5&local=true",
            ),
            (
                FeedKind::Federated,
                "GET https://mastodon.social/api/v1/timelines/public?limit=5",
            ),
            (
                FeedKind::Bookmarks,
                "GET https://mastodon.social/api/v1/bookmarks?limit=5",
            ),
            (
                FeedKind::Hashtag {
                    tag: "a/b c".to_owned(),
                },
                "GET https://mastodon.social/api/v1/timelines/tag/a%2Fb%20c?limit=5",
            ),
            (
                FeedKind::Profile {
                    id: RemoteId("12".to_owned()),
                    view: ProfileView::Posts,
                },
                "GET https://mastodon.social/api/v1/accounts/12/statuses?limit=5&exclude_replies=true",
            ),
            (
                FeedKind::Profile {
                    id: RemoteId("12".to_owned()),
                    view: ProfileView::Replies,
                },
                "GET https://mastodon.social/api/v1/accounts/12/statuses?limit=5&exclude_replies=false&exclude_reblogs=true",
            ),
            (
                FeedKind::Profile {
                    id: RemoteId("12".to_owned()),
                    view: ProfileView::Media,
                },
                "GET https://mastodon.social/api/v1/accounts/12/statuses?limit=5&exclude_replies=true&only_media=true",
            ),
        ];
        for (kind, line) in cases {
            let a = api(vec![Step::on(line, json_ok("[]"))]);
            let page = a.timeline(&kind, None, 5).await.unwrap();
            assert!(page.posts.is_empty() && page.next_cursor.is_none());
        }
        let a = api(vec![]);
        let err = a
            .timeline(
                &FeedKind::CustomFeed {
                    uri: RemoteId("at://x".to_owned()),
                },
                None,
                5,
            )
            .await;
        assert!(matches!(err, Err(MastodonError::Unsupported(_))));
        assert!(a.client().transport().requests().is_empty());
    }

    #[tokio::test]
    async fn a_401_means_the_session_ended() {
        let a = api(vec![Step::any(status(
            401,
            &[],
            r#"{"error":"The access token was revoked"}"#,
        ))]);
        assert_eq!(
            a.verify_credentials().await,
            Err(MastodonError::SessionEnded)
        );
    }

    #[tokio::test]
    async fn like_boost_bookmark_and_delete_hit_the_right_paths() {
        let a = api(vec![
            Step::on(
                "POST https://mastodon.social/api/v1/statuses/5/favourite",
                json_ok(REPLY),
            ),
            Step::on(
                "POST https://mastodon.social/api/v1/statuses/5/unreblog",
                json_ok(REPLY),
            ),
            Step::on(
                "POST https://mastodon.social/api/v1/statuses/5/bookmark",
                json_ok(REPLY),
            ),
            Step::on(
                "DELETE https://mastodon.social/api/v1/statuses/5",
                json_ok("{}"),
            ),
        ]);
        let id = RemoteId("5".to_owned());
        a.set_liked(&id, true).await.unwrap();
        a.set_boosted(&id, false).await.unwrap();
        a.set_bookmarked(&id, true).await.unwrap();
        a.delete_status(&id).await.unwrap();
        assert_eq!(a.client().transport().remaining(), 0);
    }

    #[tokio::test]
    async fn publish_sends_json_with_an_idempotency_key() {
        let a = api(vec![Step::on(
            "POST https://mastodon.social/api/v1/statuses",
            json_ok(REPLY),
        )]);
        let post = NewPost {
            text: "hello".to_owned(),
            content_warning: Some("food".to_owned()),
            sensitive_media: true,
            visibility: Some(Visibility::FollowersOnly),
            language: Some("en".to_owned()),
            reply_to: Some(RemoteId("42".to_owned())),
            media_ids: vec!["m1".to_owned()],
            poll: Some(NewPoll {
                options: vec!["a".to_owned(), "b".to_owned()],
                expires_in_seconds: 3600,
                multiple: false,
            }),
        };
        a.publish(&post, "outbox-1").await.unwrap();
        let sent = &a.client().transport().requests()[0];
        assert!(sent
            .headers
            .contains(&("Idempotency-Key".to_owned(), "outbox-1".to_owned())));
        assert!(sent.retry_safe);
        let body: serde_json::Value = serde_json::from_slice(&sent.body).unwrap();
        assert_eq!(body["status"], "hello");
        assert_eq!(body["spoiler_text"], "food");
        assert_eq!(body["visibility"], "private");
        assert_eq!(body["in_reply_to_id"], "42");
        assert_eq!(body["poll"]["expires_in"], 3600);
        assert_eq!(body["media_ids"][0], "m1");
    }

    #[tokio::test]
    async fn a_plain_post_leaves_optional_fields_out() {
        let a = api(vec![Step::any(json_ok(REPLY))]);
        a.publish(
            &NewPost {
                text: "hi".to_owned(),
                ..NewPost::default()
            },
            "k",
        )
        .await
        .unwrap();
        let body: serde_json::Value =
            serde_json::from_slice(&a.client().transport().requests()[0].body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"status": "hi", "sensitive": false})
        );
    }

    #[tokio::test]
    async fn edit_uses_put_and_vote_posts_choices() {
        let a = api(vec![
            Step::on(
                "PUT https://mastodon.social/api/v1/statuses/9",
                json_ok(REPLY),
            ),
            Step::on(
                "POST https://mastodon.social/api/v1/polls/3/votes",
                json_ok("{}"),
            ),
        ]);
        a.edit(
            &RemoteId("9".to_owned()),
            &NewPost {
                text: "fixed".to_owned(),
                ..NewPost::default()
            },
        )
        .await
        .unwrap();
        a.vote(&RemoteId("3".to_owned()), &[0, 2]).await.unwrap();
        let sent = a.client().transport().requests();
        assert_eq!(sent[1].body, br#"{"choices":[0,2]}"#);
    }

    fn status_json(id: &str, parent: Option<&str>) -> String {
        let parent = parent.map_or("null".to_owned(), |p| format!("\"{p}\""));
        format!(
            r#"{{"id":"{id}","created_at":"2026-12-01T10:00:00Z","content":"<p>{id}</p>","in_reply_to_id":{parent},"account":{{"id":"1","acct":"a"}}}}"#
        )
    }

    #[tokio::test]
    async fn a_thread_becomes_a_tree() {
        let focus = status_json("10", Some("9"));
        let context = format!(
            r#"{{"ancestors":[{}],"descendants":[{},{},{},{}]}}"#,
            status_json("9", None),
            status_json("11", Some("10")),
            status_json("12", Some("11")),
            status_json("13", Some("10")),
            status_json("14", Some("missing"))
        );
        let a = api(vec![
            Step::on(
                "GET https://mastodon.social/api/v1/statuses/10",
                json_ok(&focus),
            ),
            Step::on(
                "GET https://mastodon.social/api/v1/statuses/10/context",
                json_ok(&context),
            ),
        ]);
        let t = a.thread(&RemoteId("10".to_owned())).await.unwrap();
        assert_eq!(t.ancestors.len(), 1);
        let ids: Vec<String> = t
            .replies
            .iter()
            .map(|r| match &r.node {
                ThreadNode::Post { post } => post.id.0.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(ids, ["11", "13", "14"]);
        assert_eq!(t.replies[0].replies.len(), 1);
    }

    #[tokio::test]
    async fn notifications_map_kinds_and_skip_unreadable_entries() {
        let body = format!(
            r#"[{{"id":"1","type":"favourite","created_at":"2026-12-01T10:00:00Z","account":{{"id":"2","acct":"b"}},"status":{}}},
               {{"id":"2","type":"follow","created_at":"2026-12-01T10:01:00Z","account":{{"id":"3","acct":"c@x.example"}}}},
               {{"id":"3","type":"brand_new","created_at":"2026-12-01T10:02:00Z"}},
               {{"id":"4","type":"mention","created_at":"bad"}},
               {{"type":"mention"}}]"#,
            status_json("5", None)
        );
        let link = r#"<https://mastodon.social/api/v1/notifications?max_id=1>; rel="next""#;
        let a = api(vec![Step::on(
            "GET https://mastodon.social/api/v1/notifications?limit=40",
            status(200, &[("Link", link)], &body),
        )]);
        let (items, next) = a.notifications(None, 99).await.unwrap();
        let kinds: Vec<_> = items.iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            [
                NotificationKind::Like,
                NotificationKind::Follow,
                NotificationKind::Other
            ]
        );
        assert!(items[0].post.is_some() && items[0].actor.is_some());
        assert_eq!(items[0].account.0, "acc1");
        assert_eq!(items[1].actor.as_ref().unwrap().handle, "c@x.example");
        assert_eq!(next.as_deref(), Some("1"));
    }
}

mod social_tests {
    use kokofeed_http::testing::{json_ok, ScriptedTransport, Step};
    use kokofeed_http::{origin_from_input, Client, NetError};
    use kokofeed_model::{AccountId, RemoteId};

    use crate::{MastodonApi, SearchKind};

    const REPLY: &str = include_str!("../tests/fixtures/status-reply.json");

    fn api(steps: Vec<Step>) -> MastodonApi<ScriptedTransport> {
        let client = Client::new(ScriptedTransport::new(steps), "kokofeed-test/0");
        MastodonApi::new(
            client,
            origin_from_input("example.social").unwrap(),
            AccountId("a".to_owned()),
            "t".to_owned(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn search_reads_people_posts_and_tags() {
        let body = format!(
            r#"{{"accounts":[{{"id":"1","acct":"amy"}},{{"nope":1}}],"statuses":[{REPLY}],"hashtags":[{{"name":"rust"}}]}}"#
        );
        let a = api(vec![Step::on(
            "GET https://example.social/api/v2/search?q=rust+lang&limit=10&resolve=true&offset=10",
            json_ok(&body),
        )]);
        let r = a
            .search("rust lang", SearchKind::All, true, 10, 10)
            .await
            .unwrap();
        assert_eq!(r.accounts.len(), 1);
        assert_eq!(r.accounts[0].handle, "amy@example.social");
        assert_eq!(r.posts.len(), 1);
        assert_eq!(r.hashtags, ["rust"]);
    }

    #[tokio::test]
    async fn search_can_be_limited_to_one_kind() {
        let a = api(vec![Step::on(
            "GET https://example.social/api/v2/search?q=x&limit=40&type=hashtags",
            json_ok("{}"),
        )]);
        let r = a
            .search("x", SearchKind::Hashtags, false, 200, 0)
            .await
            .unwrap();
        assert!(r.accounts.is_empty() && r.posts.is_empty() && r.hashtags.is_empty());
    }

    #[tokio::test]
    async fn relationships_and_actions_map_to_the_viewer() {
        let rel = r#"{"id":"7","following":true,"followed_by":true,"blocking":false,"blocked_by":false,"muting":true}"#;
        let a = api(vec![
            Step::on(
                "GET https://example.social/api/v1/accounts/relationships?id%5B%5D=7&id%5B%5D=8",
                json_ok(&format!("[{rel}]")),
            ),
            Step::on(
                "POST https://example.social/api/v1/accounts/7/unfollow",
                json_ok(rel),
            ),
            Step::on(
                "POST https://example.social/api/v1/accounts/7/block",
                json_ok(rel),
            ),
        ]);
        let ids = [RemoteId("7".to_owned()), RemoteId("8".to_owned())];
        let got = a.relationships(&ids).await.unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].1.following && got[0].1.muted && !got[0].1.blocked);
        a.set_following(&ids[0], false).await.unwrap();
        a.set_blocked(&ids[0], true).await.unwrap();
    }

    #[tokio::test]
    async fn a_follow_is_tried_again_when_the_connection_fails() {
        let rel = r#"{"id":"7","following":true}"#;
        let a = api(vec![
            Step::on(
                "POST https://example.social/api/v1/accounts/7/follow",
                Err(NetError::Unreachable("reset".into())),
            ),
            Step::on(
                "POST https://example.social/api/v1/accounts/7/follow",
                json_ok(rel),
            ),
        ]);
        let viewer = a
            .set_following(&RemoteId("7".to_owned()), true)
            .await
            .unwrap();
        assert!(viewer.following);
    }

    #[tokio::test]
    async fn a_follow_a_locked_account_has_not_accepted_reads_as_requested() {
        let rel = r#"{"id":"7","following":false,"requested":true}"#;
        let a = api(vec![Step::on(
            "POST https://example.social/api/v1/accounts/7/follow",
            json_ok(rel),
        )]);
        let viewer = a
            .set_following(&RemoteId("7".to_owned()), true)
            .await
            .unwrap();
        assert!(viewer.requested && !viewer.following);
    }

    #[tokio::test]
    async fn lookup_strips_the_leading_at() {
        let a = api(vec![Step::on(
            "GET https://example.social/api/v1/accounts/lookup?acct=amy%40other.example",
            json_ok(r#"{"id":"3","acct":"amy@other.example"}"#),
        )]);
        let p = a.lookup("@amy@other.example").await.unwrap();
        assert_eq!(p.handle, "amy@other.example");
    }

    #[tokio::test]
    async fn reports_and_lists_use_json_bodies() {
        let a = api(vec![
            Step::on("POST https://example.social/api/v1/reports", json_ok("{}")),
            Step::on(
                "GET https://example.social/api/v1/lists",
                json_ok(r#"[{"id":"1","title":"Friends"}]"#),
            ),
            Step::on(
                "POST https://example.social/api/v1/lists",
                json_ok(r#"{"id":"2","title":"News"}"#),
            ),
            Step::on(
                "DELETE https://example.social/api/v1/lists/2/accounts",
                json_ok("{}"),
            ),
            Step::on(
                "DELETE https://example.social/api/v1/lists/2",
                json_ok("{}"),
            ),
        ]);
        a.report(
            &RemoteId("9".to_owned()),
            &[RemoteId("55".to_owned())],
            "spam",
            true,
        )
        .await
        .unwrap();
        let sent = a.client().transport().requests();
        let body: serde_json::Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body["account_id"], "9");
        assert_eq!(body["status_ids"][0], "55");
        assert_eq!(body["forward"], true);
        assert_eq!(a.lists().await.unwrap()[0].title, "Friends");
        let list = a.create_list("News").await.unwrap();
        a.edit_list_members(&list.id, &[RemoteId("4".to_owned())], false)
            .await
            .unwrap();
        a.delete_list(&list.id).await.unwrap();
        assert_eq!(a.client().transport().remaining(), 0);
    }
}

mod compose_tests {
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::{origin_from_input, Client};
    use kokofeed_model::{AccountId, RemoteId, Timestamp};

    use crate::compose::{format_rfc3339, multipart};
    use crate::{MastodonApi, NewPost};

    fn api(steps: Vec<Step>) -> MastodonApi<ScriptedTransport> {
        let client = Client::new(ScriptedTransport::new(steps), "kokofeed-test/0");
        MastodonApi::new(
            client,
            origin_from_input("example.social").unwrap(),
            AccountId("a".to_owned()),
            "t".to_owned(),
        )
        .unwrap()
    }

    #[test]
    fn times_format_and_parse_back() {
        for ms in [0, 1_700_000_000_123, 951_782_400_000, 4_102_444_799_999, -1] {
            let text = format_rfc3339(Timestamp(ms));
            assert_eq!(
                Timestamp::parse_rfc3339(&text),
                Some(Timestamp(ms)),
                "{text}"
            );
        }
        assert_eq!(format_rfc3339(Timestamp(0)), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_rfc3339(Timestamp(951_782_400_000)),
            "2000-02-29T00:00:00.000Z"
        );
    }

    #[test]
    fn multipart_is_well_formed_and_avoids_a_clashing_boundary() {
        let (ct, body) = multipart(
            "a\"b\r\n.png",
            "image/png",
            b"DATA",
            &[("description", "alt")],
        );
        let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
        assert!(text.contains("name=\"description\"\r\n\r\nalt\r\n"));
        assert!(text.contains("filename=\"ab.png\""));
        assert!(text.contains("\r\n\r\nDATA\r\n"));

        let (_, first) = multipart("f", "x/y", b"", &[]);
        let first = String::from_utf8(first).unwrap();
        let marker = first.lines().next().unwrap().to_owned();
        let (ct2, _) = multipart("f", "x/y", marker.as_bytes(), &[]);
        assert!(!ct2.ends_with(&marker[2..]));
    }

    #[tokio::test]
    async fn upload_reports_ready_or_processing() {
        let a = api(vec![
            Step::on(
                "POST https://example.social/api/v2/media",
                status(202, &[], r#"{"id":"31","url":null}"#),
            ),
            Step::on(
                "GET https://example.social/api/v1/media/31",
                status(206, &[], r#"{"id":"31"}"#),
            ),
            Step::on(
                "GET https://example.social/api/v1/media/31",
                json_ok(r#"{"id":"31"}"#),
            ),
        ]);
        let up = a
            .upload_media("cat.png", "image/png", b"png", Some("a cat"))
            .await
            .unwrap();
        assert_eq!((up.id.0.as_str(), up.ready), ("31", false));
        assert!(!a.media_ready(&up.id).await.unwrap());
        assert!(a.media_ready(&up.id).await.unwrap());
        let sent = &a.client().transport().requests()[0];
        assert!(sent
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v.starts_with("multipart/form-data")));
        assert!(String::from_utf8_lossy(&sent.body).contains("a cat"));
    }

    #[tokio::test]
    async fn scheduled_posts_round_trip() {
        let scheduled =
            r#"{"id":"8","scheduled_at":"2026-12-05T09:00:00.000Z","params":{"text":"later"}}"#;
        let a = api(vec![
            Step::on(
                "POST https://example.social/api/v1/statuses",
                json_ok(scheduled),
            ),
            Step::on(
                "GET https://example.social/api/v1/scheduled_statuses",
                json_ok(&format!("[{scheduled}]")),
            ),
            Step::on(
                "DELETE https://example.social/api/v1/scheduled_statuses/8",
                json_ok("{}"),
            ),
        ]);
        let at = Timestamp::parse_rfc3339("2026-12-05T09:00:00Z").unwrap();
        let got = a
            .schedule(
                &NewPost {
                    text: "later".to_owned(),
                    ..NewPost::default()
                },
                at,
                "k1",
            )
            .await
            .unwrap();
        assert_eq!((got.at, got.text.as_str()), (at, "later"));
        let body: serde_json::Value =
            serde_json::from_slice(&a.client().transport().requests()[0].body).unwrap();
        assert_eq!(body["scheduled_at"], "2026-12-05T09:00:00.000Z");
        assert_eq!(a.scheduled_posts().await.unwrap().len(), 1);
        a.cancel_scheduled(&RemoteId("8".to_owned())).await.unwrap();
    }
}

mod push_tests {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes128Gcm, Nonce};
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use hkdf::Hkdf;
    use kokofeed_http::testing::{json_ok, ScriptedTransport, Step};
    use kokofeed_http::{origin_from_input, Client};
    use kokofeed_model::AccountId;
    use p256::ecdh::diffie_hellman;
    use p256::elliptic_curve::sec1::ToEncodedPoint;
    use p256::SecretKey;
    use sha2::Sha256;

    use crate::{parse_push_payload, MastodonApi, MastodonError, PushAlerts, PushKeys};

    fn b64(s: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(s).unwrap()
    }

    // RFC 8291, section 5 and appendix A.
    const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
    const UA_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    const AS_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    // The RFC prints the 86-byte header and the ciphertext separately, so decode them apart.
    const HEADER: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8";
    const CIPHERTEXT: &str =
        "8pfeW0KbunFT06SuDKoJH9Ql87S1QUrdirN6GcG7sFz1y1sqLgVi1VhjVkHsUoEsbI_0LpXMuGvnzQ";

    fn message() -> Vec<u8> {
        let mut m = b64(HEADER);
        m.extend(b64(CIPHERTEXT));
        m
    }

    fn rfc_keys() -> PushKeys {
        PushKeys::from_saved(&b64(UA_PRIVATE), &b64(AUTH)).unwrap()
    }

    #[test]
    fn decrypts_the_rfc_8291_example() {
        let keys = rfc_keys();
        assert_eq!(keys.public_key_b64(), UA_PUBLIC);
        assert_eq!(keys.auth_b64(), AUTH);
        let plain = keys.decrypt(&message()).unwrap();
        assert_eq!(plain, b"When I grow up, I want to be a watermelon");
    }

    #[test]
    fn tampering_and_wrong_keys_fail() {
        let keys = rfc_keys();
        let mut msg = message();
        let last = msg.len() - 1;
        msg[last] ^= 1;
        assert!(keys.decrypt(&msg).is_err());

        let other = PushKeys::from_random(&[9; 32], &[3; 16]).unwrap();
        assert!(other.decrypt(&message()).is_err());
        let wrong_auth = PushKeys::from_saved(&b64(UA_PRIVATE), &[0; 16]).unwrap();
        assert!(wrong_auth.decrypt(&message()).is_err());
    }

    #[test]
    fn malformed_input_is_rejected_without_panicking() {
        let keys = rfc_keys();
        let msg = message();
        for cut in 0..msg.len() {
            let _ = keys.decrypt(&msg[..cut]);
        }
        assert!(keys.decrypt(&[]).is_err());
        assert!(keys.decrypt(&vec![0; 70_000]).is_err());
        let mut small_rs = msg.clone();
        small_rs[16..20].copy_from_slice(&5u32.to_be_bytes());
        assert!(keys.decrypt(&small_rs).is_err());
        let mut bad_point = msg.clone();
        bad_point[22] ^= 0xff;
        assert!(keys.decrypt(&bad_point).is_err());
    }

    /// The sender side, only for these tests. It encrypts in several records so the
    /// per-record nonce and padding rules get exercised.
    fn encrypt(ua: &PushKeys, plain: &[u8], rs: usize, pad: usize) -> Vec<u8> {
        let as_secret = SecretKey::from_slice(&b64(AS_PRIVATE)).unwrap();
        let as_public = as_secret.public_key().to_encoded_point(false);
        let ua_public = b64(&ua.public_key_b64());
        let ua_key = p256::PublicKey::from_sec1_bytes(&ua_public).unwrap();
        let ecdh = diffie_hellman(as_secret.to_nonzero_scalar(), ua_key.as_affine());
        let mut key_info = b"WebPush: info\0".to_vec();
        key_info.extend_from_slice(&ua_public);
        key_info.extend_from_slice(as_public.as_bytes());
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&ua.auth_bytes()), ecdh.raw_secret_bytes())
            .expand(&key_info, &mut ikm)
            .unwrap();
        let salt = [5u8; 16];
        let prk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
        let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
            .unwrap();
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
            .unwrap();
        let cipher = Aes128Gcm::new(&cek.into());

        let mut out = salt.to_vec();
        out.extend_from_slice(&(rs as u32).to_be_bytes());
        out.push(65);
        out.extend_from_slice(as_public.as_bytes());
        let room = rs - 16 - 1;
        let chunks: Vec<&[u8]> = plain.chunks(room).collect();
        for (seq, chunk) in chunks.iter().enumerate() {
            let last = seq == chunks.len() - 1;
            let mut record = chunk.to_vec();
            record.push(if last { 2 } else { 1 });
            if last {
                record.extend(std::iter::repeat_n(0, pad));
            }
            let mut n = nonce;
            n[11] ^= seq as u8;
            out.extend(
                cipher
                    .encrypt(Nonce::from_slice(&n), record.as_slice())
                    .unwrap(),
            );
        }
        out
    }

    #[test]
    fn multi_record_messages_with_padding_round_trip() {
        let keys = PushKeys::from_random(&[11; 32], &[7; 16]).unwrap();
        let text: Vec<u8> = (0..200u8).collect();
        let msg = encrypt(&keys, &text, 64, 5);
        assert_eq!(keys.decrypt(&msg).unwrap(), text);
        // Dropping the final records leaves one that claims "more follows".
        let first_two = &msg[..86 + 64];
        assert!(keys.decrypt(first_two).is_err());
    }

    #[test]
    fn saved_keys_come_back_the_same_and_stay_out_of_debug() {
        let keys = PushKeys::from_random(&[11; 32], &[7; 16]).unwrap();
        let again = PushKeys::from_saved(&keys.private_bytes(), &keys.auth_bytes()).unwrap();
        assert_eq!(keys.public_key_b64(), again.public_key_b64());
        assert!(!format!("{keys:?}").contains(&keys.auth_b64()));
        assert!(PushKeys::from_random(&[0; 32], &[0; 16]).is_err());
        assert!(PushKeys::from_saved(&[1; 32], &[0; 3]).is_err());
    }

    #[test]
    fn payloads_parse_with_missing_fields() {
        let p = parse_push_payload(
            br#"{"access_token":"t","notification_id":123,"notification_type":"mention","title":"Amy mentioned you","body":"hi"}"#,
        )
        .unwrap();
        assert_eq!(p.notification_type, "mention");
        assert_eq!(p.icon, None);
        assert!(matches!(
            parse_push_payload(b"nope"),
            Err(MastodonError::BadPush(_))
        ));
    }

    #[tokio::test]
    async fn subscribe_sends_the_keys_and_alerts() {
        let client = Client::new(
            ScriptedTransport::new(vec![
                Step::on(
                    "POST https://example.social/api/v1/push/subscription",
                    json_ok("{}"),
                ),
                Step::on(
                    "DELETE https://example.social/api/v1/push/subscription",
                    json_ok("{}"),
                ),
            ]),
            "kokofeed-test/0",
        );
        let api = MastodonApi::new(
            client,
            origin_from_input("example.social").unwrap(),
            AccountId("a".to_owned()),
            "t".to_owned(),
        )
        .unwrap();
        let keys = rfc_keys();
        let alerts = PushAlerts {
            mention: true,
            follow: true,
            favourite: false,
            reblog: false,
            poll: true,
        };
        api.subscribe_push("https://push.example/abc", &keys, alerts)
            .await
            .unwrap();
        api.unsubscribe_push().await.unwrap();
        let sent = api.client().transport().requests();
        let body: serde_json::Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body["subscription"]["keys"]["p256dh"], UA_PUBLIC);
        assert_eq!(body["subscription"]["keys"]["auth"], AUTH);
        assert_eq!(body["data"]["alerts"]["favourite"], false);
        assert_eq!(body["data"]["alerts"]["poll"], true);
    }
}

mod stream_tests {
    use kokofeed_model::{AccountId, RemoteId};

    use crate::{parse_stream_event, stream_url, StreamEvent, StreamKind};

    const REPLY: &str = include_str!("../tests/fixtures/status-reply.json");

    fn acct() -> AccountId {
        AccountId("a".to_owned())
    }

    fn message(event: &str, payload: &str) -> String {
        serde_json::json!({"stream": ["user"], "event": event, "payload": payload}).to_string()
    }

    #[test]
    fn urls_keep_the_token_out_and_require_tls() {
        assert_eq!(
            stream_url("wss://streaming.example", &StreamKind::User).unwrap(),
            "wss://streaming.example/api/v1/streaming?stream=user"
        );
        assert_eq!(
            stream_url(
                "https://example.social/x?access_token=leak",
                &StreamKind::PublicLocal
            )
            .unwrap(),
            "wss://example.social/api/v1/streaming?stream=public%3Alocal"
        );
        assert_eq!(
            stream_url("wss://s.example", &StreamKind::Hashtag("a b".to_owned())).unwrap(),
            "wss://s.example/api/v1/streaming?stream=hashtag&tag=a+b"
        );
        assert_eq!(
            stream_url(
                "wss://s.example",
                &StreamKind::List(RemoteId("4".to_owned()))
            )
            .unwrap(),
            "wss://s.example/api/v1/streaming?stream=list&list=4"
        );
        assert!(stream_url("ws://plain.example", &StreamKind::User).is_err());
        assert!(stream_url("nonsense", &StreamKind::User).is_err());
    }

    #[test]
    fn events_map_to_the_model() {
        let new =
            parse_stream_event(&message("update", REPLY), "mastodon.social", &acct()).unwrap();
        assert!(matches!(new, StreamEvent::NewPost(p) if p.id.0 == "117707547882968751"));
        let edited =
            parse_stream_event(&message("status.update", REPLY), "mastodon.social", &acct())
                .unwrap();
        assert!(matches!(edited, StreamEvent::PostEdited(_)));
        assert_eq!(
            parse_stream_event(&message("delete", "99"), "x.example", &acct()).unwrap(),
            StreamEvent::PostDeleted(RemoteId("99".to_owned()))
        );
        assert_eq!(
            parse_stream_event(&message("filters_changed", ""), "x.example", &acct()).unwrap(),
            StreamEvent::FiltersChanged
        );
        assert_eq!(
            parse_stream_event(&message("announcement", "{}"), "x.example", &acct()).unwrap(),
            StreamEvent::Other("announcement".to_owned())
        );
        let note = r#"{"id":"5","type":"follow","created_at":"2026-12-01T10:00:00Z","account":{"id":"2","acct":"b"}}"#;
        let got = parse_stream_event(&message("notification", note), "x.example", &acct()).unwrap();
        assert!(matches!(got, StreamEvent::Notification(n) if n.id.0 == "5"));
    }

    #[test]
    fn bad_messages_are_errors_not_panics() {
        for m in [
            "not json",
            "{}",
            r#"{"event":"update","payload":"nope"}"#,
            r#"{"event":"notification","payload":"{}"}"#,
            r#"{"event":"delete"}"#,
        ] {
            let got = parse_stream_event(m, "x.example", &acct());
            // "delete" with no id is the one case that falls through to Other.
            assert!(
                got.is_err() || matches!(got, Ok(StreamEvent::Other(_))),
                "{m}"
            );
        }
    }
}

#[test]
fn pkce_rebuilds_from_a_saved_verifier() {
    let first = crate::Pkce::from_random(&[7; 32]);
    let again = crate::Pkce::from_verifier(first.verifier.clone());
    assert_eq!(first.challenge, again.challenge);
}

#[test]
fn a_refused_request_says_what_to_do_before_the_code() {
    for (status, opening) in [
        (401u16, "that server would not let this app in"),
        (403, "that server would not let this app in"),
        (404, "that server has nothing at that address"),
        (422, "that server would not accept this"),
        (429, "that server is asking this app to slow down"),
        (503, "that server is having trouble"),
        (418, "that server refused this request"),
    ] {
        let e = MastodonError::Http {
            status,
            message: "Invalid credentials".to_owned(),
        };
        let text = e.to_string();
        let head = text.split(": ").next().unwrap_or_default();
        assert!(head.starts_with(opening), "{status}: {text}");
        assert!(
            text.ends_with(&format!("{status} Invalid credentials")),
            "{status}: {text}"
        );
    }
}

mod who_liked_tests {
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::{origin_from_input, Client};
    use kokofeed_model::{AccountId, RemoteId};

    use crate::MastodonApi;

    fn api(steps: Vec<Step>) -> MastodonApi<ScriptedTransport> {
        let client = Client::new(ScriptedTransport::new(steps), "kokofeed-test/0");
        MastodonApi::new(
            client,
            origin_from_input("mastodon.social").unwrap(),
            AccountId("acc1".to_owned()),
            "secret-token".to_owned(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn who_liked_and_who_boosted_ask_about_that_post() {
        let body = r#"[{"id":"5","username":"amy","acct":"amy","display_name":"Amy","note":"","followers_count":10},
                   {"id":"6","username":"ana","acct":"ana@other.example","display_name":"","note":""}]"#;
        let cases = [
            (
                "GET https://mastodon.social/api/v1/statuses/77/favourited_by?limit=40",
                true,
            ),
            (
                "GET https://mastodon.social/api/v1/statuses/77/reblogged_by?limit=40",
                false,
            ),
        ];
        for (line, likes) in cases {
            let a = api(vec![Step::on(line, json_ok(body))]);
            let post = RemoteId("77".to_owned());
            let (people, cursor) = if likes {
                a.favourited_by(&post, None).await.unwrap()
            } else {
                a.reblogged_by(&post, None).await.unwrap()
            };
            assert!(cursor.is_none(), "no Link header means no next page");
            let names: Vec<String> = people.iter().map(|p| p.handle.clone()).collect();
            assert_eq!(
                names,
                vec![
                    "amy@mastodon.social".to_owned(),
                    "ana@other.example".to_owned()
                ],
                "the accounts came back as {names:?}"
            );
            assert_eq!(people[0].display_name.as_deref(), Some("Amy"));
            assert_eq!(
                people[1].display_name, None,
                "an empty display name is not a name"
            );
        }
    }

    #[tokio::test]
    async fn who_liked_carries_the_cursor_for_the_next_page() {
        let link = r#"<https://mastodon.social/api/v1/statuses/77/favourited_by?limit=40&max_id=900>; rel="next""#;
        let a = api(vec![Step::on(
            "GET https://mastodon.social/api/v1/statuses/77/favourited_by?limit=40",
            status(
                200,
                &[("content-type", "application/json"), ("link", link)],
                "[]",
            ),
        )]);
        let (people, cursor) = a
            .favourited_by(&RemoteId("77".to_owned()), None)
            .await
            .unwrap();
        assert!(people.is_empty());
        assert_eq!(cursor.as_deref(), Some("900"));
    }
}
