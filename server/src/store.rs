//! Store traits + in-memory implementation.
//!
//! The production store is Postgres 18 + PostGIS (see `migrations/`).
//! Every trait here maps to SQL there:
//!   * `claim_next_dispatch` — `SELECT ... FOR UPDATE SKIP LOCKED` over
//!     `sessions` (the exact production query is in the migration file).
//!     The in-memory version takes one lock and skips rows whose claim
//!     lease is live — the same observable semantics: a claimed row is
//!     skipped, never blocked on, never double-claimed.
//!   * `responders_within` — `ST_DWithin(location, point, radius_m)`
//!     ordered by `ST_Distance`. The in-memory version uses the
//!     haversine implementation in [`crate::geo`] with identical
//!     inclusion semantics (distance <= radius, metres).
//!   * witness appends — `INSERT` into `witness_log`, a table the app
//!     role cannot UPDATE or DELETE (grants are in the migration).

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, Utc};

use crate::domain::*;
use crate::geo::GeoPoint;

pub trait SessionStore: Send + Sync {
    fn insert_session(&self, session: Session);
    fn get_session(&self, id: &str) -> Option<Session>;
    fn update_session(&self, session: Session);
    fn all_sessions(&self) -> Vec<Session>;
    /// Atomically claim the oldest unclaimed Requested session whose
    /// claim lease is absent or expired. Returns None when the queue is
    /// empty or everything live is claimed (SKIP LOCKED semantics).
    fn claim_next_dispatch(&self, worker: &str, now: DateTime<Utc>, lease_secs: i64) -> Option<Session>;
}

pub trait ResponderStore: Send + Sync {
    fn insert_responder(&self, responder: Responder);
    fn get_responder(&self, id: &str) -> Option<Responder>;
    fn update_responder(&self, responder: Responder);
    fn all_responders(&self) -> Vec<Responder>;
    /// Approved, on-duty responders within `radius_m` of `center`
    /// (or anywhere, when `radius_m` is None — the Tier 2 global pool),
    /// nearest first. `community_only` restricts to Tier 1 responders.
    fn responders_within(
        &self,
        center: GeoPoint,
        radius_m: Option<f64>,
        community_only: bool,
    ) -> Vec<(Responder, f64)>;
}

pub trait WitnessLog: Send + Sync {
    /// Append-only. Returns the per-session sequence number.
    fn append(
        &self,
        session_id: &str,
        kind: WitnessKind,
        actor: &str,
        body: serde_json::Value,
        at: DateTime<Utc>,
    ) -> i64;
    fn entries(&self, session_id: &str) -> Vec<WitnessEntry>;
}

pub trait ReviewStore: Send + Sync {
    fn insert_review(&self, case: ReviewCase);
    fn get_review(&self, id: &str) -> Option<ReviewCase>;
    fn update_review(&self, case: ReviewCase);
    fn open_reviews(&self) -> Vec<ReviewCase>;
}

pub trait PaymentStore: Send + Sync {
    fn insert_payment(&self, payment: Payment);
    fn payments_for_session(&self, session_id: &str) -> Vec<Payment>;
}

#[derive(Default)]
struct MemState {
    sessions: HashMap<String, Session>,
    responders: HashMap<String, Responder>,
    witness: HashMap<String, Vec<WitnessEntry>>,
    reviews: HashMap<String, ReviewCase>,
    payments: HashMap<String, Vec<Payment>>,
}

/// In-memory store implementing every store trait. One lock per call:
/// claim operations are atomic under it, which is what makes the
/// SKIP LOCKED analogue honest.
pub struct MemStore {
    state: Mutex<MemState>,
}

impl MemStore {
    pub fn new() -> Self {
        MemStore { state: Mutex::new(MemState::default()) }
    }
}

impl Default for MemStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionStore for MemStore {
    fn insert_session(&self, session: Session) {
        self.state.lock().expect("store lock").sessions.insert(session.id.clone(), session);
    }
    fn get_session(&self, id: &str) -> Option<Session> {
        self.state.lock().expect("store lock").sessions.get(id).cloned()
    }
    fn update_session(&self, session: Session) {
        self.state.lock().expect("store lock").sessions.insert(session.id.clone(), session);
    }
    fn all_sessions(&self) -> Vec<Session> {
        self.state.lock().expect("store lock").sessions.values().cloned().collect()
    }
    fn claim_next_dispatch(
        &self,
        worker: &str,
        now: DateTime<Utc>,
        lease_secs: i64,
    ) -> Option<Session> {
        let mut st = self.state.lock().expect("store lock");
        let mut candidates: Vec<&mut Session> = st
            .sessions
            .values_mut()
            .filter(|s| s.state == SessionState::Requested)
            .filter(|s| match s.dispatch_claim_expires_at {
                Some(exp) => exp <= now, // lease dead: claimable again
                None => true,
            })
            .collect();
        candidates.sort_by_key(|s| s.created_at);
        let session = candidates.into_iter().next()?;
        session.dispatch_claimed_by = Some(worker.to_string());
        session.dispatch_claim_expires_at = Some(now + chrono::Duration::seconds(lease_secs));
        Some(session.clone())
    }
}

