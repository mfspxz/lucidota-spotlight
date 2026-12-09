//! Core domain types for dispatch (SPEC v1 §1.4, v2 §4 hop-by-hop).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::geo::GeoPoint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Requested,
    Offered,
    Accepted,
    Live,
    Closed,
}

/// Cascade tier. 1 = community onsite, 2 = global human, 3 = AI teammate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Community,
    Global,
    AiTeammate,
}

impl Tier {
    pub fn next(self) -> Option<Tier> {
        match self {
            Tier::Community => Some(Tier::Global),
            Tier::Global => Some(Tier::AiTeammate),
            Tier::AiTeammate => None,
        }
    }
}

/// Who currently holds the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Holder {
    None,
    Human { responder_id: String },
    Ai,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    /// Requester's account id (a DID on the primary path).
    pub requester: String,
    pub state: SessionState,
    pub tier: Tier,
    pub location: GeoPoint,
    /// Responder the session is currently offered to, if any.
    pub offered_to: Option<String>,
    pub offer_expires_at: Option<DateTime<Utc>>,
    pub holder: Holder,
    /// True while the AI teammate holds the line and humans are paged.
    pub paging_humans: bool,
    /// Dispatch-claim lease (SKIP LOCKED analogue in the store).
    pub dispatch_claimed_by: Option<String>,
    pub dispatch_claim_expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub state_changed_at: DateTime<Utc>,
    pub close_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VettingStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Responder {
    pub id: String,
    /// Account id (DID) of the responder.
    pub account: String,
    pub display_name: String,
    pub vetting_status: VettingStatus,
    pub on_duty: bool,
    pub location: GeoPoint,
    /// Tier reach: community responders serve Tier 1 by radius; any
    /// approved on-duty responder can be offered Tier 2 (global).
    pub serves_community: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WitnessKind {
    SessionRequested,
    OfferMade,
    OfferExpired,
    TierEscalated,
    Accepted,
    WentLive,
    AiEngaged,
    AiMessage,
    HumanHandover,
    TextMessage,
    Transcript,
    RecordingNotice,
    Closed,
    PaymentCreated,
    ReviewOpened,
    ReviewResolved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WitnessEntry {
    pub seq: i64,
    pub session_id: String,
    pub kind: WitnessKind,
    /// Account id (DID / responder id / "system" / "ai-teammate").
    pub actor: String,
    pub body: serde_json::Value,
    pub at: DateTime<Utc>,
}

/// The exportable session record (SPEC v1 §2.3): contemporaneous,
/// append-only, complete.
#[derive(Debug, Clone, Serialize)]
pub struct SessionRecord {
    pub session: Session,
    pub entries: Vec<WitnessEntry>,
    pub exported_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Open,
    Resolved,
}

/// Cried Wolf review outcomes (SPEC v1 §2.4): conversation and
/// cooling-off, never fines, never denial during real danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ReviewOutcome {
    Conversation,
    CoolingOff { hours: u32 },
    NoAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewCase {
    pub id: String,
    pub session_id: String,
    pub requester: String,
    /// Pattern flags that opened the case (frequency, no-show, ...).
    pub flags: Vec<String>,
    pub status: ReviewStatus,
    pub outcome: Option<ReviewOutcome>,
    pub created_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payment {
    pub id: String,
    pub session_id: String,
    pub amount_cents: u32,
    pub currency: String,
    pub checkout_url: String,
    pub created_at: DateTime<Utc>,
}
