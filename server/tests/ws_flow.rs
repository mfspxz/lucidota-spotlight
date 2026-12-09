//! WebSocket contract against a live server: connection event with the
//! Cloud Run age cap, can't-talk text fan-out into the witness log, and
//! resume replay (entries after last_seq).

use std::sync::Arc;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use spotlight_api::auth::{LocalSessionVerifier, SessionTokenIssuer};
use spotlight_api::config::Config;
use spotlight_api::dispatch::{DispatchConfig, DispatchEngine};
use spotlight_api::domain::{Responder, VettingStatus};
use spotlight_api::geo::GeoPoint;
use spotlight_api::http::{build_router, AppState, AttestationSet};
use spotlight_api::identity::{Did, IdentityService};
use spotlight_api::payments::FakeGateway;
use spotlight_api::store::{MemStore, ResponderStore};

const KEY: &str = "ws-test-session-key";

#[tokio::test]
async fn websocket_text_channel_and_resume_replay() {
    // ---- build shared state, serve on an ephemeral port ----
    let issuer = SessionTokenIssuer::new(KEY.as_bytes().to_vec(), 3600);
    let identity = Arc::new(IdentityService::new(issuer));
    let engine = Arc::new(DispatchEngine::new(MemStore::new(), DispatchConfig::default()));
    let state = AppState {
        engine: engine.clone(),
        identity: identity.clone(),
        verifier: Arc::new(LocalSessionVerifier::new(KEY.as_bytes().to_vec())),
        gateway: Arc::new(FakeGateway::default()),
        config: Config::default(),
        hub: Default::default(),
        attestations: Arc::new(AttestationSet::dev()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, build_router(state)).await.unwrap();
    });

    // ---- device-tier signup for the requester, straight at the service ----
    let sk = SigningKey::from_bytes(&[77u8; 32]);
    let did = Did::from_key(&sk.verifying_key());
    identity.registry.register_device(&did, 1_000).unwrap();
    let now = chrono::Utc::now().timestamp();
    let nonce = identity.challenges.issue(&did, now);
    let sig = URL_SAFE_NO_PAD.encode(sk.sign(nonce.as_bytes()).to_bytes());
    let token = identity.authenticate(&nonce, &sig, now).unwrap();

    // ---- a session with an approved on-duty responder nearby ----
    engine.store().insert_responder(Responder {
        id: "rsp-ws".to_string(),
        account: "did:key:responder".to_string(),
        display_name: "Jo".to_string(),
        vetting_status: VettingStatus::Approved,
        on_duty: true,
        location: GeoPoint::new(49.2830, -123.1210),
        serves_community: true,
    });
    let session = engine.request_session(&did.0, GeoPoint::new(49.2827, -123.1207), chrono::Utc::now());
    let session = engine.dispatch(&session.id, chrono::Utc::now()).unwrap();
    assert_eq!(session.state, spotlight_api::domain::SessionState::Offered);

    // ---- connect: expect the connection event carrying the age cap ----
    let url = format!("ws://{addr}/v1/sessions/{}/ws", session.id);
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let first = socket.next().await.unwrap().unwrap();
    let first: Value = serde_json::from_str(&first.to_string()).unwrap();
    assert_eq!(first["type"], "connection");
    assert_eq!(first["max_age_secs"], 3300);

    // ---- can't-talk text: goes to the witness log and fans back out ----
    socket
        .send(tokio_tungstenite::tungstenite::Message::Text("cant talk, door is open".into()))
        .await
        .unwrap();
    let mut saw_text_event = false;
    let mut text_seq = 0i64;
    for _ in 0..10 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
            .await
            .expect("timed out waiting for ws event")
            .unwrap()
            .unwrap();
        let tokio_tungstenite::tungstenite::Message::Text(text) = msg else {
            continue; // control frames (ping/pong) are not events
        };
        let v: Value = serde_json::from_str(&text).unwrap();
        if v["type"] == "message" && v["entry"]["kind"] == "text_message" {
            assert_eq!(v["entry"]["body"]["text"], "cant talk, door is open");
            text_seq = v["entry"]["seq"].as_i64().unwrap();
            saw_text_event = true;
            break;
        }
    }
    assert!(saw_text_event, "text message event never arrived");
    drop(socket);

    // ---- resume: replay only entries after last_seq ----
    let url2 = format!("ws://{addr}/v1/sessions/{}/ws?last_seq={}", session.id, text_seq - 1);
    let mut request2 = url2.as_str().into_client_request().unwrap();
    request2
        .headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut socket2, _) = tokio_tungstenite::connect_async(request2).await.unwrap();
    let mut replayed = Vec::new();
    for _ in 0..10 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), socket2.next())
            .await
            .expect("timed out waiting for replay")
            .unwrap()
            .unwrap();
        let tokio_tungstenite::tungstenite::Message::Text(text) = msg else {
            continue;
        };
        let v: Value = serde_json::from_str(&text).unwrap();
        if v["type"] == "message" {
            replayed.push(v["entry"]["seq"].as_i64().unwrap());
            if replayed.len() >= 1 && replayed.contains(&text_seq) {
                break;
            }
        }
    }
    assert!(replayed.iter().all(|s| *s > text_seq - 1));
    assert!(replayed.contains(&text_seq));
}
