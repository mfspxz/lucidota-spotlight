//! Provider seams: every external capability sits behind a trait, with
//! fakes for tests. Nothing in this module performs network I/O — the
//! live transports plug into these shapes at integration time, and each
//! adapter says so honestly.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;

use crate::domain::Session;

#[derive(Debug, thiserror::Error)]
pub enum SeamError {
    #[error("provider not configured (live transport is an integration swap point)")]
    NotConfigured,
    #[error("provider busy: rate limit reached, reject-if-busy")]
    Busy,
    #[error("provider error: {0}")]
    Provider(String),
}

// ------------------------------------------------------------ speech ---

#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub text: String,
    pub language: String,
    pub is_final: bool,
}

/// Speech-to-text seam. Production adapter: faster-whisper 1.2.1
/// (self-hosted, SPEC v2 §1) behind an internal HTTP hop to
/// spotlight-speech.
#[async_trait]
pub trait SpeechToText: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    async fn transcribe(&self, audio: &[u8]) -> Result<Transcript, SeamError>;
}

/// Text-to-speech seam. Production adapter: Kokoro-82M v1.0
/// (self-hosted, SPEC v2 §1).
#[async_trait]
pub trait TextToSpeech: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    async fn synthesize(&self, text: &str) -> Result<Vec<u8>, SeamError>;
}

/// Fake STT/TTS pair for tests: deterministic, no audio anything.
pub struct FakeSpeech {
    pub transcript_text: String,
}

impl Default for FakeSpeech {
    fn default() -> Self {
        FakeSpeech { transcript_text: "fake transcript".to_string() }
    }
}

#[async_trait]
impl SpeechToText for FakeSpeech {
    fn adapter_name(&self) -> &'static str {
        "fake-stt (production: faster-whisper 1.2.1)"
    }
    async fn transcribe(&self, _audio: &[u8]) -> Result<Transcript, SeamError> {
        Ok(Transcript { text: self.transcript_text.clone(), language: "en".to_string(), is_final: true })
    }
}

#[async_trait]
impl TextToSpeech for FakeSpeech {
    fn adapter_name(&self) -> &'static str {
        "fake-tts (production: Kokoro-82M v1.0)"
    }
    async fn synthesize(&self, text: &str) -> Result<Vec<u8>, SeamError> {
        // Fake audio: the text bytes, so tests can assert round-trips.
        Ok(text.as_bytes().to_vec())
    }
}

// ------------------------------------------------------------- media ---

#[derive(Debug, Clone, PartialEq)]
pub struct MediaHandle {
    pub session_id: String,
    pub bridge_id: String,
}

/// WebRTC media seam. Production adapter: str0m (SPEC v2 §1) inside the
/// session path, with spotlight-voice/FreeSWITCH bridging plain phones.
/// The live str0m integration is a swap point behind this trait: str0m
/// is not in the local offline registry, so no real media flows here.
#[async_trait]
pub trait MediaBridge: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    async fn open(&self, session_id: &str) -> Result<MediaHandle, SeamError>;
    async fn close(&self, handle: &MediaHandle) -> Result<(), SeamError>;
}

pub struct FakeMediaBridge {
    pub open_count: Mutex<u32>,
}

impl Default for FakeMediaBridge {
    fn default() -> Self {
        FakeMediaBridge { open_count: Mutex::new(0) }
    }
}

#[async_trait]
impl MediaBridge for FakeMediaBridge {
    fn adapter_name(&self) -> &'static str {
        "fake-media (production: str0m + FreeSWITCH bridge)"
    }
    async fn open(&self, session_id: &str) -> Result<MediaHandle, SeamError> {
        *self.open_count.lock().expect("fake media lock") += 1;
        Ok(MediaHandle { session_id: session_id.to_string(), bridge_id: crate::id::new_id("bridge") })
    }
    async fn close(&self, _handle: &MediaHandle) -> Result<(), SeamError> {
        Ok(())
    }
}

// ---------------------------------------------------------------- AI ---

/// One chat round-trip to a provider, behind a trait so adapters carry
/// endpoint shape + policy and tests carry a fake.
#[async_trait]
pub trait ChatTransport: Send + Sync {
    async fn chat(&self, model: &str, system: &str, user: &str) -> Result<String, SeamError>;
}

/// Deterministic fake transport for tests.
pub struct FakeChatTransport {
    pub reply: String,
    pub calls: Mutex<Vec<(String, String)>>,
}

impl Default for FakeChatTransport {
    fn default() -> Self {
        FakeChatTransport {
            reply: "I am an AI teammate. I am not a person, a lawyer, or a therapist. \
                    I will stay on the line with you, and I am still paging a human."
                .to_string(),
            calls: Mutex::new(vec![]),
        }
    }
}

#[async_trait]
impl ChatTransport for FakeChatTransport {
    async fn chat(&self, model: &str, _system: &str, user: &str) -> Result<String, SeamError> {
        self.calls.lock().expect("fake transport lock").push((model.to_string(), user.to_string()));
        Ok(self.reply.clone())
    }
}

