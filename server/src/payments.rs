//! Pay-what-you-could payments (SPEC v1 §3.1).
//!
//! HARD RULE, enforced here in code and not in prose: a checkout can
//! only be created for a CLOSED session — after the session, never
//! during. The amount is chosen by the caller (that is the model);
//! there is no price list in this module. Payments are never called
//! donations anywhere in this codebase (registered-charity tripwire,
//! SPEC v1 §3.1).

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::{Payment, SessionState};
use crate::store::{PaymentStore, SessionStore};

#[derive(Debug, Clone)]
pub struct CheckoutRequest {
    pub session_id: String,
    pub amount_cents: u32,
    pub currency: String,
}

#[derive(Debug, Clone)]
pub struct Checkout {
    pub id: String,
    pub url: String,
}

/// Payment gateway seam. Production adapter: Stripe Checkout
/// (variable-amount). The live Stripe integration is a swap point
/// behind this trait.
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    async fn create_checkout(&self, req: &CheckoutRequest) -> Result<Checkout, PaymentError>;
}

#[derive(Debug, thiserror::Error)]
pub enum PaymentError {
    #[error("session not found")]
    SessionNotFound,
    #[error("payment can only be created for a closed session (pay after, never during)")]
    SessionNotClosed,
    #[error("amount must be greater than zero")]
    ZeroAmount,
    #[error("gateway error: {0}")]
    Gateway(String),
}

/// Deterministic fake gateway for tests.
pub struct FakeGateway {
    pub calls: std::sync::Mutex<Vec<CheckoutRequest>>,
}

impl Default for FakeGateway {
    fn default() -> Self {
        FakeGateway { calls: std::sync::Mutex::new(vec![]) }
    }
}

#[async_trait]
impl PaymentGateway for FakeGateway {
    fn adapter_name(&self) -> &'static str {
        "fake-gateway (production: Stripe Checkout)"
    }
    async fn create_checkout(&self, req: &CheckoutRequest) -> Result<Checkout, PaymentError> {
        self.calls.lock().expect("fake gateway lock").push(req.clone());
        let id = crate::id::new_id("chk");
        Ok(Checkout { url: format!("https://checkout.example.test/{id}"), id })
    }
}

/// Create a pay-what-you-could checkout for a session. This is the ONLY
/// entry point, and it refuses unless the session is Closed.
pub async fn create_payment(
    store: &crate::store::MemStore,
    gateway: &dyn PaymentGateway,
    session_id: &str,
    amount_cents: u32,
    now: DateTime<Utc>,
) -> Result<Payment, PaymentError> {
    if amount_cents == 0 {
        return Err(PaymentError::ZeroAmount);
    }
    let session = store.get_session(session_id).ok_or(PaymentError::SessionNotFound)?;
    if session.state != SessionState::Closed {
        return Err(PaymentError::SessionNotClosed);
    }
    let req = CheckoutRequest { session_id: session_id.to_string(), amount_cents, currency: "cad".to_string() };
    let checkout = gateway.create_checkout(&req).await?;
    let payment = Payment {
        id: checkout.id,
        session_id: session_id.to_string(),
        amount_cents,
        currency: "cad".to_string(),
        checkout_url: checkout.url,
        created_at: now,
    };
    store.insert_payment(payment.clone());
    use crate::domain::WitnessKind;
    use crate::store::WitnessLog;
    store.append(session_id, WitnessKind::PaymentCreated, "system", serde_json::json!({}), now);
    Ok(payment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::*;
    use crate::geo::GeoPoint;
    use crate::store::MemStore;

    fn session(state: SessionState) -> Session {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        Session {
            id: "ses_test".to_string(),
            requester: "did:key:req".to_string(),
            state,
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

    #[tokio::test]
    async fn payment_refused_until_session_closes_then_created() {
        let store = MemStore::new();
        let gateway = FakeGateway::default();
        let now = DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        store.insert_session(session(SessionState::Live));
        let err = create_payment(&store, &gateway, "ses_test", 500, now).await;
        assert!(matches!(err, Err(PaymentError::SessionNotClosed)));
        assert_eq!(gateway.calls.lock().unwrap().len(), 0);

        store.update_session(session(SessionState::Closed));
        let payment = create_payment(&store, &gateway, "ses_test", 500, now).await.unwrap();
        assert_eq!(payment.amount_cents, 500);
        assert_eq!(payment.currency, "cad");
        assert_eq!(store.payments_for_session("ses_test").len(), 1);
    }

    #[tokio::test]
    async fn zero_amount_and_missing_session_rejected() {
        let store = MemStore::new();
        let gateway = FakeGateway::default();
        let now = DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        assert!(matches!(
            create_payment(&store, &gateway, "nope", 500, now).await,
            Err(PaymentError::SessionNotFound)
        ));
        store.insert_session(session(SessionState::Closed));
        assert!(matches!(
            create_payment(&store, &gateway, "ses_test", 0, now).await,
            Err(PaymentError::ZeroAmount)
        ));
    }
}
