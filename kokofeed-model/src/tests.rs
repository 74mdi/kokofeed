use super::*;

#[test]
fn constants_match_brand_file() {
    let raw = include_str!("../../brand.json");
    let name_ok = raw.contains(&format!("\"name\": \"{APP_NAME}\""));
    let slug_ok = raw.contains(&format!("\"slug\": \"{APP_SLUG}\""));
    assert!(name_ok && slug_ok, "brand.json and the constants disagree");
}

#[test]
fn bluesky_and_mastodon_limits_differ_on_purpose() {
    let (b, m) = (Capabilities::bluesky(), Capabilities::mastodon_default());
    assert_eq!((b.max_chars, m.max_chars), (300, 500));
    assert!(b.threadgate && !m.threadgate);
    assert!(m.content_warnings && !b.content_warnings);
    assert!(b.quotes && !m.quotes);
}

#[test]
fn plain_text_round_trips_through_rich_text() {
    let text = "hello\nworld\n\nsecond paragraph";
    assert_eq!(RichText::from_plain(text).to_plain(), text);
    assert!(RichText::from_plain("").blocks.is_empty());
}

#[test]
fn rich_text_plain_form_keeps_tags_and_emoji() {
    let rt = RichText {
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Hashtag { tag: "rust".into() },
                Inline::plain(" "),
                Inline::Emoji {
                    shortcode: "blob".into(),
                    url: "https://x.example/b.png".into(),
                },
                Inline::plain(" "),
                Inline::Mention {
                    label: "@a@b.example".into(),
                    target: "https://b.example/@a".into(),
                },
            ],
        }],
    };
    assert_eq!(rt.to_plain(), "#rust :blob: @a@b.example");
}

#[test]
fn link_domain_shows_the_real_host() {
    let cases = [
        ("https://Example.com/path?q=1", Some("example.com")),
        ("http://example.com:8080/", Some("example.com")),
        ("https://good.com@evil.example/x", Some("evil.example")),
        ("https://good.com\\@evil.example/x", Some("good.com")),
        ("https://[::1]:3000/a", Some("::1")),
        ("https://example.com#frag", Some("example.com")),
        ("javascript:alert(1)", None),
        ("https:///nohost", None),
        ("ftp://example.com", None),
        ("", None),
    ];
    for (url, want) in cases {
        assert_eq!(link_domain(url).as_deref(), want, "{url}");
    }
}

#[test]
fn unknown_notification_kind_is_representable() {
    let json = serde_json::to_string(&NotificationKind::Other).unwrap();
    assert_eq!(json, "\"other\"");
}

#[test]
fn feed_kind_serialises_with_a_tag() {
    let k = FeedKind::Hashtag { tag: "rust".into() };
    assert_eq!(
        serde_json::to_string(&k).unwrap(),
        r##"{"kind":"hashtag","tag":"rust"}"##
    );
    let back: FeedKind = serde_json::from_str(r##"{"kind":"hashtag","tag":"rust"}"##).unwrap();
    assert_eq!(back, k);
}

#[test]
fn thread_keeps_hidden_branches() {
    let t = ThreadReply {
        node: ThreadNode::Blocked,
        replies: vec![ThreadReply {
            node: ThreadNode::Deleted,
            replies: vec![],
        }],
    };
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<ThreadReply>(&json).unwrap(), t);
}