/// Token-bucket rate limiter for the Workers AI live loop. Frontier
/// models are capped at 20 requests/min/account (50 with prepaid AI
/// Gateway credits) and capacity queues exist; the live loop therefore
/// runs a FAST MID-TIER model and REJECTS when busy rather than queueing
/// a crisis caller (the provider docs' `rejectIfBusy` posture).
pub struct RpmLimiter {
    capacity: u32,
    window: Duration,
    state: Mutex<(Instant, u32)>,
}

impl RpmLimiter {
    pub fn new(requests_per_minute: u32) -> Self {
        RpmLimiter {
            capacity: requests_per_minute,
            window: Duration::from_secs(60),
            state: Mutex::new((Instant::now(), 0)),
        }
    }

    /// Try to take one slot. `Err(Busy)` when the minute is spent.
    pub fn try_acquire(&self) -> Result<(), SeamError> {
        let mut st = self.state.lock().expect("limiter lock");
        if st.0.elapsed() >= self.window {
            *st = (Instant::now(), 0);
        }
        if st.1 >= self.capacity {
            return Err(SeamError::Busy);
        }
        st.1 += 1;
        Ok(())
    }
}

/// The Tier 3 AI teammate seam.
#[async_trait]
pub trait AiTeammate: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    /// One conversational turn. `history` is the witness-log text so far.
    async fn respond(&self, session: &Session, history: &[String], user_text: &str) -> Result<String, SeamError>;
}

/// The intervention playbook, as the system prompt both adapters share.
pub const AI_PLAYBOOK_SYSTEM_PROMPT: &str = "You are Spotlight's AI teammate. \
You are an AI, not a person, not a lawyer, not a therapist — say so plainly. \
A human intervenor is being paged and will take over when one accepts. \
Your job: stay on the line, keep the person calm and informed, witness out loud, \
coach non-violent communication, and never give legal advice beyond general information.";

/// PRIMARY inference route (operator order): Cloudflare Workers AI,
/// OpenAI-compatible chat endpoint shape, open-weight models.
/// Live loop = fast mid-tier model; frontier models are reserved for
/// non-live work because of the 20 RPM frontier cap.
///
/// LIVE-VERIFIED 2026-12-09 (WORKERS-AI-LIVE-RECEIPT.md): the route is
/// live end-to-end on the operator's account. The originally assumed
/// `@cf/qwen/qwen3-30b-a3b-instruct` does NOT exist in the catalogue
/// (344 models) and there is no Kimi; the Qwen3-class mid-tier actually
/// served is `@cf/qwen/qwen3.8-27b` — pinned below. 10 sequential live
/// calls: median 2,533 ms total latency, one 16.4 s outlier, ~24–40
/// neurons/call. Time-to-first-token / streaming is still UNVERIFIED
/// (non-streamed calls expose no first-token timing) — nothing here
/// claims phone turn-taking latency is proven.
pub struct CloudflareWorkersAiTeammate {
    pub account_id: String,
    /// Fast mid-tier model for the live loop — exact id as served by
    /// the account catalogue, verified live 2026-12-09.
    pub live_model: String,
    /// Frontier model, non-live work only (20 RPM cap). Verified
    /// present and callable 2026-12-09. CAUTION: it is a reasoning
    /// model — at max_tokens 128 it spent the whole budget reasoning
    /// and emitted NO visible content; callers must budget generously.
    pub frontier_model: String,
    pub limiter: RpmLimiter,
    transport: std::sync::Arc<dyn ChatTransport>,
}

impl CloudflareWorkersAiTeammate {
    pub fn new(account_id: String, transport: std::sync::Arc<dyn ChatTransport>) -> Self {
        CloudflareWorkersAiTeammate {
            account_id,
            live_model: "@cf/qwen/qwen3.8-27b".to_string(),
            frontier_model: "@cf/zai-org/glm-5.3".to_string(),
            limiter: RpmLimiter::new(20),
            transport,
        }
    }

    /// OpenAI-compatible chat endpoint for the live model.
    pub fn endpoint_shape(&self) -> String {
        format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/ai/v1/chat/completions",
            self.account_id
        )
    }
}

#[async_trait]
impl AiTeammate for CloudflareWorkersAiTeammate {
    fn adapter_name(&self) -> &'static str {
        "cloudflare-workers-ai (primary)"
    }
    async fn respond(&self, _session: &Session, _history: &[String], user_text: &str) -> Result<String, SeamError> {
        self.limiter.try_acquire()?; // reject-if-busy, never queue a crisis caller
        self.transport.chat(&self.live_model, AI_PLAYBOOK_SYSTEM_PROMPT, user_text).await
    }
}