impl ResponderStore for MemStore {
    fn insert_responder(&self, responder: Responder) {
        self.state.lock().expect("store lock").responders.insert(responder.id.clone(), responder);
    }
    fn get_responder(&self, id: &str) -> Option<Responder> {
        self.state.lock().expect("store lock").responders.get(id).cloned()
    }
    fn update_responder(&self, responder: Responder) {
        self.state.lock().expect("store lock").responders.insert(responder.id.clone(), responder);
    }
    fn all_responders(&self) -> Vec<Responder> {
        self.state.lock().expect("store lock").responders.values().cloned().collect()
    }
    fn responders_within(
        &self,
        center: GeoPoint,
        radius_m: Option<f64>,
        community_only: bool,
    ) -> Vec<(Responder, f64)> {
        let st = self.state.lock().expect("store lock");
        let mut out: Vec<(Responder, f64)> = st
            .responders
            .values()
            .filter(|r| r.vetting_status == VettingStatus::Approved && r.on_duty)
            .filter(|r| !community_only || r.serves_community)
            .map(|r| (r.clone(), center.distance_m(&r.location)))
            .filter(|(_, d)| radius_m.map(|rad| *d <= rad).unwrap_or(true))
            .collect();
        out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

impl WitnessLog for MemStore {
    fn append(
        &self,
        session_id: &str,
        kind: WitnessKind,
        actor: &str,
        body: serde_json::Value,
        at: DateTime<Utc>,
    ) -> i64 {
        let mut st = self.state.lock().expect("store lock");
        let entries = st.witness.entry(session_id.to_string()).or_default();
        let seq = entries.len() as i64 + 1;
        entries.push(WitnessEntry { seq, session_id: session_id.to_string(), kind, actor: actor.to_string(), body, at });
        seq
    }
    fn entries(&self, session_id: &str) -> Vec<WitnessEntry> {
        self.state
            .lock()
            .expect("store lock")
            .witness
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }
}

impl ReviewStore for MemStore {
    fn insert_review(&self, case: ReviewCase) {
        self.state.lock().expect("store lock").reviews.insert(case.id.clone(), case);
    }
    fn get_review(&self, id: &str) -> Option<ReviewCase> {
        self.state.lock().expect("store lock").reviews.get(id).cloned()
    }
    fn update_review(&self, case: ReviewCase) {
        self.state.lock().expect("store lock").reviews.insert(case.id.clone(), case);
    }
    fn open_reviews(&self) -> Vec<ReviewCase> {
        self.state
            .lock()
            .expect("store lock")
            .reviews
            .values()
            .filter(|c| c.status == ReviewStatus::Open)
            .cloned()
            .collect()
    }
}

impl PaymentStore for MemStore {
    fn insert_payment(&self, payment: Payment) {
        self.state
            .lock()
            .expect("store lock")
            .payments
            .entry(payment.session_id.clone())
            .or_default()
            .push(payment);
    }
    fn payments_for_session(&self, session_id: &str) -> Vec<Payment> {
        self.state
            .lock()
            .expect("store lock")
            .payments
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::GeoPoint;

    fn session(id: &str, created_secs: i64) -> Session {
        let now = DateTime::from_timestamp(1_700_000_000 + created_secs, 0).unwrap();
        Session {
            id: id.to_string(),
            requester: "did:key:zReq".to_string(),
            state: SessionState::Requested,
            tier: Tier::Community,
            location: GeoPoint::new(49.2827, -123.1207),
            offered_to: None,
            offer_expires_at: None,
            holder: Holder::None,
            paging_humans: false,
            dispatch_claimed_by: None,
            dispatch_claim_expires_at: None,
            created_at: now,
            state_changed_at: now,
            close_reason: None,
        }
    }

    #[test]
    fn claim_skips_leased_rows_and_never_double_claims() {
        let store = MemStore::new();
        let now = DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        store.insert_session(session("s1", 0));
        store.insert_session(session("s2", 10));
        let first = store.claim_next_dispatch("w1", now, 30).unwrap();
        assert_eq!(first.id, "s1");
        // s1 is leased: the next claim SKIPS it (SKIP LOCKED) and takes s2
        let second = store.claim_next_dispatch("w2", now, 30).unwrap();
        assert_eq!(second.id, "s2");
        assert!(store.claim_next_dispatch("w3", now, 30).is_none());
        // after the lease dies, s1 is claimable again
        let later = now + chrono::Duration::seconds(31);
        assert_eq!(store.claim_next_dispatch("w3", later, 30).unwrap().id, "s1");
    }

    #[test]
    fn radius_matching_nearest_first_and_filtered() {
        let store = MemStore::new();
        let mk = |id: &str, lat: f64, lon: f64, approved: bool, duty: bool| Responder {
            id: id.to_string(),
            account: format!("did:key:{id}"),
            display_name: id.to_string(),
            vetting_status: if approved { VettingStatus::Approved } else { VettingStatus::Pending },
            on_duty: duty,
            location: GeoPoint::new(lat, lon),
            serves_community: true,
        };
        store.insert_responder(mk("near", 49.2830, -123.1210, true, true));
        store.insert_responder(mk("far", 49.2488, -122.9805, true, true));
        store.insert_responder(mk("pending", 49.2830, -123.1210, false, true));
        store.insert_responder(mk("offduty", 49.2830, -123.1210, true, false));
        let center = GeoPoint::new(49.2827, -123.1207);
        let within = store.responders_within(center, Some(5_000.0), true);
        assert_eq!(within.len(), 1);
        assert_eq!(within[0].0.id, "near");
        let global = store.responders_within(center, None, false);
        assert_eq!(global.len(), 2);
        assert_eq!(global[0].0.id, "near");
        assert_eq!(global[1].0.id, "far");
    }

    #[test]
    fn witness_log_is_append_ordered() {
        let store = MemStore::new();
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        assert_eq!(store.append("s", WitnessKind::SessionRequested, "a", serde_json::json!({}), now), 1);
        assert_eq!(store.append("s", WitnessKind::Closed, "a", serde_json::json!({}), now), 2);
        let entries = store.entries("s");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].kind, WitnessKind::Closed);
    }
}
