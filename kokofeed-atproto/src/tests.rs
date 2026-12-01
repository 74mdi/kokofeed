use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
use kokofeed_http::Client;

use super::*;

const PLC_DOC: &str = include_str!("../tests/fixtures/plc-bsky-app.json");
const RESOLVE: &str = include_str!("../tests/fixtures/resolve-bsky-app.json");
const PROTECTED: &str = include_str!("../tests/fixtures/pds-protected-resource.json");
const AS_META: &str = include_str!("../tests/fixtures/as-bsky-social.json");
const DID: &str = "did:plc:z72i7hdynmk6r22z27h6tvur";
const PDS: &str = "https://puffball.us-east.host.bsky.network";

fn client(steps: Vec<Step>) -> Client<ScriptedTransport> {
    Client::new(ScriptedTransport::new(steps), "kokofeed-test/0")
}

#[test]
fn handles_are_checked_strictly() {
    for ok in [
        "bsky.app",
        "alice.bsky.social",
        "a-b.c1.example.com",
        "xn--e1afmkfd.example",
    ] {
        assert!(is_valid_handle(ok), "{ok}");
    }
    for bad in [
        "",
        "bsky",
        ".app",
        "bsky.",
        "a..b",
        "-a.com",
        "a-.com",
        "a.b.1",
        "ünï.example",
        "has space.com",
        "under_score.com",
        &format!("{}.com", "a".repeat(64)),
        &format!("{}.com", "a.".repeat(130)),
    ] {
        assert!(!is_valid_handle(bad), "{bad}");
    }
}

#[test]
fn dids_are_checked() {
    assert!(is_valid_did(DID));
    assert!(is_valid_did("did:web:example.com"));
    for bad in [
        "did:plc:short",
        "did:plc:Z72I7HDYNMK6R22Z27H6TVUR",
        "did:plc:z72i7hdynmk6r22z27h6tvu1",
        "did:web:example.com:path",
        "did:key:abc",
        "",
    ] {
        assert!(!is_valid_did(bad), "{bad}");
    }
}

#[test]
fn typed_handles_are_normalized() {
    assert_eq!(
        normalize_handle("  @Alice.Bsky.Social ").unwrap(),
        "alice.bsky.social"
    );
    assert_eq!(normalize_handle("at://bsky.app").unwrap(), "bsky.app");
    assert_eq!(normalize_handle("nope"), Err(AtprotoError::InvalidHandle));
}

#[test]
fn reads_a_recorded_did_document() {
    let doc = parse_did_document(PLC_DOC.as_bytes(), DID).unwrap();
    assert_eq!(doc.handle.as_deref(), Some("bsky.app"));
    assert_eq!(doc.pds, PDS);
    assert!(matches!(
        parse_did_document(PLC_DOC.as_bytes(), "did:plc:aaaaaaaaaaaaaaaaaaaaaaaa"),
        Err(AtprotoError::IdentityMismatch(_))
    ));
}

