//! HTTP + WebSocket surface (axum 0.8.9).
//!
//! Realtime contract (SPEC v1 §1.5): Cloud Run caps a request at
//! 3,600s, and a WebSocket connection is a request. Connections are
//! therefore issued with a `connection_id` and a maximum age (default
//! 3,300s, inside the cap): before the age elapses the server sends a
//! `reissue_required` control event and closes gracefully; the client
//! reconnects with `?resume=<connection_id>&last_seq=<n>` and the
//! server replays witness entries after `last_seq`. Heartbeats keep
//! intermediaries from idling the socket out.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::{header, request::Parts, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::{Claims, TokenVerifier};
use crate::config::Config;
use crate::dispatch::DispatchEngine;
use crate::domain::*;
use crate::geo::GeoPoint;
use crate::identity::*;
use crate::payments::{self, PaymentGateway};
use crate::store::*;

// ------------------------------------------------------------- events ---

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Connection { connection_id: String, max_age_secs: u64, session_id: String },
    Snapshot { session: Session },
    SessionUpdated { session: Session },
    Message { entry: WitnessEntry },
    ReissueRequired { connection_id: String, reason: String },
}

#[derive(Default)]
pub struct Hub {
    channels: Mutex<HashMap<String, tokio::sync::broadcast::Sender<ServerEvent>>>,
}

impl Hub {
    pub fn subscribe(&self, session_id: &str) -> tokio::sync::broadcast::Receiver<ServerEvent> {
        let mut map = self.channels.lock().expect("hub lock");
        let sender = map
            .entry(session_id.to_string())
            .or_insert_with(|| tokio::sync::broadcast::channel(128).0);
        sender.subscribe()
    }
    pub fn publish(&self, session_id: &str, event: ServerEvent) {
        let map = self.channels.lock().expect("hub lock");
        if let Some(sender) = map.get(session_id) {
            let _ = sender.send(event);
        }
    }
}

// -------------------------------------------------------------- state ---

/// Attestation verifiers wired for the step-up endpoints. Issuer keys
/// come from configuration in production (the World ID 4.0 verify call
/// and wallet issuer keys); the struct is the seam.
pub struct AttestationSet {
    pub world_age: WorldAgeVerifier,
    pub wallet_age: WalletAgeVerifier,
    pub world_human: WorldIdShapedVerifier,
    pub device_human: DeviceAttestationVerifier,
}

impl AttestationSet {
    /// Dev/test wiring with deterministic issuer keys.
    pub fn dev() -> Self {
        use ed25519_dalek::SigningKey;
        let vk = |seed: u8| SigningKey::from_bytes(&[seed; 32]).verifying_key();
        AttestationSet {
            world_age: WorldAgeVerifier::new(vk(101)),
            wallet_age: WalletAgeVerifier::new(vk(102)),
            world_human: WorldIdShapedVerifier::new(vk(103), PersonhoodTier::Passport),
            device_human: DeviceAttestationVerifier::new(vk(104)),
        }
    }
}

pub struct AppState {
    pub engine: Arc<DispatchEngine>,
    pub identity: Arc<IdentityService>,
    pub verifier: Arc<dyn TokenVerifier>,
    pub gateway: Arc<dyn PaymentGateway>,
    pub config: Config,
    pub hub: Arc<Hub>,
    pub attestations: Arc<AttestationSet>,
}

fn err(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

// --------------------------------------------------------------- auth ---

pub struct Auth(pub Claims);

impl FromRequestParts<Arc<AppState>> for Auth {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self, Response> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "missing bearer token"))?;
        let claims = state
            .verifier
            .verify(token)
            .await
            .map_err(|_| err(StatusCode::UNAUTHORIZED, "invalid token"))?;
        Ok(Auth(claims))
    }
}

fn require_admin(claims: &Claims) -> Result<(), Response> {
    if claims.is_admin() {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "admin role required"))
    }
}

fn participant(state: &AppState, session: &Session, claims: &Claims) -> bool {
    if claims.is_admin() || session.requester == claims.sub {
        return true;
    }
    match &session.holder {
        Holder::Human { responder_id } => state
            .engine
            .store()
            .get_responder(responder_id)
            .map(|r| r.account == claims.sub)
            .unwrap_or(false),
        _ => false,
    }
}