/// ALTERNATE inference route: Vertex-shaped adapter (demoted by the
/// operator's Cloudflare order). Same seam, different endpoint shape.
pub struct VertexShapedTeammate {
    pub project: String,
    pub region: String,
    pub model: String,
    transport: std::sync::Arc<dyn ChatTransport>,
}

impl VertexShapedTeammate {
    pub fn new(project: String, region: String, model: String, transport: std::sync::Arc<dyn ChatTransport>) -> Self {
        VertexShapedTeammate { project, region, model, transport }
    }
}

#[async_trait]
impl AiTeammate for VertexShapedTeammate {
    fn adapter_name(&self) -> &'static str {
        "vertex-shaped (alternate)"
    }
    async fn respond(&self, _session: &Session, _history: &[String], user_text: &str) -> Result<String, SeamError> {
        self.transport.chat(&self.model, AI_PLAYBOOK_SYSTEM_PROMPT, user_text).await
    }
}

// ---------------------------------------------------- error reporting ---

/// Error-reporting seam. The ops stack pins **GlitchTip** (MIT,
/// Sentry-SDK-compatible) per the FOSS re-pin — Sentry itself is
/// FSL-1.1, not FOSS. This seam therefore speaks the Sentry protocol:
/// in production the DSN points at the GlitchTip instance and events
/// are Sentry envelopes. Here: the trait + a recording fake.
pub trait ErrorReporter: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    fn capture(&self, event: &ErrorEvent);
}

#[derive(Debug, Clone)]
pub struct ErrorEvent {
    pub message: String,
    pub session_id: Option<String>,
    pub level: &'static str,
}

pub struct SentryProtocolReporter {
    /// Sentry-protocol DSN; production value points at GlitchTip.
    pub dsn: Option<String>,
    pub captured: Mutex<Vec<ErrorEvent>>,
}

impl Default for SentryProtocolReporter {
    fn default() -> Self {
        SentryProtocolReporter { dsn: None, captured: Mutex::new(vec![]) }
    }
}

impl ErrorReporter for SentryProtocolReporter {
    fn adapter_name(&self) -> &'static str {
        "sentry-protocol (DSN -> GlitchTip, MIT)"
    }
    fn capture(&self, event: &ErrorEvent) {
        // The live envelope POST is the integration swap point; the
        // event is recorded either way so tests can assert on it.
        self.captured.lock().expect("reporter lock").push(event.clone());
        tracing::error!(message = %event.message, session = ?event.session_id, "error event captured");
    }
}

// --------------------------------------------------- operator alerts ---

/// Operator alerting seam. User push stays FCM/APNs (the FOSS re-pin
/// verdict: proprietary genuinely wins there — FOSS push cannot wake
/// iOS reliably). **ntfy** is approved as an ADDITIONAL
/// operator-alerting channel only, never a user channel.
pub trait OperatorAlerter: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    fn alert(&self, topic: &str, message: &str);
}

pub struct NtfyOperatorAlerter {
    pub base_url: Option<String>,
    pub sent: Mutex<Vec<(String, String)>>,
}

impl Default for NtfyOperatorAlerter {
    fn default() -> Self {
        NtfyOperatorAlerter { base_url: None, sent: Mutex::new(vec![]) }
    }
}

impl OperatorAlerter for NtfyOperatorAlerter {
    fn adapter_name(&self) -> &'static str {
        "ntfy (operator alerts only)"
    }
    fn alert(&self, topic: &str, message: &str) {
        self.sent.lock().expect("alerter lock").push((topic.to_string(), message.to_string()));
        tracing::warn!(topic, message, "operator alert");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn workers_ai_limiter_rejects_when_busy() {
        let transport = std::sync::Arc::new(FakeChatTransport::default());
        let mut ai = CloudflareWorkersAiTeammate::new("acct".to_string(), transport);
        ai.limiter = RpmLimiter::new(2);
        let session = Session {
            id: "s".to_string(),
            requester: "did:key:x".to_string(),
            state: crate::domain::SessionState::Live,
            tier: crate::domain::Tier::AiTeammate,
            location: crate::geo::GeoPoint::new(0.0, 0.0),
            offered_to: None,
            offer_expires_at: None,
            holder: crate::domain::Holder::Ai,
            paging_humans: true,
            dispatch_claimed_by: None,
            dispatch_claim_expires_at: None,
            created_at: chrono::Utc::now(),
            state_changed_at: chrono::Utc::now(),
            close_reason: None,
        };
        assert!(ai.respond(&session, &[], "help").await.is_ok());
        assert!(ai.respond(&session, &[], "help").await.is_ok());
        assert!(matches!(ai.respond(&session, &[], "help").await, Err(SeamError::Busy)));
    }

    #[tokio::test]
    async fn fake_speech_round_trip() {
        let fake = FakeSpeech::default();
        let audio = fake.synthesize("stay with me").await.unwrap();
        assert_eq!(audio, b"stay with me");
        let t = fake.transcribe(&audio).await.unwrap();
        assert!(t.is_final);
    }
}