#[test]
fn did_documents_without_a_safe_pds_are_refused() {
    let doc = |endpoint: &str| {
        format!(
            r##"{{"id":"{DID}","alsoKnownAs":[],"service":[{{"id":"#atproto_pds","type":"AtprotoPersonalDataServer","serviceEndpoint":"{endpoint}"}}]}}"##
        )
    };
    for bad in [
        "http://pds.example",
        "https://127.0.0.1",
        "https://pds.example/path",
        "https://localhost",
    ] {
        assert_eq!(
            parse_did_document(doc(bad).as_bytes(), DID),
            Err(AtprotoError::NoPds),
            "{bad}"
        );
    }
    let no_service = format!(r#"{{"id":"{DID}"}}"#);
    assert_eq!(
        parse_did_document(no_service.as_bytes(), DID),
        Err(AtprotoError::NoPds)
    );
    assert!(parse_did_document(doc("https://pds.example/").as_bytes(), DID).is_ok());
}

#[tokio::test]
async fn a_handle_resolves_through_its_own_domain_first() {
    let c = client(vec![Step::on(
        "GET https://bsky.app/.well-known/atproto-did",
        status(200, &[], &format!("{DID}\n")),
    )]);
    assert_eq!(resolve_handle(&c, "bsky.app").await.unwrap(), DID);
    assert_eq!(c.transport().remaining(), 0);
}

#[tokio::test]
async fn the_public_resolver_is_the_fallback() {
    let c = client(vec![
        Step::on("GET https://bsky.app/.well-known/atproto-did", status(404, &[], "nope")),
        Step::on(
            "GET https://public.api.bsky.app/xrpc/com.atproto.identity.resolveHandle?handle=bsky.app",
            json_ok(RESOLVE),
        ),
    ]);
    assert_eq!(resolve_handle(&c, "bsky.app").await.unwrap(), DID);
}

#[tokio::test]
async fn a_garbage_well_known_answer_falls_back_too() {
    let c = client(vec![
        Step::on(
            "GET https://bsky.app/.well-known/atproto-did",
            status(200, &[], "<html>welcome</html>"),
        ),
        Step::any(json_ok(RESOLVE)),
    ]);
    assert_eq!(resolve_handle(&c, "bsky.app").await.unwrap(), DID);
}

#[tokio::test]
async fn an_unknown_handle_is_not_found() {
    let c = client(vec![
        Step::any(status(404, &[], "no such host")),
        Step::any(status(
            400,
            &[],
            r#"{"error":"InvalidRequest","message":"Unable to resolve handle"}"#,
        )),
    ]);
    assert_eq!(
        resolve_handle(&c, "nobody.example.com").await,
        Err(AtprotoError::HandleNotFound)
    );
    assert_eq!(
        resolve_handle(&client(vec![]), "not a handle").await,
        Err(AtprotoError::InvalidHandle)
    );
}

#[tokio::test]
async fn full_identity_lookup_checks_the_handle_both_ways() {
    let c = client(vec![
        Step::any(status(200, &[], DID)),
        Step::on(
            &format!("GET https://plc.directory/{DID}"),
            json_ok(PLC_DOC),
        ),
    ]);
    let id = resolve_identity(&c, "@bsky.app").await.unwrap();
    assert_eq!(
        id,
        Identity {
            did: DID.to_owned(),
            handle: Some("bsky.app".to_owned()),
            pds: PDS.to_owned()
        }
    );

    // A handle that resolves to this DID, but whose document names another handle.
    let c = client(vec![
        Step::any(status(200, &[], DID)),
        Step::any(json_ok(PLC_DOC)),
    ]);
    assert!(matches!(
        resolve_identity(&c, "impostor.example.com").await,
        Err(AtprotoError::IdentityMismatch(_))
    ));
}

#[tokio::test]
async fn a_did_input_keeps_its_handle_only_when_it_resolves_back() {
    let c = client(vec![
        Step::on(
            &format!("GET https://plc.directory/{DID}"),
            json_ok(PLC_DOC),
        ),
        Step::any(status(200, &[], DID)),
    ]);
    assert_eq!(
        resolve_identity(&c, DID).await.unwrap().handle.as_deref(),
        Some("bsky.app")
    );

    let c = client(vec![
        Step::any(json_ok(PLC_DOC)),
        Step::any(status(200, &[], "did:plc:aaaaaaaaaaaaaaaaaaaaaaaa")),
    ]);
    assert_eq!(resolve_identity(&c, DID).await.unwrap().handle, None);
}

#[tokio::test]
async fn did_web_documents_come_from_the_domain() {
    let doc = r##"{"id":"did:web:pds.example.com","alsoKnownAs":["at://me.example.com"],"service":[{"id":"#atproto_pds","type":"AtprotoPersonalDataServer","serviceEndpoint":"https://pds.example.com"}]}"##;
    let c = client(vec![Step::on(
        "GET https://pds.example.com/.well-known/did.json",
        json_ok(doc),
    )]);
    let d = fetch_did_document(&c, "did:web:pds.example.com")
        .await
        .unwrap();
    assert_eq!(d.pds, "https://pds.example.com");
    assert_eq!(
        fetch_did_document(&client(vec![]), "did:key:x").await,
        Err(AtprotoError::InvalidDid)
    );
}

#[test]
fn the_recorded_bluesky_server_passes_the_profile_checks() {
    assert_eq!(
        parse_protected_resource(PROTECTED.as_bytes(), PDS).unwrap(),
        "https://bsky.social"
    );
    let s = parse_auth_server(AS_META.as_bytes(), "https://bsky.social").unwrap();
    assert_eq!(s.par_endpoint, "https://bsky.social/oauth/par");
    assert_eq!(s.token_endpoint, "https://bsky.social/oauth/token");
    assert_eq!(
        s.revocation_endpoint.as_deref(),
        Some("https://bsky.social/oauth/revoke")
    );
    assert!(s
        .scopes_supported
        .contains(&"transition:generic".to_owned()));
}

#[test]
fn servers_that_break_the_profile_are_refused() {
    let tweak = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut v: serde_json::Value = serde_json::from_str(AS_META).unwrap();
        f(&mut v);
        parse_auth_server(v.to_string().as_bytes(), "https://bsky.social")
    };
    assert!(tweak(&|_| {}).is_ok());
    assert!(tweak(&|v| v["issuer"] = "https://evil.example".into()).is_err());
    assert!(tweak(&|v| v["require_pushed_authorization_requests"] = false.into()).is_err());
    assert!(
        tweak(&|v| v["authorization_response_iss_parameter_supported"] = false.into()).is_err()
    );
    assert!(
        tweak(&|v| v["code_challenge_methods_supported"] = serde_json::json!(["plain"])).is_err()
    );
    assert!(
        tweak(&|v| v["dpop_signing_alg_values_supported"] = serde_json::json!(["RS256"])).is_err()
    );
    assert!(tweak(&|v| v["scopes_supported"] = serde_json::json!(["openid"])).is_err());
    assert!(tweak(
        &|v| v["token_endpoint_auth_methods_supported"] = serde_json::json!(["private_key_jwt"])
    )
    .is_err());
    assert!(tweak(&|v| v["token_endpoint"] = "http://bsky.social/oauth/token".into()).is_err());
    assert!(tweak(&|v| v["client_id_metadata_document_supported"] = false.into()).is_err());
    assert!(parse_auth_server(b"[]", "https://bsky.social").is_err());
}