// ------------------------------------------------------------- routes ---

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(|| async { Json(json!({ "status": "ok" })) }))
        .route("/readyz", get(|| async { Json(json!({ "status": "ready" })) }))
        .route("/v1/identity/challenge", post(identity_challenge))
        .route("/v1/identity/register", post(identity_register))
        .route("/v1/identity/session", post(identity_session))
        .route("/v1/identity/step-up/age", post(identity_step_up_age))
        .route("/v1/identity/step-up/personhood", post(identity_step_up_personhood))
        .route("/v1/identity/passkey", post(identity_passkey))
        .route("/v1/identity/recover", post(identity_recover))
        .route("/v1/sessions", post(create_session))
        .route("/v1/sessions/{id}", get(get_session))
        .route("/v1/sessions/{id}/accept", post(accept_session))
        .route("/v1/sessions/{id}/live", post(live_session))
        .route("/v1/sessions/{id}/close", post(close_session))
        .route("/v1/sessions/{id}/messages", post(post_message))
        .route("/v1/sessions/{id}/export", get(export_session))
        .route("/v1/sessions/{id}/payment", post(create_payment))
        .route("/v1/sessions/{id}/ws", get(session_ws))
        .route("/v1/responders", post(register_responder))
        .route("/v1/responders/duty", post(responder_duty))
        .route("/v1/admin/vetting", get(admin_vetting))
        .route("/v1/admin/vetting/{id}", post(admin_vetting_decide))
        .route("/v1/admin/board", get(admin_board))
        .route("/v1/admin/reviews", get(admin_reviews).post(admin_open_review))
        .route("/v1/admin/reviews/{id}/resolve", post(admin_resolve_review))
        .with_state(Arc::new(state))
}

type S = State<Arc<AppState>>;

// ----------------------------------------------------------- identity ---

#[derive(Deserialize)]
struct ChallengeReq {
    did: String,
}

async fn identity_challenge(State(state): S, Json(req): Json<ChallengeReq>) -> Response {
    let did = Did(req.did);
    if did.resolve_key().is_err() {
        return err(StatusCode::BAD_REQUEST, "unresolvable did:key");
    }
    let now = Utc::now().timestamp();
    let nonce = state.identity.challenges.issue(&did, now);
    Json(json!({ "nonce": nonce, "expires_at": now + 300 })).into_response()
}

#[derive(Deserialize)]
struct RegisterReq {
    did: String,
    nonce: String,
    signature: String,
}

