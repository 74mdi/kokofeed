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
