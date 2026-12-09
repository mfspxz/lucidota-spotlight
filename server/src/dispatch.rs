//! The dispatch core (SPEC v1 §1.4; v2 §4 hops 2 and 6).
//!
//! Session state machine:
//!   Requested → Offered → Accepted → Live → Closed
//! with the Tier 1 → 2 → 3 cascade driven by offer-window expiry:
//!   Tier 1 (Community): nearest approved on-duty responder within the
//!     configured radius (PostGIS ST_DWithin in production).
//!   Tier 2 (Global): any approved on-duty responder, anywhere.
//!   Tier 3 (AiTeammate): the AI holds the line while humans are paged;
//!     a human accept performs a live handover (see `tier3` module).
//! Every transition is appended to the witness log. All methods take an
//! explicit `now` so the cascade is deterministic under test.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::json;

use crate::domain::*;
use crate::geo::GeoPoint;
use crate::store::*;
use crate::store::MemStore;

#[derive(Debug, Clone)]
pub struct DispatchConfig {
    pub tier1_window: Duration,
    pub tier2_window: Duration,
    pub tier1_radius_m: f64,
    pub dispatch_lease_secs: i64,
}

impl Default for DispatchConfig {
    fn default() -> Self {
        DispatchConfig {
            tier1_window: Duration::from_secs(45),
            tier2_window: Duration::from_secs(60),
            tier1_radius_m: 5_000.0,
            dispatch_lease_secs: 30,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DispatchError {
    #[error("session not found")]
    NotFound,
    #[error("session is not in an offerable state")]
    NotOfferable,
    #[error("session is not offered to this responder")]
    NotOfferedToYou,
    #[error("session is not live with the AI teammate")]
    NotAiHeld,
    #[error("session already closed")]
    Closed,
}

pub struct DispatchEngine {
    store: std::sync::Arc<MemStore>,
    config: DispatchConfig,
}

impl DispatchEngine {
    pub fn new(store: MemStore, config: DispatchConfig) -> Self {
        DispatchEngine { store: std::sync::Arc::new(store), config }
    }

    pub fn store(&self) -> &MemStore {
        &self.store
    }

    pub fn store_arc(&self) -> std::sync::Arc<MemStore> {
        self.store.clone()
    }

    fn log(&self, session: &Session, kind: WitnessKind, actor: &str, body: serde_json::Value, now: DateTime<Utc>) {
        self.store.append(&session.id, kind, actor, body, now);
    }

    fn transition(&self, mut session: Session, state: SessionState, now: DateTime<Utc>) -> Session {
        session.state = state;
        session.state_changed_at = now;
        self.store.update_session(session.clone());
        session
    }

    /// Hop 2: a button-press creates a Requested session at Tier 1.
    pub fn request_session(&self, requester: &str, location: GeoPoint, now: DateTime<Utc>) -> Session {
        let session = Session {
            id: crate::id::new_id("ses"),
            requester: requester.to_string(),
            state: SessionState::Requested,
            tier: Tier::Community,
            location,
            offered_to: None,
            offer_expires_at: None,
            holder: Holder::None,
            paging_humans: false,
            dispatch_claimed_by: None,
            dispatch_claim_expires_at: None,
            created_at: now,
            state_changed_at: now,
            close_reason: None,
        };
        self.store.insert_session(session.clone());
        self.log(&session, WitnessKind::SessionRequested, requester, json!({ "tier": "community" }), now);
        session
    }

    /// Claim the next Requested session for dispatch processing
    /// (SKIP LOCKED semantics — see store docs).
    pub fn claim_next(&self, worker: &str, now: DateTime<Utc>) -> Option<Session> {
        self.store.claim_next_dispatch(worker, now, self.config.dispatch_lease_secs)
    }

    /// Run one dispatch pass over a Requested session: offer it to the
    /// best candidate for its current tier, or escalate if the tier has
    /// no candidates at all (nobody in radius → Tier 2 immediately;
    /// nobody anywhere → Tier 3 immediately).
    pub fn dispatch(&self, session_id: &str, now: DateTime<Utc>) -> Result<Session, DispatchError> {
        let mut session = self.store.get_session(session_id).ok_or(DispatchError::NotFound)?;
        if session.state == SessionState::Closed {
            return Err(DispatchError::Closed);
        }
        if session.state != SessionState::Requested {
            return Err(DispatchError::NotOfferable);
        }
        loop {
            match session.tier {
                Tier::Community => {
                    let candidates =
                        self.store.responders_within(session.location, Some(self.config.tier1_radius_m), true);
                    if let Some((responder, distance)) = candidates.into_iter().next() {
                        return Ok(self.make_offer(session, &responder.id, distance, self.config.tier1_window, now));
                    }
                    session = self.escalate(session, now)?;
                }
                Tier::Global => {
                    let candidates = self.store.responders_within(session.location, None, false);
                    if let Some((responder, distance)) = candidates.into_iter().next() {
                        return Ok(self.make_offer(session, &responder.id, distance, self.config.tier2_window, now));
                    }
                    session = self.escalate(session, now)?;
                }
                Tier::AiTeammate => {
                    return Ok(self.engage_ai(session, now));
                }
            }
        }
    }

    fn make_offer(
        &self,
        mut session: Session,
        responder_id: &str,
        distance_m: f64,
        window: Duration,
        now: DateTime<Utc>,
    ) -> Session {
        session.offered_to = Some(responder_id.to_string());
        session.offer_expires_at =
            Some(now + chrono::Duration::from_std(window).unwrap_or_default());
        let tier = session.tier;
        let session = self.transition(session, SessionState::Offered, now);
        self.log(
            &session,
            WitnessKind::OfferMade,
            "system",
            json!({ "responder": responder_id, "tier": format!("{tier:?}"), "distance_m": distance_m }),
            now,
        );
        session
    }

    fn escalate(&self, mut session: Session, now: DateTime<Utc>) -> Result<Session, DispatchError> {
        let from = session.tier;
        let next = from.next().ok_or(DispatchError::NotOfferable)?;
        session.tier = next;
        session.offered_to = None;
        session.offer_expires_at = None;
        let session = self.transition(session, SessionState::Requested, now);
        self.log(
            &session,
            WitnessKind::TierEscalated,
            "system",
            json!({ "from": format!("{from:?}"), "to": format!("{next:?}") }),
            now,
        );
        Ok(session)
    }

    /// Tier 3 engagement: the AI teammate takes the line (state Live,
    /// holder Ai) and human paging continues.
    fn engage_ai(&self, mut session: Session, now: DateTime<Utc>) -> Session {
        session.holder = Holder::Ai;
        session.paging_humans = true;
        let session = self.transition(session, SessionState::Live, now);
        self.log(
            &session,
            WitnessKind::AiEngaged,
            "ai-teammate",
            json!({ "paging_humans": true }),
            now,
        );
        session
    }

    /// Timer pass (hop 6): expire offers whose window has closed and
    /// fall through to the next tier. Returns the sessions it touched.
    pub fn tick(&self, now: DateTime<Utc>) -> Vec<Session> {
        let mut touched = Vec::new();
        for session in self.store.all_sessions() {
            if session.state != SessionState::Offered {
                continue;
            }
            let expired = session.offer_expires_at.map(|exp| exp <= now).unwrap_or(false);
            if !expired {
                continue;
            }
            self.log(
                &session,
                WitnessKind::OfferExpired,
                "system",
                json!({ "responder": session.offered_to }),
                now,
            );
            let mut s = session.clone();
            s.offered_to = None;
            s.offer_expires_at = None;
            s.state = SessionState::Requested;
            s.state_changed_at = now;
            self.store.update_session(s);
            match self.escalate(self.store.get_session(&session.id).expect("session exists"), now) {
                Ok(escalated) => match self.dispatch(&escalated.id, now) {
                    Ok(done) => touched.push(done),
                    Err(_) => touched.push(escalated),
                },
                Err(_) => {}
            }
        }
        touched
    }

    /// A responder accepts their offer: Offered → Accepted.
    pub fn accept(&self, session_id: &str, responder_id: &str, now: DateTime<Utc>) -> Result<Session, DispatchError> {
        let mut session = self.store.get_session(session_id).ok_or(DispatchError::NotFound)?;
        // Tier 3 handover: a human accepting while the AI holds the line
        // takes over the live session (see tier3 module).
        if session.state == SessionState::Live && session.holder == Holder::Ai {
            return self.handover(session, responder_id, now);
        }
        if session.state != SessionState::Offered {
            return Err(DispatchError::NotOfferable);
        }
        if session.offered_to.as_deref() != Some(responder_id) {
            return Err(DispatchError::NotOfferedToYou);
        }
        session.holder = Holder::Human { responder_id: responder_id.to_string() };
        session.offered_to = None;
        session.offer_expires_at = None;
        let session = self.transition(session, SessionState::Accepted, now);
        self.log(&session, WitnessKind::Accepted, responder_id, json!({}), now);
        Ok(session)
    }

    /// Live handover from the AI teammate to a human (Tier 3 contract).
    pub fn handover(
        &self,
        mut session: Session,
        responder_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Session, DispatchError> {
        if session.state != SessionState::Live || session.holder != Holder::Ai {
            return Err(DispatchError::NotAiHeld);
        }
        session.holder = Holder::Human { responder_id: responder_id.to_string() };
        session.paging_humans = false;
        let session = self.transition(session, SessionState::Live, now);
        self.log(&session, WitnessKind::HumanHandover, responder_id, json!({}), now);
        Ok(session)
    }

    /// Accepted → Live (media connected).
    pub fn mark_live(&self, session_id: &str, now: DateTime<Utc>) -> Result<Session, DispatchError> {
        let session = self.store.get_session(session_id).ok_or(DispatchError::NotFound)?;
        if session.state != SessionState::Accepted {
            return Err(DispatchError::NotOfferable);
        }
        let actor = match &session.holder {
            Holder::Human { responder_id } => responder_id.clone(),
            _ => "system".to_string(),
        };
        let session = self.transition(session, SessionState::Live, now);
        self.log(&session, WitnessKind::WentLive, &actor, json!({}), now);
        Ok(session)
    }

    /// Any non-closed state → Closed. Closing is always allowed: nobody
    /// is ever denied an exit (and Cried Wolf review happens after).
    pub fn close(&self, session_id: &str, reason: &str, actor: &str, now: DateTime<Utc>) -> Result<Session, DispatchError> {
        let mut session = self.store.get_session(session_id).ok_or(DispatchError::NotFound)?;
        if session.state == SessionState::Closed {
            return Err(DispatchError::Closed);
        }
        session.close_reason = Some(reason.to_string());
        session.paging_humans = false;
        let session = self.transition(session, SessionState::Closed, now);
        self.log(&session, WitnessKind::Closed, actor, json!({ "reason": reason }), now);
        Ok(session)
    }

    /// The exportable witness record for a session (SPEC v1 §2.3).
    pub fn export_record(&self, session_id: &str, now: DateTime<Utc>) -> Result<SessionRecord, DispatchError> {
        let session = self.store.get_session(session_id).ok_or(DispatchError::NotFound)?;
        Ok(SessionRecord { session: session.clone(), entries: self.store.entries(session_id), exported_at: now })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    fn t(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap()
    }

    fn engine() -> DispatchEngine {
        DispatchEngine::new(MemStore::new(), DispatchConfig::default())
    }

    fn responder(store: &MemStore, id: &str, lat: f64, lon: f64, community: bool) {
        store.insert_responder(Responder {
            id: id.to_string(),
            account: format!("did:key:{id}"),
            display_name: id.to_string(),
            vetting_status: VettingStatus::Approved,
            on_duty: true,
            location: GeoPoint::new(lat, lon),
            serves_community: community,
        });
    }

    #[test]
    fn tier1_offer_accept_live_close_happy_path() {
        let e = engine();
        responder(e.store(), "r-near", 49.2830, -123.1210, true);
        let s = e.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = e.dispatch(&s.id, t(1)).unwrap();
        assert_eq!(s.state, SessionState::Offered);
        assert_eq!(s.tier, Tier::Community);
        assert_eq!(s.offered_to.as_deref(), Some("r-near"));
        let s = e.accept(&s.id, "r-near", t(2)).unwrap();
        assert_eq!(s.state, SessionState::Accepted);
        let s = e.mark_live(&s.id, t(3)).unwrap();
        assert_eq!(s.state, SessionState::Live);
        let s = e.close(&s.id, "resolved", "r-near", t(4)).unwrap();
        assert_eq!(s.state, SessionState::Closed);
        let record = e.export_record(&s.id, t(5)).unwrap();
        assert_eq!(record.entries.len(), 5);
        assert_eq!(record.entries[0].kind, WitnessKind::SessionRequested);
        assert_eq!(record.entries[4].kind, WitnessKind::Closed);
    }

    #[test]
    fn nobody_in_radius_escalates_to_global_immediately() {
        let e = engine();
        responder(e.store(), "r-far", 43.6532, -79.3832, false); // Toronto
        let s = e.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = e.dispatch(&s.id, t(1)).unwrap();
        assert_eq!(s.tier, Tier::Global);
        assert_eq!(s.offered_to.as_deref(), Some("r-far"));
    }

    #[test]
    fn offer_expiry_falls_through_tiers_to_ai_and_handover() {
        let e = engine();
        responder(e.store(), "r-near", 49.2830, -123.1210, true);
        let s = e.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = e.dispatch(&s.id, t(0)).unwrap();
        assert_eq!(s.tier, Tier::Community);
        // Tier 1 window (45s) expires: fall-through to Tier 2, which
        // re-offers to the same responder from the global pool.
        let touched = e.tick(t(46));
        assert_eq!(touched.len(), 1);
        let s = e.store().get_session(&s.id).unwrap();
        assert_eq!(s.tier, Tier::Global);
        assert_eq!(s.state, SessionState::Offered);
        // Tier 2 window (60s from the re-offer at t=46) also expires:
        // nobody accepted anywhere, so Tier 3 engages.
        e.tick(t(107));
        let s = e.store().get_session(&s.id).unwrap();
        assert_eq!(s.tier, Tier::AiTeammate);
        assert_eq!(s.state, SessionState::Live);
        assert_eq!(s.holder, Holder::Ai);
        assert!(s.paging_humans);
        // A human finally accepts: live handover inside the same session.
        let s = e.accept(&s.id, "r-near", t(50)).unwrap();
        assert_eq!(s.holder, Holder::Human { responder_id: "r-near".to_string() });
        assert!(!s.paging_humans);
        let record = e.export_record(&s.id, t(51)).unwrap();
        assert!(record.entries.iter().any(|e| e.kind == WitnessKind::AiEngaged));
        assert!(record.entries.iter().any(|e| e.kind == WitnessKind::HumanHandover));
    }

    #[test]
    fn tier2_offer_expires_to_ai_when_global_responder_never_accepts() {
        let e = engine();
        responder(e.store(), "r-far", 43.6532, -79.3832, false);
        let s = e.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = e.dispatch(&s.id, t(0)).unwrap();
        assert_eq!(s.tier, Tier::Global);
        e.tick(t(61)); // tier2 window is 60s
        let s = e.store().get_session(&s.id).unwrap();
        assert_eq!(s.tier, Tier::AiTeammate);
        assert_eq!(s.holder, Holder::Ai);
    }

    #[test]
    fn wrong_responder_cannot_accept() {
        let e = engine();
        responder(e.store(), "r-near", 49.2830, -123.1210, true);
        let s = e.request_session("did:key:req", GeoPoint::new(49.2827, -123.1207), t(0));
        let s = e.dispatch(&s.id, t(0)).unwrap();
        assert!(matches!(
            e.accept(&s.id, "r-someone-else", t(1)),
            Err(DispatchError::NotOfferedToYou)
        ));
    }
}
