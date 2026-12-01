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
    assert!(!c.edit_posts && !c.scheduled_posts && !c.follow_hashtags && !c.federated_timeline);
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
            tag: "rust".to_owned()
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
