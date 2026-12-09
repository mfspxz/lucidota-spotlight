//! End-to-end HTTP flow: DID signup → session → dispatch → accept →
//! live → text → close → export → payment, plus admin queues.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use spotlight_api::auth::{LocalSessionVerifier, SessionTokenIssuer};
use spotlight_api::config::Config;
use spotlight_api::dispatch::{DispatchConfig, DispatchEngine};
use spotlight_api::http::{build_router, AppState, AttestationSet};
use spotlight_api::identity::{Did, IdentityService};
use spotlight_api::payments::FakeGateway;
use spotlight_api::store::MemStore;

const SESSION_KEY: &str = "http-test-session-key";

fn test_app() -> axum::Router {
    let issuer = SessionTokenIssuer::new(SESSION_KEY.as_bytes().to_vec(), 3600);
    let identity = Arc::new(IdentityService::new(issuer));
    let engine = Arc::new(DispatchEngine::new(MemStore::new(), DispatchConfig::default()));
    let state = AppState {
        engine,
        identity,
        verifier: Arc::new(LocalSessionVerifier::new(SESSION_KEY.as_bytes().to_vec())),
        gateway: Arc::new(FakeGateway::default()),
        config: Config::default(),
        hub: Default::default(),
        attestations: Arc::new(AttestationSet::dev()),
    };
    build_router(state)
}

async fn call(app: &axum::Router, method: &str, uri: &str, token: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    let request = match body {
        Some(b) => builder
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
    (status, value)
}

/// Full DID signup for a fresh device key; returns (signing key, did, session token).
async fn signup(app: &axum::Router, seed: u8) -> (SigningKey, String, String) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let did = Did::from_key(&sk.verifying_key());
    let (status, v) = call(app, "POST", "/v1/identity/challenge", None, Some(json!({ "did": did.0 }))).await;
    assert_eq!(status, StatusCode::OK);
    let nonce = v["nonce"].as_str().unwrap().to_string();
    let signature = URL_SAFE_NO_PAD.encode(sk.sign(nonce.as_bytes()).to_bytes());
    let (status, _) = call(
        app,
        "POST",
        "/v1/identity/register",
        None,
        Some(json!({ "did": did.0, "nonce": nonce, "signature": signature })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    // second challenge → session token
    let (_, v) = call(app, "POST", "/v1/identity/challenge", None, Some(json!({ "did": did.0 }))).await;
    let nonce = v["nonce"].as_str().unwrap().to_string();
    let signature = URL_SAFE_NO_PAD.encode(sk.sign(nonce.as_bytes()).to_bytes());
    let (status, v) = call(app, "POST", "/v1/identity/session", None, Some(json!({ "nonce": nonce, "signature": signature }))).await;
    assert_eq!(status, StatusCode::OK);
    (sk, did.0.clone(), v["token"].as_str().unwrap().to_string())
}

fn admin_token() -> String {
    let issuer = SessionTokenIssuer::new(SESSION_KEY.as_bytes().to_vec(), 3600);
    issuer.issue("did:key:admin", vec!["admin".to_string()], chrono::Utc::now().timestamp())
}

#[tokio::test]
async fn full_crisis_flow_over_http() {
    let app = test_app();
    let (_rsk, _rdid, requester_token) = signup(&app, 201).await;
    let (_isk, _idid, intervenor_token) = signup(&app, 202).await;

    // unauthenticated session creation is refused
    let (status, _) = call(&app, "POST", "/v1/sessions", None, Some(json!({ "lat": 49.2827, "lon": -123.1207 }))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // intervenor registers a responder profile (pending vetting)
    let (status, v) = call(
        &app,
        "POST",
        "/v1/responders",
        Some(&intervenor_token),
        Some(json!({ "display_name": "Jo", "lat": 49.2830, "lon": -123.1210, "serves_community": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let responder_id = v["id"].as_str().unwrap().to_string();

    // admin vetting queue shows Jo; admin approves; Jo goes on duty
    let admin = admin_token();
    let (status, v) = call(&app, "GET", "/v1/admin/vetting", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (status, _) = call(&app, "POST", &format!("/v1/admin/vetting/{responder_id}"), Some(&admin), Some(json!({ "decision": "approved" }))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "POST", "/v1/responders/duty", Some(&intervenor_token), Some(json!({ "on_duty": true }))).await;
    assert_eq!(status, StatusCode::OK);

    // requester presses the button: Tier 1 offer to Jo
    let (status, v) = call(&app, "POST", "/v1/sessions", Some(&requester_token), Some(json!({ "lat": 49.2827, "lon": -123.1207 }))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(v["state"], "offered");
    assert_eq!(v["tier"], "community");
    let session_id = v["id"].as_str().unwrap().to_string();

    // payment during a live crisis: refused (hard rule)
    let (status, _) = call(&app, "POST", &format!("/v1/sessions/{session_id}/payment"), Some(&requester_token), Some(json!({ "amount_cents": 500 }))).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Jo accepts, goes live
    let (status, v) = call(&app, "POST", &format!("/v1/sessions/{session_id}/accept"), Some(&intervenor_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["state"], "accepted");
    let (status, v) = call(&app, "POST", &format!("/v1/sessions/{session_id}/live"), Some(&intervenor_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["state"], "live");

    // can't-talk text channel
    let (status, v) = call(&app, "POST", &format!("/v1/sessions/{session_id}/messages"), Some(&requester_token), Some(json!({ "text": "cant talk. he is outside the door" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["kind"], "text_message");

    // close, then export the witness record
    let (status, v) = call(&app, "POST", &format!("/v1/sessions/{session_id}/close"), Some(&requester_token), Some(json!({ "reason": "he left" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["state"], "closed");
    let (status, v) = call(&app, "GET", &format!("/v1/sessions/{session_id}/export"), Some(&requester_token), None).await;
    assert_eq!(status, StatusCode::OK);
    let kinds: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"session_requested"));
    assert!(kinds.contains(&"text_message"));
    assert!(kinds.contains(&"closed"));

    // pay-what-you-could AFTER close: allowed
    let (status, v) = call(&app, "POST", &format!("/v1/sessions/{session_id}/payment"), Some(&requester_token), Some(json!({ "amount_cents": 700 }))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(v["amount_cents"], 700);

    // Cried Wolf review: open + resolve with a cooling-off outcome
    let (status, v) = call(&app, "POST", "/v1/admin/reviews", Some(&admin), Some(json!({ "session_id": session_id, "flags": ["frequency"] }))).await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = v["id"].as_str().unwrap().to_string();
    let (status, v) = call(&app, "POST", &format!("/v1/admin/reviews/{case_id}/resolve"), Some(&admin), Some(json!({ "outcome": { "kind": "cooling_off", "hours": 24 } }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["status"], "resolved");
}

#[tokio::test]
async fn health_endpoints() {
    let app = test_app();
    let (status, v) = call(&app, "GET", "/healthz", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    let (status, _) = call(&app, "GET", "/readyz", None, None).await;
    assert_eq!(status, StatusCode::OK);
}