async fn identity_register(State(state): S, Json(req): Json<RegisterReq>) -> Response {
    let now = Utc::now().timestamp();
    let did = match state.identity.challenges.verify(&req.nonce, &req.signature, now) {
        Ok(d) => d,
        Err(e) => return err(StatusCode::UNAUTHORIZED, &e.to_string()),
    };
    if did.0 != req.did {
        return err(StatusCode::BAD_REQUEST, "challenge was issued for a different DID");
    }
    match state.identity.registry.register_device(&did, now) {
        Ok(account) => (StatusCode::CREATED, Json(json!({
            "did": account.did.0, "adult": account.adult, "age_tier": account.age_tier,
            "personhood_tier": account.personhood_tier
        })))
            .into_response(),
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct SessionReq {
    nonce: String,
    signature: String,
}

async fn identity_session(State(state): S, Json(req): Json<SessionReq>) -> Response {
    let now = Utc::now().timestamp();
    match state.identity.authenticate(&req.nonce, &req.signature, now) {
        Ok(token) => Json(json!({ "token": token })).into_response(),
        Err(e) => err(StatusCode::UNAUTHORIZED, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct StepUpReq {
    attestation: Attestation,
    /// "world" | "wallet" | "declared" (age) — "world" | "device" (personhood)
    verifier: String,
}

async fn identity_step_up_age(State(state): S, Auth(claims): Auth, Json(req): Json<StepUpReq>) -> Response {
    let now = Utc::now().timestamp();
    let verified = match req.verifier.as_str() {
        "world" => state.attestations.world_age.verify(&req.attestation, now),
        "wallet" => state.attestations.wallet_age.verify(&req.attestation, now),
        "declared" => DeclaredAgeVerifier.verify(&req.attestation, now),
        _ => return err(StatusCode::BAD_REQUEST, "unknown age verifier"),
    };
    let verified = match verified {
        Ok(v) => v,
        Err(e) => return err(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
    };
    if verified.subject.0 != claims.sub {
        return err(StatusCode::FORBIDDEN, "attestation subject is not the caller");
    }
    match state.identity.registry.step_up_age(&verified) {
        Ok(account) => Json(json!({ "adult": account.adult, "age_tier": account.age_tier })).into_response(),
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

async fn identity_step_up_personhood(State(state): S, Auth(claims): Auth, Json(req): Json<StepUpReq>) -> Response {
    let now = Utc::now().timestamp();
    let verified = match req.verifier.as_str() {
        "world" => state.attestations.world_human.verify(&req.attestation, now),
        "device" => state.attestations.device_human.verify(&req.attestation, now),
        _ => return err(StatusCode::BAD_REQUEST, "unknown personhood verifier"),
    };
    let verified = match verified {
        Ok(v) => v,
        Err(e) => return err(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
    };
    if verified.subject.0 != claims.sub {
        return err(StatusCode::FORBIDDEN, "attestation subject is not the caller");
    }
    match state.identity.registry.step_up_personhood(&verified) {
        Ok(account) => Json(json!({
            "personhood_tier": account.personhood_tier, "world_session_id": account.world_session_id
        }))
            .into_response(),
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct PasskeyReq {
    credential_id: String,
    /// DEV/TEST shape: the passkey test secret (production: a WebAuthn
    /// credential public key is registered instead — see identity docs).
    test_secret: String,
}

async fn identity_passkey(State(state): S, Auth(claims): Auth, Json(req): Json<PasskeyReq>) -> Response {
    use sha2::{Digest, Sha256};
    let digest = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        Sha256::digest(req.test_secret.as_bytes()),
    );
    match state.identity.registry.attach_passkey(&Did(claims.sub.clone()), &req.credential_id, Some(digest)) {
        Ok(_) => Json(json!({ "attached": true })).into_response(),
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct RecoverReq {
    old_did: String,
    new_did: String,
    credential_id: String,
    assertion: String,
}

async fn identity_recover(State(state): S, Json(req): Json<RecoverReq>) -> Response {
    match state.identity.registry.recover_with_passkey(
        &Did(req.old_did),
        &Did(req.new_did),
        &req.credential_id,
        &req.assertion,
        &TestPasskeyVerifier,
    ) {
        Ok(account) => Json(json!({ "did": account.did.0, "revoked": account.revoked_dids.iter().map(|d| d.0.clone()).collect::<Vec<_>>() })).into_response(),
        Err(e) => err(StatusCode::FORBIDDEN, &e.to_string()),
    }
}

// ----------------------------------------------------------- sessions ---

#[derive(Deserialize)]
struct CreateSessionReq {
    lat: f64,
    lon: f64,
}

async fn create_session(State(state): S, Auth(claims): Auth, Json(req): Json<CreateSessionReq>) -> Response {
    let now = Utc::now();
    let session = state.engine.request_session(&claims.sub, GeoPoint::new(req.lat, req.lon), now);
    match state.engine.dispatch(&session.id, now) {
        Ok(s) => {
            state.hub.publish(&s.id, ServerEvent::SessionUpdated { session: s.clone() });
            (StatusCode::CREATED, Json(json!(s))).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn get_session(State(state): S, Auth(claims): Auth, Path(id): Path<String>) -> Response {
    match state.engine.store().get_session(&id) {
        Some(s) if participant(&state, &s, &claims) => Json(json!(s)).into_response(),
        Some(_) => err(StatusCode::FORBIDDEN, "not a participant"),
        None => err(StatusCode::NOT_FOUND, "session not found"),
    }
}

async fn accept_session(State(state): S, Auth(claims): Auth, Path(id): Path<String>) -> Response {
    let responder = state
        .engine
        .store()
        .all_responders()
        .into_iter()
        .find(|r| r.account == claims.sub);
    let Some(responder) = responder else {
        return err(StatusCode::FORBIDDEN, "caller has no responder profile");
    };
    match state.engine.accept(&id, &responder.id, Utc::now()) {
        Ok(s) => {
            state.hub.publish(&id, ServerEvent::SessionUpdated { session: s.clone() });
            Json(json!(s)).into_response()
        }
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

async fn live_session(State(state): S, Auth(claims): Auth, Path(id): Path<String>) -> Response {
    let Some(s) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if !participant(&state, &s, &claims) {
        return err(StatusCode::FORBIDDEN, "not a participant");
    }
    match state.engine.mark_live(&id, Utc::now()) {
        Ok(s) => {
            state.hub.publish(&id, ServerEvent::SessionUpdated { session: s.clone() });
            Json(json!(s)).into_response()
        }
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct CloseReq {
    reason: String,
}

async fn close_session(State(state): S, Auth(claims): Auth, Path(id): Path<String>, Json(req): Json<CloseReq>) -> Response {
    let Some(s) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if !participant(&state, &s, &claims) {
        return err(StatusCode::FORBIDDEN, "not a participant");
    }
    match state.engine.close(&id, &req.reason, &claims.sub, Utc::now()) {
        Ok(s) => {
            state.hub.publish(&id, ServerEvent::SessionUpdated { session: s.clone() });
            Json(json!(s)).into_response()
        }
        Err(e) => err(StatusCode::CONFLICT, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct MessageReq {
    text: String,
}

/// The can't-talk text channel (HTTP form; the same flow runs over WS).
async fn post_message(State(state): S, Auth(claims): Auth, Path(id): Path<String>, Json(req): Json<MessageReq>) -> Response {
    let Some(s) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if !participant(&state, &s, &claims) {
        return err(StatusCode::FORBIDDEN, "not a participant");
    }
    let now = Utc::now();
    let seq = state.engine.store().append(&id, WitnessKind::TextMessage, &claims.sub, json!({ "text": req.text }), now);
    let entry = WitnessEntry {
        seq,
        session_id: id.clone(),
        kind: WitnessKind::TextMessage,
        actor: claims.sub.clone(),
        body: json!({ "text": req.text }),
        at: now,
    };
    state.hub.publish(&id, ServerEvent::Message { entry: entry.clone() });
    Json(json!(entry)).into_response()
}

async fn export_session(State(state): S, Auth(claims): Auth, Path(id): Path<String>) -> Response {
    let Some(s) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if !participant(&state, &s, &claims) {
        return err(StatusCode::FORBIDDEN, "not a participant");
    }
    match state.engine.export_record(&id, Utc::now()) {
        Ok(record) => Json(json!(record)).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct PaymentReq {
    amount_cents: u32,
}

async fn create_payment(State(state): S, Auth(claims): Auth, Path(id): Path<String>, Json(req): Json<PaymentReq>) -> Response {
    let Some(s) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if s.requester != claims.sub && !claims.is_admin() {
        return err(StatusCode::FORBIDDEN, "only the requester can pay");
    }
    match payments::create_payment(state.engine.store(), state.gateway.as_ref(), &id, req.amount_cents, Utc::now()).await {
        Ok(p) => (StatusCode::CREATED, Json(json!(p))).into_response(),
        Err(payments::PaymentError::SessionNotClosed) => {
            err(StatusCode::CONFLICT, "payment can only be created for a closed session")
        }
        Err(e) => err(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}

// ---------------------------------------------------------- responders ---

#[derive(Deserialize)]
struct RegisterResponderReq {
    display_name: String,
    lat: f64,
    lon: f64,
    serves_community: bool,
}

async fn register_responder(State(state): S, Auth(claims): Auth, Json(req): Json<RegisterResponderReq>) -> Response {
    let responder = Responder {
        id: crate::id::new_id("rsp"),
        account: claims.sub.clone(),
        display_name: req.display_name,
        vetting_status: VettingStatus::Pending,
        on_duty: false,
        location: GeoPoint::new(req.lat, req.lon),
        serves_community: req.serves_community,
    };
    state.engine.store().insert_responder(responder.clone());
    (StatusCode::CREATED, Json(json!(responder))).into_response()
}

#[derive(Deserialize)]
struct DutyReq {
    on_duty: bool,
    lat: Option<f64>,
    lon: Option<f64>,
}

async fn responder_duty(State(state): S, Auth(claims): Auth, Json(req): Json<DutyReq>) -> Response {
    let store = state.engine.store();
    let Some(mut responder) = store.all_responders().into_iter().find(|r| r.account == claims.sub) else {
        return err(StatusCode::NOT_FOUND, "no responder profile for caller");
    };
    responder.on_duty = req.on_duty;
    if let (Some(lat), Some(lon)) = (req.lat, req.lon) {
        responder.location = GeoPoint::new(lat, lon);
    }
    store.update_responder(responder.clone());
    Json(json!(responder)).into_response()
}

// --------------------------------------------------------------- admin ---

async fn admin_vetting(State(state): S, Auth(claims): Auth) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    let pending: Vec<Responder> = state
        .engine
        .store()
        .all_responders()
        .into_iter()
        .filter(|r| r.vetting_status == VettingStatus::Pending)
        .collect();
    Json(json!(pending)).into_response()
}

#[derive(Deserialize)]
struct VettingDecision {
    decision: String, // "approved" | "rejected"
}

async fn admin_vetting_decide(State(state): S, Auth(claims): Auth, Path(id): Path<String>, Json(req): Json<VettingDecision>) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    let store = state.engine.store();
    let Some(mut responder) = store.get_responder(&id) else {
        return err(StatusCode::NOT_FOUND, "responder not found");
    };
    responder.vetting_status = match req.decision.as_str() {
        "approved" => VettingStatus::Approved,
        "rejected" => VettingStatus::Rejected,
        _ => return err(StatusCode::BAD_REQUEST, "decision must be approved or rejected"),
    };
    store.update_responder(responder.clone());
    Json(json!(responder)).into_response()
}

async fn admin_board(State(state): S, Auth(claims): Auth) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    Json(json!(state.engine.store().all_sessions())).into_response()
}

async fn admin_reviews(State(state): S, Auth(claims): Auth) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    Json(json!(state.engine.store().open_reviews())).into_response()
}

#[derive(Deserialize)]
struct OpenReviewReq {
    session_id: String,
    flags: Vec<String>,
}

/// Open a Cried Wolf review case (SPEC v1 §2.4). Opening a case never
/// touches the session itself — review happens after, never during.
async fn admin_open_review(State(state): S, Auth(claims): Auth, Json(req): Json<OpenReviewReq>) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    let Some(session) = state.engine.store().get_session(&req.session_id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    let now = Utc::now();
    let case = ReviewCase {
        id: crate::id::new_id("rev"),
        session_id: session.id.clone(),
        requester: session.requester.clone(),
        flags: req.flags,
        status: ReviewStatus::Open,
        outcome: None,
        created_at: now,
        resolved_at: None,
    };
    state.engine.store().insert_review(case.clone());
    state.engine.store().append(&session.id, WitnessKind::ReviewOpened, &claims.sub, json!({ "case": case.id }), now);
    (StatusCode::CREATED, Json(json!(case))).into_response()
}

#[derive(Deserialize)]
struct ResolveReviewReq {
    outcome: ReviewOutcome,
}

async fn admin_resolve_review(State(state): S, Auth(claims): Auth, Path(id): Path<String>, Json(req): Json<ResolveReviewReq>) -> Response {
    if let Err(r) = require_admin(&claims) {
        return r;
    }
    let store = state.engine.store();
    let Some(mut case) = store.get_review(&id) else {
        return err(StatusCode::NOT_FOUND, "review case not found");
    };
    let now = Utc::now();
    case.status = ReviewStatus::Resolved;
    case.outcome = Some(req.outcome);
    case.resolved_at = Some(now);
    store.update_review(case.clone());
    store.append(
        &case.session_id,
        WitnessKind::ReviewResolved,
        &claims.sub,
        json!({ "case": case.id, "outcome": serde_json::to_value(req.outcome).unwrap_or_default() }),
        now,
    );
    Json(json!(case)).into_response()
}

// ----------------------------------------------------------------- ws ---

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
    resume: Option<String>,
    last_seq: Option<i64>,
}

async fn session_ws(
    State(state): S,
    Path(id): Path<String>,
    Query(q): Query<WsQuery>,
    headers: axum::http::HeaderMap,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").map(|s| s.to_string()))
        .or(q.token);
    let Some(token) = token else {
        return err(StatusCode::UNAUTHORIZED, "missing token");
    };
    let claims = match state.verifier.verify(&token).await {
        Ok(c) => c,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "invalid token"),
    };
    let Some(session) = state.engine.store().get_session(&id) else {
        return err(StatusCode::NOT_FOUND, "session not found");
    };
    if !participant(&state, &session, &claims) {
        return err(StatusCode::FORBIDDEN, "not a participant");
    }
    let hub = state.hub.clone();
    let store = state.engine.store_arc();
    let max_age = state.config.ws_max_age;
    let heartbeat = state.config.ws_heartbeat;
    let last_seq = q.last_seq.unwrap_or(0);
    let _resume = q.resume;
    ws.on_upgrade(move |socket| async move {
        handle_socket(socket, id, claims, hub, store, max_age, heartbeat, last_seq).await
    })
}

async fn handle_socket(
    socket: axum::extract::ws::WebSocket,
    session_id: String,
    claims: Claims,
    hub: Arc<Hub>,
    store: Arc<crate::store::MemStore>,
    max_age: std::time::Duration,
    heartbeat: std::time::Duration,
    last_seq: i64,
) {
    use axum::extract::ws::Message;
    let (mut sink, mut stream) = socket.split();
    let connection_id = crate::id::new_id("conn");
    let connected_at = tokio::time::Instant::now();
    let mut rx = hub.subscribe(&session_id);

    macro_rules! send_event {
        ($event:expr) => {
            match serde_json::to_string(&$event) {
                Ok(text) => sink.send(Message::Text(text.into())).await.is_ok(),
                Err(_) => false,
            }
        };
    }

    if !send_event!(ServerEvent::Connection {
        connection_id: connection_id.clone(),
        max_age_secs: max_age.as_secs(),
        session_id: session_id.clone(),
    }) {
        return;
    }

    // Resume contract: replay witness entries the client has not seen.
    if last_seq > 0 {
        for entry in store.entries(&session_id).into_iter().filter(|e| e.seq > last_seq) {
            if !send_event!(ServerEvent::Message { entry }) {
                return;
            }
        }
    }

    let mut heartbeat_tick = tokio::time::interval_at(
        tokio::time::Instant::now() + heartbeat,
        heartbeat,
    );
    loop {
        tokio::select! {
            event = rx.recv() => {
                match event {
                    Ok(ev) => { if !send_event!(ev) { break; } }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = stream.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        // Can't-talk text channel: append to the witness
                        // log and fan out to every participant socket.
                        let now = Utc::now();
                        let seq = store.append(
                            &session_id,
                            WitnessKind::TextMessage,
                            &claims.sub,
                            json!({ "text": text.to_string() }),
                            now,
                        );
                        hub.publish(&session_id, ServerEvent::Message {
                            entry: WitnessEntry {
                                seq,
                                session_id: session_id.clone(),
                                kind: WitnessKind::TextMessage,
                                actor: claims.sub.clone(),
                                body: json!({ "text": text.to_string() }),
                                at: now,
                            },
                        });
                    }
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            _ = heartbeat_tick.tick() => {
                if connected_at.elapsed() >= max_age {
                    let _ = send_event!(ServerEvent::ReissueRequired {
                        connection_id: connection_id.clone(),
                        reason: "connection age cap (Cloud Run 3600s request limit)".to_string(),
                    });
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
                if sink.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }
}
