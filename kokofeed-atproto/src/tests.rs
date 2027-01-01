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
fn a_did_document_with_no_usable_pds_is_refused() {
    let doc = |endpoint: &str| {
        format!(
            r##"{{"id":"{DID}","alsoKnownAs":[],"service":[{{"id":"#atproto_pds","type":"AtprotoPersonalDataServer","serviceEndpoint":"{endpoint}"}}]}}"##
        )
    };
    // Decision 053: a private or loopback address is somewhere a person runs their own server, so
    // it is a PDS like any other. What is refused is an endpoint that is not https or that carries
    // a path.
    for accepted in [
        "https://127.0.0.1",
        "https://localhost",
        "https://192.168.1.20",
    ] {
        assert!(
            parse_did_document(doc(accepted).as_bytes(), DID).is_ok(),
            "{accepted}"
        );
    }
    for bad in ["http://pds.example", "https://pds.example/path"] {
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

mod dpop_tests {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::{Signature, VerifyingKey};
    use sha2::{Digest, Sha256};

    use crate::{new_jti, DpopKey, ProofParams};

    /// The example proof printed in RFC 9449, section 4.1 (figure 2).
    const RFC_PROOF: &str = "eyJ0eXAiOiJkcG9wK2p3dCIsImFsZyI6IkVTMjU2IiwiandrIjp7Imt0eSI6IkVDIiwieCI6Imw4dEZyaHgtMzR0VjNoUklDUkRZOXpDa0RscEJoRjQyVVFVZldWQVdCRnMiLCJ5IjoiOVZFNGpmX09rX282NHpiVFRsY3VOSmFqSG10NnY5VERWclUwQ2R2R1JEQSIsImNydiI6IlAtMjU2In19.eyJqdGkiOiItQndDM0VTYzZhY2MybFRjIiwiaHRtIjoiUE9TVCIsImh0dSI6Imh0dHBzOi8vc2VydmVyLmV4YW1wbGUuY29tL3Rva2VuIiwiaWF0IjoxNTYyMjYyNjE2fQ.2-GxA6T8lP4vfrg8v-FdWP0A0zdrj8igiMLvqRMUvwnQg4PtFLbdLXiOSsX0x7NVY-FNyJK70nfbV37xRZT3Lg";

    fn part(jwt: &str, i: usize) -> serde_json::Value {
        let raw = jwt.split('.').nth(i).unwrap();
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap()
    }

    /// What a server does: read the key from the header and check the signature.
    fn verify(jwt: &str) -> bool {
        let header = part(jwt, 0);
        let jwk = &header["jwk"];
        let x = URL_SAFE_NO_PAD.decode(jwk["x"].as_str().unwrap()).unwrap();
        let y = URL_SAFE_NO_PAD.decode(jwk["y"].as_str().unwrap()).unwrap();
        let mut sec1 = vec![4u8];
        sec1.extend(x);
        sec1.extend(y);
        let key = VerifyingKey::from_sec1_bytes(&sec1).unwrap();
        let (signed, sig) = jwt.rsplit_once('.').unwrap();
        let sig = Signature::from_slice(&URL_SAFE_NO_PAD.decode(sig).unwrap()).unwrap();
        key.verify(signed.as_bytes(), &sig).is_ok()
    }

    #[test]
    fn the_verifier_accepts_the_rfc_example() {
        assert!(verify(RFC_PROOF));
        let mut broken = RFC_PROOF.to_owned();
        let at = broken.len() - 10;
        let swap = if broken.as_bytes()[at] == b'A' {
            "B"
        } else {
            "A"
        };
        broken.replace_range(at..at + 1, swap);
        assert!(!verify(&broken));
        let claims = part(RFC_PROOF, 1);
        assert_eq!(claims["htm"], "POST");
        assert_eq!(claims["htu"], "https://server.example.com/token");
    }

    fn key() -> DpopKey {
        DpopKey::from_random(&[42; 32]).unwrap()
    }

    #[test]
    fn our_proofs_verify_and_carry_the_right_claims() {
        let jwt = key()
            .proof(&ProofParams {
                method: "POST",
                url: "https://bsky.social/oauth/par?x=1#frag",
                issued_at: 1_700_000_000,
                jti: "abc",
                nonce: Some("n-1"),
                access_token: None,
            })
            .unwrap();
        assert!(verify(&jwt));
        let header = part(&jwt, 0);
        assert_eq!(
            (header["typ"].as_str(), header["alg"].as_str()),
            (Some("dpop+jwt"), Some("ES256"))
        );
        assert_eq!(header["jwk"]["kty"], "EC");
        assert_eq!(header["jwk"]["crv"], "P-256");
        assert!(header["jwk"].get("d").is_none());
        let claims = part(&jwt, 1);
        assert_eq!(claims["htu"], "https://bsky.social/oauth/par");
        assert_eq!(claims["iat"], 1_700_000_000);
        assert_eq!(claims["nonce"], "n-1");
        assert!(claims.get("ath").is_none());
    }

    #[test]
    fn resource_proofs_bind_the_access_token() {
        let jwt = key()
            .proof(&ProofParams {
                method: "GET",
                url: "https://pds.example/xrpc/app.bsky.feed.getTimeline?limit=5",
                issued_at: 1,
                jti: "j",
                nonce: None,
                access_token: Some("token-value"),
            })
            .unwrap();
        let ath = part(&jwt, 1)["ath"].as_str().unwrap().to_owned();
        assert_eq!(ath, URL_SAFE_NO_PAD.encode(Sha256::digest(b"token-value")));
        assert!(part(&jwt, 1).get("nonce").is_none());
    }

    #[test]
    fn keys_round_trip_and_hide_in_debug() {
        let k = key();
        let again = DpopKey::from_saved(&k.private_bytes()).unwrap();
        assert_eq!(k.public_jwk(), again.public_jwk());
        assert!(!format!("{k:?}").contains("42"));
        assert!(DpopKey::from_random(&[0; 32]).is_err());
        assert!(DpopKey::from_saved(&[1; 5]).is_err());
        assert!(k
            .proof(&ProofParams {
                method: "GET",
                url: "not a url",
                issued_at: 0,
                jti: "j",
                nonce: None,
                access_token: None
            })
            .is_err());
    }

    #[test]
    fn jti_values_come_from_the_bytes_given() {
        assert_ne!(new_jti(&[1; 16]), new_jti(&[2; 16]));
        assert_eq!(new_jti(&[1; 16]).len(), 22);
    }
}

mod oauth_tests {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::Client;
    use url::Url;

    use crate::{
        begin_login, finish_login, refresh_session, revoke_session, AtprotoError, DpopKey,
        LoginRandom, OAuthClient, PendingLogin, Session,
    };

    const PLC_DOC: &str = include_str!("../tests/fixtures/plc-bsky-app.json");
    const PROTECTED: &str = include_str!("../tests/fixtures/pds-protected-resource.json");
    const AS_META: &str = include_str!("../tests/fixtures/as-bsky-social.json");
    const DID: &str = "did:plc:z72i7hdynmk6r22z27h6tvur";

    fn app() -> OAuthClient {
        OAuthClient {
            client_id: "https://kokofeed.pages.dev/oauth/client-metadata-web.json".to_owned(),
            redirect_uri: "https://kokofeed.pages.dev/oauth/callback".to_owned(),
        }
    }

    fn key() -> DpopKey {
        DpopKey::from_random(&[42; 32]).unwrap()
    }

    fn jtis() -> impl FnMut() -> String {
        let mut n = 0u32;
        move || {
            n += 1;
            format!("jti-{n}")
        }
    }

    fn client(steps: Vec<Step>) -> Client<ScriptedTransport> {
        Client::new(
            ScriptedTransport::new(steps).with_clock(1_700_000_000_000),
            "kokofeed-test/0",
        )
    }

    fn claims_of(c: &Client<ScriptedTransport>, i: usize) -> serde_json::Value {
        let req = &c.transport().requests()[i];
        let proof = &req.headers.iter().find(|(k, _)| k == "DPoP").unwrap().1;
        let raw = proof.split('.').nth(1).unwrap();
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap()
    }

    fn body_of(c: &Client<ScriptedTransport>, i: usize) -> String {
        String::from_utf8(c.transport().requests()[i].body.clone()).unwrap()
    }

    fn discovery_steps() -> Vec<Step> {
        vec![
            Step::on(
                "GET https://bsky.app/.well-known/atproto-did",
                status(200, &[], DID),
            ),
            Step::on(
                &format!("GET https://plc.directory/{DID}"),
                json_ok(PLC_DOC),
            ),
            Step::any(json_ok(PROTECTED)),
            Step::any(json_ok(AS_META)),
        ]
    }

    fn nonce_demand() -> Step {
        Step::any(status(
            400,
            &[("DPoP-Nonce", "server-nonce-1")],
            r#"{"error":"use_dpop_nonce","error_description":"Authorization server requires nonce in DPoP proof"}"#,
        ))
    }

    fn random() -> LoginRandom {
        LoginRandom {
            pkce_verifier: [7; 32],
            state: [9; 16],
        }
    }

    async fn login(c: &Client<ScriptedTransport>) -> (String, PendingLogin) {
        begin_login(c, &app(), "bsky.app", &key(), &random(), &mut jtis())
            .await
            .unwrap()
    }

    fn par_steps() -> Vec<Step> {
        let mut steps = discovery_steps();
        steps.push(nonce_demand());
        steps.push(Step::on(
            "POST https://bsky.social/oauth/par",
            status(
                201,
                &[("DPoP-Nonce", "server-nonce-2")],
                r#"{"request_uri":"urn:ietf:params:oauth:request_uri:req-abc","expires_in":299}"#,
            ),
        ));
        steps
    }

    #[tokio::test]
    async fn begin_login_pushes_the_request_and_retries_with_the_nonce() {
        let c = client(par_steps());
        let (url, pending) = login(&c).await;
        let parsed = Url::parse(&url).unwrap();
        assert_eq!(parsed.origin().ascii_serialization(), "https://bsky.social");
        assert_eq!(parsed.path(), "/oauth/authorize");
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            q["request_uri"],
            "urn:ietf:params:oauth:request_uri:req-abc"
        );
        assert_eq!(q["client_id"], app().client_id);
        assert_eq!(pending.did, DID);
        assert_eq!(pending.scope, "atproto transition:generic");
        assert_eq!(pending.auth_nonce.as_deref(), Some("server-nonce-2"));

        let sent = c.transport().requests();
        assert_eq!(sent.len(), 6);
        assert!(claims_of(&c, 4).get("nonce").is_none());
        assert_eq!(claims_of(&c, 5)["nonce"], "server-nonce-1");
        assert_ne!(claims_of(&c, 4)["jti"], claims_of(&c, 5)["jti"]);
        let body = body_of(&c, 5);
        assert!(body.contains("code_challenge_method=S256"));
        assert!(body.contains("login_hint=bsky.app"));
        assert!(body.contains("scope=atproto+transition%3Ageneric"));
        assert!(body.contains(&format!("state={}", pending.state)));
        // The verifier itself is never sent to the server at this step.
        assert!(!body.contains(&pending.verifier));
    }

    #[tokio::test]
    async fn a_server_that_keeps_demanding_nonces_is_given_up_on() {
        let mut steps = discovery_steps();
        steps.push(nonce_demand());
        steps.push(nonce_demand());
        let c = client(steps);
        let err = begin_login(&c, &app(), "bsky.app", &key(), &random(), &mut jtis()).await;
        assert!(matches!(err, Err(AtprotoError::Http { status: 400, .. })));
    }

    fn pending() -> PendingLogin {
        PendingLogin {
            did: DID.to_owned(),
            handle: Some("bsky.app".to_owned()),
            pds: "https://puffball.us-east.host.bsky.network".to_owned(),
            issuer: "https://bsky.social".to_owned(),
            token_endpoint: "https://bsky.social/oauth/token".to_owned(),
            revocation_endpoint: Some("https://bsky.social/oauth/revoke".to_owned()),
            state: "st".to_owned(),
            verifier: "verifier-value".to_owned(),
            scope: "atproto transition:generic".to_owned(),
            auth_nonce: Some("n0".to_owned()),
        }
    }

    fn token_json(sub: &str) -> String {
        format!(
            r#"{{"access_token":"at-1","token_type":"DPoP","refresh_token":"rt-1","expires_in":1800,"scope":"atproto transition:generic","sub":"{sub}"}}"#
        )
    }

    fn callback(extra: &str) -> String {
        format!("https://kokofeed.pages.dev/oauth/callback?state=st&iss=https%3A%2F%2Fbsky.social{extra}")
    }

    #[tokio::test]
    async fn finish_login_exchanges_the_code_and_checks_the_account() {
        let c = client(vec![Step::on(
            "POST https://bsky.social/oauth/token",
            status(200, &[("DPoP-Nonce", "n9")], &token_json(DID)),
        )]);
        let s = finish_login(
            &c,
            &app(),
            &pending(),
            &callback("&code=abc"),
            &key(),
            &mut jtis(),
        )
        .await
        .unwrap();
        assert_eq!(
            (s.access_token.as_str(), s.refresh_token.as_str()),
            ("at-1", "rt-1")
        );
        assert_eq!(s.expires_at_ms, 1_700_000_000_000 + 1_800_000);
        assert_eq!(s.auth_nonce.as_deref(), Some("n9"));
        let body = body_of(&c, 0);
        assert!(body.contains("code_verifier=verifier-value"));
        assert!(body.contains("grant_type=authorization_code"));
        assert_eq!(claims_of(&c, 0)["nonce"], "n0");
    }

    #[tokio::test]
    async fn a_token_for_another_account_is_refused() {
        let c = client(vec![Step::any(status(
            200,
            &[],
            &token_json("did:plc:aaaaaaaaaaaaaaaaaaaaaaaa"),
        ))]);
        let r = finish_login(
            &c,
            &app(),
            &pending(),
            &callback("&code=abc"),
            &key(),
            &mut jtis(),
        )
        .await;
        assert!(matches!(r, Err(AtprotoError::IdentityMismatch(_))));
    }

    #[tokio::test]
    async fn the_redirect_is_checked_before_any_request() {
        let c = client(vec![]);
        let run = |cb: String| {
            let c = &c;
            async move { finish_login(c, &app(), &pending(), &cb, &key(), &mut jtis()).await }
        };
        let bad_state = "https://kokofeed.pages.dev/oauth/callback?state=x&iss=https%3A%2F%2Fbsky.social&code=abc";
        assert_eq!(
            run(bad_state.to_owned()).await.unwrap_err(),
            AtprotoError::StateMismatch
        );
        let no_iss = "https://kokofeed.pages.dev/oauth/callback?state=st&code=abc";
        assert_eq!(
            run(no_iss.to_owned()).await.unwrap_err(),
            AtprotoError::IssuerMismatch
        );
        let other_iss = "https://kokofeed.pages.dev/oauth/callback?state=st&iss=https%3A%2F%2Fevil.example&code=abc";
        assert_eq!(
            run(other_iss.to_owned()).await.unwrap_err(),
            AtprotoError::IssuerMismatch
        );
        assert_eq!(
            run(callback("&error=access_denied")).await.unwrap_err(),
            AtprotoError::Denied("access_denied".to_owned())
        );
        assert!(matches!(
            run(callback("")).await,
            Err(AtprotoError::BadResponse(_))
        ));
        assert!(c.transport().requests().is_empty());
    }

    #[tokio::test]
    async fn unbound_or_scopeless_tokens_are_refused() {
        for body in [
            r#"{"access_token":"a","token_type":"Bearer","refresh_token":"r","scope":"atproto","sub":"x"}"#,
            r#"{"access_token":"a","token_type":"DPoP","refresh_token":"r","scope":"openid","sub":"x"}"#,
            r#"{"access_token":"a","token_type":"DPoP","scope":"atproto","sub":"x"}"#,
        ] {
            let c = client(vec![Step::any(status(200, &[], body))]);
            let r = finish_login(
                &c,
                &app(),
                &pending(),
                &callback("&code=c"),
                &key(),
                &mut jtis(),
            )
            .await;
            assert!(r.is_err(), "{body}");
        }
    }

    fn session() -> Session {
        Session {
            did: DID.to_owned(),
            handle: Some("bsky.app".to_owned()),
            pds: "https://puffball.us-east.host.bsky.network".to_owned(),
            issuer: "https://bsky.social".to_owned(),
            token_endpoint: "https://bsky.social/oauth/token".to_owned(),
            revocation_endpoint: Some("https://bsky.social/oauth/revoke".to_owned()),
            access_token: "at-0".to_owned(),
            refresh_token: "rt-0".to_owned(),
            expires_at_ms: 0,
            scope: "atproto transition:generic".to_owned(),
            auth_nonce: Some("n0".to_owned()),
            pds_nonce: Some("pds-n".to_owned()),
        }
    }

    #[tokio::test]
    async fn refresh_rotates_both_tokens_and_keeps_the_rest() {
        let c = client(vec![
            nonce_demand(),
            Step::any(status(200, &[("DPoP-Nonce", "n5")], &token_json(DID))),
        ]);
        let s = refresh_session(&c, &app(), &session(), &key(), &mut jtis())
            .await
            .unwrap();
        assert_eq!(
            (s.access_token.as_str(), s.refresh_token.as_str()),
            ("at-1", "rt-1")
        );
        assert_eq!(s.pds_nonce.as_deref(), Some("pds-n"));
        assert_eq!(s.auth_nonce.as_deref(), Some("n5"));
        assert!(body_of(&c, 1).contains("refresh_token=rt-0"));
        assert!(body_of(&c, 1).contains("grant_type=refresh_token"));
    }

    #[tokio::test]
    async fn a_rejected_refresh_token_ends_the_session() {
        let c = client(vec![Step::any(status(
            400,
            &[],
            r#"{"error":"invalid_grant","error_description":"Invalid refresh token"}"#,
        ))]);
        let r = refresh_session(&c, &app(), &session(), &key(), &mut jtis()).await;
        assert_eq!(r.unwrap_err(), AtprotoError::SessionEnded);
    }

    #[tokio::test]
    async fn revoke_sends_the_refresh_token_and_skips_servers_without_an_endpoint() {
        let c = client(vec![Step::on(
            "POST https://bsky.social/oauth/revoke",
            json_ok("{}"),
        )]);
        revoke_session(&c, &app(), &session(), &key(), &mut jtis())
            .await
            .unwrap();
        assert!(body_of(&c, 0).contains("token=rt-0"));
        let mut none = session();
        none.revocation_endpoint = None;
        let c = client(vec![]);
        revoke_session(&c, &app(), &none, &key(), &mut jtis())
            .await
            .unwrap();
        assert!(c.transport().requests().is_empty());
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let text = format!("{:?} {:?}", session(), pending());
        assert!(
            !text.contains("at-0") && !text.contains("rt-0") && !text.contains("verifier-value")
        );
    }
}

mod xrpc_tests {
    use std::sync::{Arc, Mutex};

    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::Client;
    use sha2::{Digest, Sha256};

    use crate::{AtprotoError, AuthedClient, DpopKey, OAuthClient, Session};

    const NOW: i64 = 1_700_000_000_000;
    const PDS: &str = "https://puffball.us-east.host.bsky.network";
    const GET_URL: &str =
        "GET https://puffball.us-east.host.bsky.network/xrpc/app.bsky.actor.getProfile?actor=bsky.app";

    fn session(expires_at_ms: i64) -> Session {
        Session {
            did: "did:plc:z72i7hdynmk6r22z27h6tvur".to_owned(),
            handle: Some("bsky.app".to_owned()),
            pds: PDS.to_owned(),
            issuer: "https://bsky.social".to_owned(),
            token_endpoint: "https://bsky.social/oauth/token".to_owned(),
            revocation_endpoint: None,
            access_token: "at-0".to_owned(),
            refresh_token: "rt-0".to_owned(),
            expires_at_ms,
            scope: "atproto transition:generic".to_owned(),
            auth_nonce: None,
            pds_nonce: None,
        }
    }

    fn rotated() -> &'static str {
        r#"{"access_token":"at-1","token_type":"DPoP","refresh_token":"rt-1","expires_in":1800,"scope":"atproto transition:generic","sub":"did:plc:z72i7hdynmk6r22z27h6tvur"}"#
    }

    type Saved = Arc<Mutex<Vec<String>>>;

    fn authed(steps: Vec<Step>, s: Session) -> (AuthedClient<ScriptedTransport>, Saved) {
        let saved: Saved = Arc::default();
        let sink = Arc::clone(&saved);
        let mut n = 0u32;
        let a = AuthedClient::new(
            Client::new(
                ScriptedTransport::new(steps).with_clock(NOW),
                "kokofeed-test/0",
            ),
            OAuthClient {
                client_id: "https://kokofeed.pages.dev/oauth/client-metadata-web.json".to_owned(),
                redirect_uri: "https://kokofeed.pages.dev/oauth/callback".to_owned(),
            },
            DpopKey::from_random(&[42; 32]).unwrap(),
            s,
            Box::new(move || {
                n += 1;
                format!("jti-{n}")
            }),
            Box::new(move |s: &Session| {
                if let Ok(mut v) = sink.lock() {
                    v.push(s.refresh_token.clone());
                }
                Ok(())
            }),
        );
        (a, saved)
    }

    fn claims(a: &AuthedClient<ScriptedTransport>, i: usize) -> serde_json::Value {
        let req = &a.http().transport().requests()[i];
        let proof = &req.headers.iter().find(|(k, _)| k == "DPoP").unwrap().1;
        serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(proof.split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap()
    }

    fn header(a: &AuthedClient<ScriptedTransport>, i: usize, name: &str) -> String {
        a.http().transport().requests()[i]
            .headers
            .iter()
            .find(|(k, _)| k == name)
            .unwrap()
            .1
            .clone()
    }

    #[tokio::test]
    async fn calls_carry_a_proof_bound_to_the_token() {
        let (a, _) = authed(
            vec![Step::on(GET_URL, json_ok(r#"{"handle":"bsky.app"}"#))],
            session(NOW + 900_000),
        );
        let v: serde_json::Value = a
            .query("app.bsky.actor.getProfile", &[("actor", "bsky.app")])
            .await
            .unwrap();
        assert_eq!(v["handle"], "bsky.app");
        assert_eq!(header(&a, 0, "Authorization"), "DPoP at-0");
        let c = claims(&a, 0);
        assert_eq!(c["htm"], "GET");
        assert_eq!(c["htu"], format!("{PDS}/xrpc/app.bsky.actor.getProfile"));
        assert_eq!(c["ath"], URL_SAFE_NO_PAD.encode(Sha256::digest(b"at-0")));
    }

    #[tokio::test]
    async fn a_server_nonce_is_used_once_and_remembered() {
        let (a, _) = authed(
            vec![
                Step::any(status(
                    401,
                    &[
                        ("DPoP-Nonce", "pn-1"),
                        ("WWW-Authenticate", "DPoP error=\"use_dpop_nonce\""),
                    ],
                    "{}",
                )),
                Step::any(json_ok("{}")),
                Step::any(json_ok("{}")),
            ],
            session(NOW + 900_000),
        );
        let _: serde_json::Value = a.query("app.bsky.actor.getProfile", &[]).await.unwrap();
        let _: serde_json::Value = a.query("app.bsky.actor.getProfile", &[]).await.unwrap();
        assert!(claims(&a, 0).get("nonce").is_none());
        assert_eq!(claims(&a, 1)["nonce"], "pn-1");
        assert_eq!(claims(&a, 2)["nonce"], "pn-1");
        assert_eq!(a.session().await.pds_nonce.as_deref(), Some("pn-1"));
    }

    #[tokio::test]
    async fn an_expiring_token_is_replaced_before_the_call_and_saved() {
        let (a, saved) = authed(
            vec![
                Step::on(
                    "POST https://bsky.social/oauth/token",
                    status(200, &[], rotated()),
                ),
                Step::on(GET_URL, json_ok("{}")),
            ],
            session(NOW + 10_000),
        );
        let _: serde_json::Value = a
            .query("app.bsky.actor.getProfile", &[("actor", "bsky.app")])
            .await
            .unwrap();
        assert_eq!(header(&a, 1, "Authorization"), "DPoP at-1");
        assert_eq!(*saved.lock().unwrap(), vec!["rt-1".to_owned()]);
    }

    #[tokio::test]
    async fn a_token_the_server_calls_expired_is_replaced_and_the_call_repeated() {
        let (a, _) = authed(
            vec![
                Step::on(
                    GET_URL,
                    status(
                        400,
                        &[],
                        r#"{"error":"ExpiredToken","message":"Token has expired"}"#,
                    ),
                ),
                Step::on(
                    "POST https://bsky.social/oauth/token",
                    status(200, &[], rotated()),
                ),
                Step::on(GET_URL, json_ok("{}")),
            ],
            session(NOW + 900_000),
        );
        let _: serde_json::Value = a
            .query("app.bsky.actor.getProfile", &[("actor", "bsky.app")])
            .await
            .unwrap();
        assert_eq!(header(&a, 2, "Authorization"), "DPoP at-1");
    }

    #[tokio::test]
    async fn calls_made_together_share_one_refresh() {
        let (a, saved) = authed(
            vec![
                Step::on(
                    "POST https://bsky.social/oauth/token",
                    status(200, &[], rotated()),
                ),
                Step::on(GET_URL, json_ok("{}")),
                Step::on(GET_URL, json_ok("{}")),
                Step::on(GET_URL, json_ok("{}")),
            ],
            session(NOW),
        );
        let call =
            || a.query::<serde_json::Value>("app.bsky.actor.getProfile", &[("actor", "bsky.app")]);
        let (x, y, z) = tokio::join!(call(), call(), call());
        assert!(x.is_ok() && y.is_ok() && z.is_ok());
        let tokens = a
            .http()
            .transport()
            .requests()
            .iter()
            .filter(|r| r.url.ends_with("/oauth/token"))
            .count();
        assert_eq!(tokens, 1);
        assert_eq!(saved.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_dead_refresh_token_surfaces_as_an_ended_session() {
        let (a, saved) = authed(
            vec![Step::any(status(400, &[], r#"{"error":"invalid_grant"}"#))],
            session(NOW),
        );
        let r = a
            .query::<serde_json::Value>("app.bsky.actor.getProfile", &[])
            .await;
        assert_eq!(r.unwrap_err(), AtprotoError::SessionEnded);
        assert!(saved.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn procedures_post_json_and_errors_keep_their_reason() {
        let (a, _) = authed(
            vec![
                Step::any(json_ok(
                    r#"{"uri":"at://x/app.bsky.feed.like/1","cid":"c"}"#,
                )),
                Step::any(status(
                    400,
                    &[],
                    r#"{"error":"InvalidRequest","message":"Bad record"}"#,
                )),
            ],
            session(NOW + 900_000),
        );
        let ok: serde_json::Value = a
            .procedure(
                "com.atproto.repo.createRecord",
                &serde_json::json!({"repo":"did:plc:x"}),
            )
            .await
            .unwrap();
        assert_eq!(ok["cid"], "c");
        let sent = &a.http().transport().requests()[0];
        assert_eq!(sent.body, br#"{"repo":"did:plc:x"}"#);
        assert_eq!(header(&a, 0, "Content-Type"), "application/json");
        assert_eq!(claims(&a, 0)["htm"], "POST");
        let err = a
            .procedure::<_, serde_json::Value>(
                "com.atproto.repo.createRecord",
                &serde_json::json!({}),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, AtprotoError::Http { status: 400, ref message, .. } if message == "Bad record")
        );
    }
}

mod mapping_tests {
    use kokofeed_model::{Block, Inline, MediaKind, QuotedPost, ThreadNode, Visibility};
    use serde_json::json;

    use crate::mapping::{map_feed, map_thread, rich_text, FeedResponse};

    const FEED: &str = include_str!("../tests/fixtures/feed-bsky-app.json");
    const THREAD: &str = include_str!("../tests/fixtures/thread.json");

    fn feed() -> kokofeed_model::FeedPage {
        let response: FeedResponse = serde_json::from_str(FEED).unwrap();
        map_feed(&response)
    }

    fn inlines(rt: &kokofeed_model::RichText) -> &Vec<Inline> {
        match rt.blocks.first() {
            Some(Block::Paragraph { inlines }) => inlines,
            other => panic!("expected a paragraph, got {other:?}"),
        }
    }

    #[test]
    fn a_recorded_feed_maps_every_post() {
        let page = feed();
        assert_eq!(page.posts.len(), 6);
        assert!(page.next_cursor.is_some());
        for post in &page.posts {
            assert!(post.author.remote_id.0.starts_with("did:plc:"));
            assert!(post.id.0.starts_with("at://did:plc:"));
            assert!(post.cid.is_some());
            assert_eq!(post.visibility, Visibility::Public);
            assert!(post
                .url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://bsky.app/profile/")));
        }
    }

    #[test]
    fn reposts_name_who_reposted() {
        let page = feed();
        let boosted: Vec<_> = page
            .posts
            .iter()
            .filter(|p| p.boosted_by.is_some())
            .collect();
        assert_eq!(boosted.len(), 3);
        assert!(boosted.iter().all(|p| p
            .boosted_by
            .as_ref()
            .is_some_and(|b| b.handle == "bsky.app")));
    }

    #[test]
    fn quotes_images_video_and_cards_come_through() {
        let page = feed();
        assert!(page
            .posts
            .iter()
            .any(|p| matches!(p.quote.as_deref(), Some(QuotedPost::Available { .. }))));
        let images = page
            .posts
            .iter()
            .find(|p| p.media.first().is_some_and(|m| m.kind == MediaKind::Image))
            .unwrap();
        assert!(images
            .media
            .iter()
            .all(|m| m.url.starts_with("https://") && m.preview_url.is_some()));
        let video = page
            .posts
            .iter()
            .find(|p| p.media.first().is_some_and(|m| m.kind == MediaKind::Video))
            .unwrap();
        assert!(video.media.first().unwrap().url.ends_with(".m3u8"));
        assert!(page.posts.iter().any(|p| p.card.is_some()));
    }

    #[test]
    fn replies_carry_both_root_and_parent() {
        let page = feed();
        let reply = page.posts.iter().find(|p| p.reply.is_some()).unwrap();
        let r = reply.reply.as_ref().unwrap();
        assert!(r.parent_cid.is_some() && r.root_cid.is_some());
        assert!(r.root.0.starts_with("at://"));
    }

    #[test]
    fn facets_use_byte_offsets_so_emoji_do_not_shift_links() {
        let text = "hi 🦋 see example.com #cool @you.test";
        let start = text.find("example.com").unwrap();
        let tag = text.find("#cool").unwrap();
        let men = text.find("@you.test").unwrap();
        let facets = json!([
            {"index":{"byteStart":start,"byteEnd":start + 11},"features":[{"$type":"app.bsky.richtext.facet#link","uri":"https://example.com/x"}]},
            {"index":{"byteStart":tag,"byteEnd":tag + 5},"features":[{"$type":"app.bsky.richtext.facet#tag","tag":"cool"}]},
            {"index":{"byteStart":men,"byteEnd":men + 9},"features":[{"$type":"app.bsky.richtext.facet#mention","did":"did:plc:abc"}]},
        ]);
        let rt = rich_text(text, Some(&facets));
        let parts = inlines(&rt);
        assert!(parts.contains(&Inline::Link {
            text: "example.com".to_owned(),
            url: "https://example.com/x".to_owned()
        }));
        assert!(parts.contains(&Inline::Hashtag {
            tag: "cool".to_owned(),
            target: "https://bsky.app/hashtag/cool".to_owned()
        }));
        assert!(parts.contains(&Inline::Mention {
            label: "@you.test".to_owned(),
            target: "did:plc:abc".to_owned()
        }));
        assert_eq!(rt.to_plain(), text);
    }

    #[test]
    fn broken_facets_are_ignored_and_the_text_survives() {
        let text = "héllo\nworld";
        let facets = json!([
            {"index":{"byteStart":2,"byteEnd":4},"features":[{"$type":"app.bsky.richtext.facet#tag","tag":"x"}]},
            {"index":{"byteStart":0,"byteEnd":900},"features":[{"$type":"app.bsky.richtext.facet#tag","tag":"x"}]},
            {"index":{"byteStart":5,"byteEnd":3},"features":[{"$type":"app.bsky.richtext.facet#tag","tag":"x"}]},
            {"index":{"byteStart":0,"byteEnd":3},"features":[{"$type":"app.bsky.richtext.facet#link","uri":"javascript:alert(1)"}]},
        ]);
        let rt = rich_text(text, Some(&facets));
        assert_eq!(rt.to_plain(), text);
        assert!(inlines(&rt)
            .iter()
            .all(|i| !matches!(i, Inline::Link { .. })));
        assert!(inlines(&rt).contains(&Inline::LineBreak));
    }

    #[test]
    fn a_recorded_thread_runs_root_to_replies() {
        let v: serde_json::Value = serde_json::from_str(THREAD).unwrap();
        let t = map_thread(&v["thread"]);
        assert_eq!(t.ancestors.len(), 2);
        assert!(matches!(t.focus, ThreadNode::Post { .. }));
        assert_eq!(t.replies.len(), 3);
        assert!(t
            .replies
            .iter()
            .all(|r| matches!(r.node, ThreadNode::Post { .. })));
        let (ThreadNode::Post { post: root }, ThreadNode::Post { post: parent }) =
            (&t.ancestors[0], &t.ancestors[1])
        else {
            panic!("ancestors should be posts");
        };
        assert!(root.created_at <= parent.created_at);
    }

    #[test]
    fn hidden_branches_stay_visible_as_markers() {
        let thread = json!({
            "$type": "app.bsky.feed.defs#threadViewPost",
            "post": {"uri":"at://did:plc:a/app.bsky.feed.post/1","cid":"c","author":{"did":"did:plc:a","handle":"a.test"},"record":{"text":"hi","createdAt":"2026-01-01T00:00:00Z"}},
            "parent": {"$type":"app.bsky.feed.defs#blockedPost","uri":"at://x"},
            "replies": [{"$type":"app.bsky.feed.defs#notFoundPost","uri":"at://y","notFound":true}]
        });
        let t = map_thread(&thread);
        assert_eq!(t.ancestors, vec![ThreadNode::Blocked]);
        assert_eq!(t.replies[0].node, ThreadNode::NotFound);
    }
}

mod api_tests {
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::Client;
    use kokofeed_model::{AccountId, NotificationKind};
    use serde_json::{json, Value};

    use crate::api::{rfc3339, split_at_uri};
    use crate::{AtprotoError, AuthedClient, BlueskyApi, DpopKey, OAuthClient, Session};

    const FEED: &str = include_str!("../tests/fixtures/feed-bsky-app.json");
    const DID: &str = "did:plc:me";
    const NOW: i64 = 1_764_600_612_345;

    fn authed(steps: Vec<Step>) -> AuthedClient<ScriptedTransport> {
        let mut n = 0u32;
        AuthedClient::new(
            Client::new(
                ScriptedTransport::new(steps).with_clock(NOW),
                "kokofeed-test/0",
            ),
            OAuthClient {
                client_id: "https://kokofeed.pages.dev/oauth/client-metadata-web.json".to_owned(),
                redirect_uri: "https://kokofeed.pages.dev/oauth/callback".to_owned(),
            },
            DpopKey::from_random(&[42; 32]).unwrap(),
            Session {
                did: DID.to_owned(),
                handle: Some("me.test".to_owned()),
                pds: "https://pds.example".to_owned(),
                issuer: "https://bsky.social".to_owned(),
                token_endpoint: "https://bsky.social/oauth/token".to_owned(),
                revocation_endpoint: None,
                access_token: "at".to_owned(),
                refresh_token: "rt".to_owned(),
                expires_at_ms: NOW + 900_000,
                scope: "atproto".to_owned(),
                auth_nonce: None,
                pds_nonce: None,
            },
            Box::new(move || {
                n += 1;
                format!("j{n}")
            }),
            Box::new(|_: &Session| Ok(())),
        )
    }

    fn api(c: &AuthedClient<ScriptedTransport>) -> BlueskyApi<'_, ScriptedTransport> {
        BlueskyApi::new(c, AccountId("acct-1".to_owned()))
    }

    fn sent(c: &AuthedClient<ScriptedTransport>, i: usize) -> (String, Value) {
        let r = &c.http().transport().requests()[i];
        (
            r.url.clone(),
            serde_json::from_slice(&r.body).unwrap_or(Value::Null),
        )
    }

    fn author(did: &str, handle: &str) -> Value {
        json!({"did": did, "handle": handle})
    }

    fn post_json(uri: &str, text: &str) -> Value {
        json!({"uri": uri, "cid": "bafy", "author": author("did:plc:a", "a.test"),
               "record": {"text": text, "createdAt": "2026-12-01T10:00:00.000Z"}})
    }

    #[tokio::test]
    async fn the_timeline_asks_for_a_page_and_maps_it() {
        let c = authed(vec![Step::any(json_ok(FEED))]);
        let page = api(&c).timeline(Some("cur-1")).await.unwrap();
        assert_eq!(page.posts.len(), 6);
        let (url, _) = sent(&c, 0);
        assert!(url.starts_with("https://pds.example/xrpc/app.bsky.feed.getTimeline?"));
        assert!(url.contains("cursor=cur-1") && url.contains("limit=50"));
    }

    #[tokio::test]
    async fn notifications_are_joined_with_the_posts_they_are_about() {
        let list = json!({"cursor": "n2", "notifications": [
            {"uri":"at://did:plc:b/app.bsky.feed.like/1","cid":"c","author":author("did:plc:b","b.test"),
             "reason":"like","reasonSubject":"at://did:plc:me/app.bsky.feed.post/mine","record":{},"isRead":false,"indexedAt":"2026-12-01T10:00:00.000Z"},
            {"uri":"at://did:plc:a/app.bsky.feed.post/reply","cid":"c","author":author("did:plc:a","a.test"),
             "reason":"reply","record":{},"isRead":true,"indexedAt":"2026-12-01T11:00:00.000Z"},
            {"uri":"at://did:plc:c/app.bsky.graph.follow/1","cid":"c","author":author("did:plc:c","c.test"),
             "reason":"follow","record":{},"isRead":false,"indexedAt":"2026-12-01T12:00:00.000Z"},
            {"uri":"at://x/y/z","cid":"c","author":author("did:plc:c","c.test"),
             "reason":"something-new","record":{},"isRead":false,"indexedAt":"not a time"}
        ]});
        let posts = json!({"posts": [
            post_json("at://did:plc:me/app.bsky.feed.post/mine", "my post"),
            post_json("at://did:plc:a/app.bsky.feed.post/reply", "a reply"),
        ]});
        let c = authed(vec![
            Step::any(json_ok(&list.to_string())),
            Step::any(json_ok(&posts.to_string())),
        ]);
        let (items, cursor) = api(&c).notifications(None).await.unwrap();
        assert_eq!(cursor.as_deref(), Some("n2"));
        assert_eq!(
            items.len(),
            3,
            "the item with an unreadable time is dropped"
        );
        assert_eq!(items[0].kind, NotificationKind::Like);
        assert_eq!(items[0].post.as_ref().unwrap().text.to_plain(), "my post");
        assert_eq!(items[1].kind, NotificationKind::Reply);
        assert!(items[1].read);
        assert_eq!(items[2].kind, NotificationKind::Follow);
        assert!(items[2].post.is_none());
        let (url, _) = sent(&c, 1);
        assert!(url.contains("getPosts") && url.matches("uris=").count() == 2);
    }

    #[tokio::test]
    async fn liking_writes_a_like_record_for_the_post() {
        let page_json = FEED;
        let c = authed(vec![
            Step::any(json_ok(page_json)),
            Step::any(json_ok(
                r#"{"uri":"at://did:plc:me/app.bsky.feed.like/3k","cid":"bafyl"}"#,
            )),
        ]);
        let page = api(&c).timeline(None).await.unwrap();
        let post = &page.posts[0];
        let rec = api(&c).like(post).await.unwrap();
        assert_eq!(rec.uri, "at://did:plc:me/app.bsky.feed.like/3k");
        let (url, body) = sent(&c, 1);
        assert!(url.ends_with("/xrpc/com.atproto.repo.createRecord"));
        assert_eq!(body["repo"], DID);
        assert_eq!(body["collection"], "app.bsky.feed.like");
        assert_eq!(body["record"]["subject"]["uri"], post.id.0);
        assert_eq!(body["record"]["subject"]["cid"], post.cid.clone().unwrap());
        assert_eq!(body["record"]["createdAt"], "2025-12-01T14:50:12.345Z");
    }

    #[tokio::test]
    async fn undoing_deletes_only_your_own_record() {
        let c = authed(vec![Step::any(json_ok("{}"))]);
        api(&c)
            .delete_record("at://did:plc:me/app.bsky.feed.like/3k")
            .await
            .unwrap();
        let (_, body) = sent(&c, 0);
        assert_eq!(
            body,
            json!({"repo": DID, "collection": "app.bsky.feed.like", "rkey": "3k"})
        );
        let refused = api(&c)
            .delete_record("at://did:plc:other/app.bsky.feed.like/3k")
            .await;
        assert!(matches!(refused, Err(AtprotoError::BadResponse(_))));
        assert_eq!(c.http().transport().requests().len(), 1);
    }

    #[tokio::test]
    async fn unfollow_looks_up_the_follow_record_first() {
        let profile = json!({"did":"did:plc:a","handle":"a.test","viewer":{"following":"at://did:plc:me/app.bsky.graph.follow/f1"}});
        let c = authed(vec![
            Step::any(json_ok(&profile.to_string())),
            Step::any(status(200, &[], "")),
        ]);
        api(&c).unfollow("did:plc:a").await.unwrap();
        let (_, body) = sent(&c, 1);
        assert_eq!(body["rkey"], "f1");
        assert_eq!(body["collection"], "app.bsky.graph.follow");
        let not_following = json!({"did":"did:plc:a","handle":"a.test"});
        let c = authed(vec![Step::any(json_ok(&not_following.to_string()))]);
        api(&c).unfollow("did:plc:a").await.unwrap();
        assert_eq!(c.http().transport().requests().len(), 1);
    }

    #[tokio::test]
    async fn muting_accepts_an_empty_answer() {
        let c = authed(vec![Step::any(status(200, &[], ""))]);
        api(&c).mute("did:plc:a").await.unwrap();
        let (url, body) = sent(&c, 0);
        assert!(url.ends_with("app.bsky.graph.muteActor"));
        assert_eq!(body, json!({"actor": "did:plc:a"}));
    }

    #[tokio::test]
    async fn a_failed_write_reports_why() {
        let c = authed(vec![Step::any(status(
            400,
            &[],
            r#"{"error":"InvalidRequest","message":"Could not find repo"}"#,
        ))]);
        let err = api(&c).mute("did:plc:a").await.unwrap_err();
        assert!(matches!(err, AtprotoError::Http { status: 400, .. }));
    }

    #[test]
    fn times_and_record_addresses_are_formatted_exactly() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(rfc3339(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(rfc3339(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(rfc3339(NOW), "2025-12-01T14:50:12.345Z");
        let parsed = kokofeed_model::Timestamp::parse_rfc3339(&rfc3339(NOW)).unwrap();
        assert_eq!(parsed.0, NOW);
        assert_eq!(split_at_uri("at://d/c/r"), Some(("d", "c", "r")));
        assert_eq!(split_at_uri("at://d/c"), None);
        assert_eq!(split_at_uri("at://d/c/r/x"), None);
        assert_eq!(split_at_uri("https://d/c/r"), None);
    }
}

mod compose_tests {
    use kokofeed_http::testing::{json_ok, status, ScriptedTransport, Step};
    use kokofeed_http::Client;
    use kokofeed_model::{AccountId, RemoteId, ReplyRef};
    use serde_json::{json, Value};

    use crate::compose::{find_spans, Span};
    use crate::{
        AtprotoError, AuthedClient, BlueskyApi, DpopKey, Draft, ImageUpload, OAuthClient,
        RecordRef, Session,
    };

    fn authed(steps: Vec<Step>) -> AuthedClient<ScriptedTransport> {
        let mut n = 0u32;
        AuthedClient::new(
            Client::new(
                ScriptedTransport::new(steps).with_clock(1_764_600_612_345),
                "kokofeed-test/0",
            ),
            OAuthClient {
                client_id: "https://kokofeed.pages.dev/oauth/client-metadata-web.json".to_owned(),
                redirect_uri: "https://kokofeed.pages.dev/oauth/callback".to_owned(),
            },
            DpopKey::from_random(&[42; 32]).unwrap(),
            Session {
                did: "did:plc:me".to_owned(),
                handle: Some("me.test".to_owned()),
                pds: "https://pds.example".to_owned(),
                issuer: "https://bsky.social".to_owned(),
                token_endpoint: "https://bsky.social/oauth/token".to_owned(),
                revocation_endpoint: None,
                access_token: "at".to_owned(),
                refresh_token: "rt".to_owned(),
                expires_at_ms: 1_764_600_612_345 + 900_000,
                scope: "atproto".to_owned(),
                auth_nonce: None,
                pds_nonce: None,
            },
            Box::new(move || {
                n += 1;
                format!("j{n}")
            }),
            Box::new(|_: &Session| Ok(())),
        )
    }

    fn spans(text: &str) -> Vec<(String, Span)> {
        find_spans(text)
            .into_iter()
            .map(|f| (text[f.start..f.end].to_owned(), f.span))
            .collect()
    }

    #[test]
    fn links_tags_and_mentions_are_found_by_byte_position() {
        let text = "🦋 look https://example.com/a?b=1, #rust_lang and @alice.test!";
        let got = spans(text);
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[0],
            (
                "https://example.com/a?b=1".to_owned(),
                Span::Link("https://example.com/a?b=1".to_owned())
            )
        );
        assert_eq!(
            got[1],
            ("#rust_lang".to_owned(), Span::Tag("rust_lang".to_owned()))
        );
        assert_eq!(
            got[2],
            (
                "@alice.test".to_owned(),
                Span::Mention("alice.test".to_owned())
            )
        );
    }

    #[test]
    fn near_misses_are_left_alone() {
        assert!(spans("mail me at a@example.com").is_empty());
        assert!(spans("issue #123 and #42").is_empty());
        assert!(spans("not a link: httpx://x.y and http://").is_empty());
        assert!(spans("@nodots and @bad_handle.test").is_empty());
        let wrapped = spans("(see https://en.wikipedia.org/wiki/Rust_(language)) ok");
        assert_eq!(wrapped.len(), 1);
        assert_eq!(
            wrapped[0].0,
            "https://en.wikipedia.org/wiki/Rust_(language)"
        );
        // A tag inside a link is part of the link.
        assert_eq!(spans("https://example.com/#top").len(), 1);
    }

    fn created() -> Step {
        Step::any(json_ok(
            r#"{"uri":"at://did:plc:me/app.bsky.feed.post/3kpost","cid":"bafypost"}"#,
        ))
    }

    fn record_of(c: &AuthedClient<ScriptedTransport>, i: usize) -> Value {
        let r = &c.http().transport().requests()[i];
        serde_json::from_slice::<Value>(&r.body).unwrap()
    }

    #[tokio::test]
    async fn a_plain_post_gets_its_facets_and_nothing_else() {
        let c = authed(vec![
            Step::on(
                "GET https://alice.test/.well-known/atproto-did",
                status(200, &[], "did:plc:abcdefghijklmnopqrstuvwx"),
            ),
            created(),
        ]);
        let draft = Draft {
            text: "hi @alice.test #rust https://example.com".to_owned(),
            languages: vec!["en".to_owned()],
            ..Draft::default()
        };
        let made = BlueskyApi::new(&c, AccountId("a".to_owned()))
            .create_post(&draft)
            .await
            .unwrap();
        assert_eq!(made.cid, "bafypost");
        let body = record_of(&c, 1);
        assert_eq!(body["repo"], "did:plc:me");
        assert_eq!(body["collection"], "app.bsky.feed.post");
        let rec = &body["record"];
        assert_eq!(rec["$type"], "app.bsky.feed.post");
        assert_eq!(rec["createdAt"], "2025-12-01T14:50:12.345Z");
        assert_eq!(rec["langs"], json!(["en"]));
        assert!(rec.get("embed").is_none() && rec.get("reply").is_none());
        let features: Vec<&str> = rec["facets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["features"][0]["$type"].as_str().unwrap())
            .collect();
        assert_eq!(
            features,
            [
                "app.bsky.richtext.facet#mention",
                "app.bsky.richtext.facet#tag",
                "app.bsky.richtext.facet#link"
            ]
        );
        assert_eq!(
            rec["facets"][0]["features"][0]["did"],
            "did:plc:abcdefghijklmnopqrstuvwx"
        );
        assert_eq!(
            rec["facets"][0]["index"],
            json!({"byteStart": 3, "byteEnd": 14})
        );
    }

    #[tokio::test]
    async fn an_unknown_handle_stays_plain_text() {
        let c = authed(vec![
            Step::any(status(404, &[], "")),
            Step::any(status(
                400,
                &[],
                r#"{"error":"InvalidRequest","message":"Unable to resolve handle"}"#,
            )),
            created(),
        ]);
        let draft = Draft {
            text: "hello @ghost.test".to_owned(),
            ..Draft::default()
        };
        BlueskyApi::new(&c, AccountId("a".to_owned()))
            .create_post(&draft)
            .await
            .unwrap();
        let rec = record_of(&c, c.http().transport().requests().len() - 1);
        assert!(rec["record"].get("facets").is_none());
    }

    #[tokio::test]
    async fn replies_quotes_and_images_travel_together() {
        let c = authed(vec![
            Step::any(json_ok(
                r#"{"blob":{"$type":"blob","ref":{"$link":"bafyimg"},"mimeType":"image/png","size":4}}"#,
            )),
            created(),
        ]);
        let draft = Draft {
            text: "look".to_owned(),
            reply: Some(ReplyRef {
                parent: RemoteId("at://did:plc:a/app.bsky.feed.post/p".to_owned()),
                parent_cid: Some("cp".to_owned()),
                root: RemoteId("at://did:plc:a/app.bsky.feed.post/r".to_owned()),
                root_cid: Some("cr".to_owned()),
            }),
            quote: Some(RecordRef {
                uri: "at://did:plc:b/app.bsky.feed.post/q".to_owned(),
                cid: "cq".to_owned(),
            }),
            images: vec![ImageUpload {
                bytes: vec![1, 2, 3, 4],
                mime: "image/png".to_owned(),
                alt: "a cat".to_owned(),
                width: Some(40),
                height: Some(30),
            }],
            languages: vec![],
        };
        BlueskyApi::new(&c, AccountId("a".to_owned()))
            .create_post(&draft)
            .await
            .unwrap();
        let upload = &c.http().transport().requests()[0];
        assert!(upload.url.ends_with("com.atproto.repo.uploadBlob"));
        assert_eq!(upload.body, vec![1, 2, 3, 4]);
        assert!(upload
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v == "image/png"));
        let rec = &record_of(&c, 1)["record"];
        assert_eq!(
            rec["reply"]["root"],
            json!({"uri":"at://did:plc:a/app.bsky.feed.post/r","cid":"cr"})
        );
        assert_eq!(rec["reply"]["parent"]["cid"], "cp");
        let embed = &rec["embed"];
        assert_eq!(embed["$type"], "app.bsky.embed.recordWithMedia");
        assert_eq!(embed["record"]["record"]["cid"], "cq");
        let image = &embed["media"]["images"][0];
        assert_eq!(image["alt"], "a cat");
        assert_eq!(image["image"]["ref"]["$link"], "bafyimg");
        assert_eq!(image["aspectRatio"], json!({"width":40,"height":30}));
    }

    #[tokio::test]
    async fn bad_drafts_never_reach_the_network() {
        let c = authed(vec![]);
        let api = BlueskyApi::new(&c, AccountId("a".to_owned()));
        let img = ImageUpload {
            bytes: vec![1],
            mime: "image/png".to_owned(),
            alt: String::new(),
            width: None,
            height: None,
        };
        let cases = [
            Draft::default(),
            Draft {
                text: "  ".to_owned(),
                ..Draft::default()
            },
            Draft {
                text: "x".to_owned(),
                images: vec![img.clone(); 5],
                ..Draft::default()
            },
            Draft {
                text: "x".to_owned(),
                images: vec![ImageUpload {
                    mime: "image/bmp".to_owned(),
                    ..img
                }],
                ..Draft::default()
            },
            Draft {
                text: "x".to_owned(),
                reply: Some(ReplyRef {
                    parent: RemoteId("p".to_owned()),
                    parent_cid: None,
                    root: RemoteId("r".to_owned()),
                    root_cid: Some("c".to_owned()),
                }),
                ..Draft::default()
            },
        ];
        for draft in &cases {
            assert!(
                matches!(
                    api.create_post(draft).await,
                    Err(AtprotoError::InvalidPost(_))
                ),
                "{draft:?}"
            );
        }
        assert!(c.http().transport().requests().is_empty());
    }
}

#[test]
fn a_likes_answer_names_the_people_who_liked() {
    let answer = serde_json::json!({
        "uri": "at://did:plc:abc/app.bsky.feed.post/1",
        "likes": [
            {
                "createdAt": "2027-01-01T00:00:00Z",
                "indexedAt": "2027-01-01T00:00:00Z",
                "actor": {"did": "did:plc:one", "handle": "ana.example", "displayName": "Ana"}
            },
            {
                "createdAt": "2027-01-01T00:00:01Z",
                "actor": {"did": "did:plc:two", "handle": "koko.example"}
            },
            {"createdAt": "2027-01-01T00:00:02Z"}
        ]
    });
    let people = crate::api::people_who_liked(&answer);
    let names: Vec<String> = people.iter().map(|p| p.handle.clone()).collect();
    assert_eq!(
        names,
        vec!["ana.example".to_owned(), "koko.example".to_owned()],
        "the people who liked came back as {names:?}"
    );
    assert_eq!(people[0].display_name.as_deref(), Some("Ana"));
    assert_eq!(
        people[1].display_name, None,
        "a like with no display name is not given one"
    );
}

#[test]
fn an_answer_with_no_likes_names_nobody() {
    assert!(crate::api::people_who_liked(&serde_json::json!({"uri": "at://x"})).is_empty());
    assert!(crate::api::people_who_liked(&serde_json::json!({"likes": []})).is_empty());
}
