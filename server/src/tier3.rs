//! Tier 3 session logic (SPEC v1 §1.9): when no human can take it, the
//! AI teammate holds the line — disclosing that it is AI, stating its
//! limits, transcribing to the witness log — while human paging
//! continues. A human accept performs a live handover inside the same
//! session (the state machine work lives in `dispatch::handover`).

use chrono::{DateTime, Utc};
use serde_json::json;

use crate::dispatch::DispatchEngine;
use crate::domain::*;
use crate::seams::{AiTeammate, SeamError, SpeechToText, TextToSpeech};
use crate::store::{SessionStore, WitnessLog};

pub struct Tier3Controller<'a> {
    engine: &'a DispatchEngine,
    ai: &'a dyn AiTeammate,
    stt: &'a dyn SpeechToText,
    tts: &'a dyn TextToSpeech,
}

impl<'a> Tier3Controller<'a> {
    pub fn new(
        engine: &'a DispatchEngine,
        ai: &'a dyn AiTeammate,
        stt: &'a dyn SpeechToText,
        tts: &'a dyn TextToSpeech,
    ) -> Self {
        Tier3Controller { engine, ai, stt, tts }
    }

    /// The AI's opening turn: disclosure first, then presence. The
    /// spoken form goes through the TTS seam; both land in the witness
    /// log. Paging is already running (set by the dispatch engine when
    /// it engaged Tier 3).
    pub async fn open_line(&self, session_id: &str, now: DateTime<Utc>) -> Result<String, SeamError> {
        let session = self.session(session_id)?;
        let reply = self.ai.respond(&session, &[], "[session opened]").await?;
        let _audio = self.tts.synthesize(&reply).await?;
        self.engine.store().append(session_id, WitnessKind::AiMessage, "ai-teammate", json!({ "text": reply }), now);
        Ok(reply)
    }

    /// One requester turn: transcribe (if audio), get the AI's reply,
    /// append both to the witness log.
    pub async fn requester_turn(
        &self,
        session_id: &str,
        audio: Option<&[u8]>,
        text: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<String, SeamError> {
        let session = self.session(session_id)?;
        let user_text = match (audio, text) {
            (Some(bytes), _) => self.stt.transcribe(bytes).await?.text,
            (None, Some(t)) => t.to_string(),
            (None, None) => String::new(),
        };
        if !user_text.is_empty() {
            self.engine.store().append(
                session_id,
                WitnessKind::Transcript,
                &session.requester.clone(),
                json!({ "text": user_text }),
                now,
            );
        }
        let history: Vec<String> = self
            .engine
            .store()
            .entries(session_id)
            .iter()
            .filter_map(|e| e.body.get("text").and_then(|t| t.as_str()).map(|s| s.to_string()))
            .collect();
        let reply = self.ai.respond(&session, &history, &user_text).await?;
        self.engine.store().append(session_id, WitnessKind::AiMessage, "ai-teammate", json!({ "text": reply }), now);
        Ok(reply)
    }

    fn session(&self, session_id: &str) -> Result<Session, SeamError> {
        self.engine
            .store()
            .get_session(session_id)
            .ok_or_else(|| SeamError::Provider("session not found".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::DispatchConfig;
    use crate::geo::GeoPoint;
    use crate::seams::{FakeChatTransport, FakeSpeech};
    use crate::store::{MemStore, ResponderStore};
    use std::sync::Arc;

    fn t(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap()
    }

    #[tokio::test]
    async fn ai_holds_line_pages_humans_and_hands_over() {
        let engine = DispatchEngine::new(MemStore::new(), DispatchConfig::default());
        // No responders at all: dispatch falls straight through to Tier 3.
        let s = engine.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = engine.dispatch(&s.id, t(0)).unwrap();
        assert_eq!(s.holder, Holder::Ai);
        assert!(s.paging_humans);

        let transport = Arc::new(FakeChatTransport::default());
        let ai = crate::seams::CloudflareWorkersAiTeammate::new("acct".to_string(), transport.clone());
        let speech = FakeSpeech::default();
        let ctl = Tier3Controller::new(&engine, &ai, &speech, &speech);
        let opening = ctl.open_line(&s.id, t(1)).await.unwrap();
        assert!(opening.contains("I am an AI"));
        let reply = ctl.requester_turn(&s.id, None, Some("they are at my door"), t(2)).await.unwrap();
        assert!(reply.contains("paging a human"));
        // the fake transport saw the fast mid-tier live model, not frontier
        let calls = transport.calls.lock().unwrap();
        assert!(calls.iter().all(|(model, _)| model.contains("qwen3-30b-class")));
        drop(calls);

        // human accept hands over inside the same session
        engine.store().insert_responder(Responder {
            id: "r-late".to_string(),
            account: "did:key:r-late".to_string(),
            display_name: "Late".to_string(),
            vetting_status: VettingStatus::Approved,
            on_duty: true,
            location: GeoPoint::new(49.283, -123.121),
            serves_community: true,
        });
        let s = engine.accept(&s.id, "r-late", t(3)).unwrap();
        assert_eq!(s.holder, Holder::Human { responder_id: "r-late".to_string() });
    }
}