#[test]
fn a_resource_document_must_name_one_server_and_be_about_this_pds() {
    let doc = |resource: &str, servers: &str| {
        format!(r#"{{"resource":"{resource}","authorization_servers":{servers}}}"#)
    };
    assert!(parse_protected_resource(doc(PDS, "[]").as_bytes(), PDS).is_err());
    assert!(parse_protected_resource(
        doc(PDS, r#"["https://a.example","https://b.example"]"#).as_bytes(),
        PDS
    )
    .is_err());
    assert!(parse_protected_resource(
        doc("https://other.example", r#"["https://a.example"]"#).as_bytes(),
        PDS
    )
    .is_err());
    assert!(parse_protected_resource(
        doc(&format!("{PDS}/"), r#"["https://a.example"]"#).as_bytes(),
        PDS
    )
    .is_ok());
}

#[tokio::test]
async fn discovery_fetches_both_documents() {
    let c = client(vec![
        Step::on(
            &format!("GET {PDS}/.well-known/oauth-protected-resource"),
            json_ok(PROTECTED),
        ),
        Step::on(
            "GET https://bsky.social/.well-known/oauth-authorization-server",
            json_ok(AS_META),
        ),
    ]);
    let s = discover_auth_server(&c, PDS).await.unwrap();
    assert_eq!(s.issuer, "https://bsky.social");
    assert!(c
        .transport()
        .requests()
        .iter()
        .all(|r| r.limits.max_redirects == 0));
}
