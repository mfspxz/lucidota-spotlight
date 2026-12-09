//! DID-based identity (primary signup path, Addendum 2 + DID research pins).
//!
//! TIERED MODEL (the research's central finding):
//!   * Signup itself is DEVICE TIER ONLY: the device generates an Ed25519
//!     keypair and a `did:key`; the server never sees a private key; no
//!     password, no email, no form. A synced passkey is the second
//!     authenticator and the recovery path.
//!   * Personhood and age are STEP-UP attestations bound to the DID
//!     later — never gates on the first press. Session issuance needs
//!     DID + signature proof only; step-up verification is independent.
//!
//! DID method: `did:key` primary (hand-rolled Ed25519 multicodec
//! verification — SpruceID `ssi` 0.12.0 is the maintained route but is
//! NOT in the local offline registry; substitution recorded in
//! LANE-REPORT). `did:jwk` is the named alternate behind the same
//! resolution seam. Selective disclosure pin for production credentials:
//! SD-JWT VC (RFC 9901 family); BBS is pre-standard and not built on.
//!
//! WORLD ID IS 4.0 (shipped Apr 2026): verification runs against
//! `POST https://developer.world.org/api/v4/verify/{rp_id}`. In 4.0,
//! nullifiers are ONE-TIME-USE (the registry stores them; replay =
//! reject) and `session_id` is the persistent link. Credentials ladder:
//! Proof of Presence/Selfie → Proof of Attributes–Passport (NFC) →
//! Identity Check `minimum_age` (the only World 18+ path) → Orb Proof
//! of Human (strongest; NO Canadian Orb location could be confirmed —
//! this build treats Orb as unavailable in Canada).
//!
//! AGE REALITY: neither Apple Declared Age Range nor Google Play Age
//! Signals is callable from a PWA (and Google's returns null where not
//! legally required — the modal Canadian case). The age step-up
//! therefore accepts exactly three sources: World Identity Check
//! `minimum_age` claims, wallet-presented `age_over_18` (OpenID4VP
//! shape), and a declared-age tier explicitly labelled UNVERIFIED in
//! the data model. No OS API is modelled as available.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::SessionTokenIssuer;

// ---------------------------------------------------------------- DID ---

#[derive(Debug, thiserror::Error)]
pub enum DidError {
    #[error("not a did:key identifier")]
    NotDidKey,
    #[error("did:key payload is not base58btc multibase")]
    NotBase58Btc,
    #[error("did:key payload is not an ed25519 public key (multicodec 0xed01)")]
    NotEd25519,
    #[error("did:key payload has wrong length")]
    BadLength,
}

/// A `did:key` Ed25519 identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Did(pub String);

impl Did {
    /// Resolve a `did:key` DID to its Ed25519 verifying key.
    /// Format: `did:key:z<base58btc(0xed 0x01 || 32-byte key)>`.
    pub fn resolve_key(&self) -> Result<VerifyingKey, DidError> {
        let rest = self.0.strip_prefix("did:key:").ok_or(DidError::NotDidKey)?;
        let encoded = rest.strip_prefix('z').ok_or(DidError::NotBase58Btc)?;
        let bytes = bs58::decode(encoded).into_vec().map_err(|_| DidError::BadLength)?;
        if bytes.len() != 34 {
            return Err(DidError::BadLength);
        }
        if bytes[0] != 0xed || bytes[1] != 0x01 {
            return Err(DidError::NotEd25519);
        }
        let key_bytes: [u8; 32] = bytes[2..].try_into().map_err(|_| DidError::BadLength)?;
        VerifyingKey::from_bytes(&key_bytes).map_err(|_| DidError::NotEd25519)
    }

    /// Build the DID for a verifying key (device-side helper; used in tests).
    pub fn from_key(key: &VerifyingKey) -> Did {
        let mut payload = vec![0xed, 0x01];
        payload.extend_from_slice(key.as_bytes());
        Did(format!("did:key:z{}", bs58::encode(payload).into_string()))
    }
}

// ---------------------------------------------------------- challenges ---

#[derive(Debug, thiserror::Error)]
pub enum ChallengeError {
    #[error("unknown or already-consumed challenge")]
    UnknownChallenge,
    #[error("challenge expired")]
    Expired,
    #[error("signature does not verify for this DID")]
    BadSignature,
    #[error("DID is not registered")]
    NotRegistered,
    #[error("this DID key has been revoked (recovered onto a new device)")]
    KeyRevoked,
    #[error(transparent)]
    Did(#[from] DidError),
}

struct Challenge {
    did: Did,
    expires_at: i64,
    consumed: bool,
}

/// Issues and verifies one-time signature challenges.
pub struct ChallengeService {
    challenges: Mutex<HashMap<String, Challenge>>,
    ttl_secs: i64,
    counter: std::sync::atomic::AtomicU64,
}

impl ChallengeService {
    pub fn new(ttl_secs: i64) -> Self {
        ChallengeService {
            challenges: Mutex::new(HashMap::new()),
            ttl_secs,
            counter: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Issue a challenge nonce for `did`. The device signs the nonce's
    /// UTF-8 bytes with its Ed25519 private key.
    pub fn issue(&self, did: &Did, now_unix: i64) -> String {
        let n = self.counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut hasher = Sha256::new();
        hasher.update(did.0.as_bytes());
        hasher.update(n.to_be_bytes());
        hasher.update(now_unix.to_be_bytes());
        let nonce = URL_SAFE_NO_PAD.encode(hasher.finalize());
        self.challenges.lock().expect("challenge lock").insert(
            nonce.clone(),
            Challenge { did: did.clone(), expires_at: now_unix + self.ttl_secs, consumed: false },
        );
        nonce
    }

    /// Verify `signature_b64` (base64url, over the nonce bytes) for the
    /// DID the challenge was issued to. A challenge can never be replayed.
    pub fn verify(
        &self,
        nonce: &str,
        signature_b64: &str,
        now_unix: i64,
    ) -> Result<Did, ChallengeError> {
        let mut map = self.challenges.lock().expect("challenge lock");
        let challenge = map.get_mut(nonce).ok_or(ChallengeError::UnknownChallenge)?;
        if challenge.consumed {
            return Err(ChallengeError::UnknownChallenge);
        }
        if challenge.expires_at < now_unix {
            challenge.consumed = true;
            return Err(ChallengeError::Expired);
        }
        let key = challenge.did.resolve_key()?;
        let sig_bytes = URL_SAFE_NO_PAD.decode(signature_b64).map_err(|_| ChallengeError::BadSignature)?;
        let sig = Signature::from_slice(&sig_bytes).map_err(|_| ChallengeError::BadSignature)?;
        key.verify(nonce.as_bytes(), &sig).map_err(|_| ChallengeError::BadSignature)?;
        challenge.consumed = true;
        Ok(challenge.did.clone())
    }
}

// --------------------------------------------------------- attestations ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttestationKind {
    Age,
    Human,
}

/// How an age claim was established. Stored on the account; the
/// `DeclaredUnverified` label is part of the data model, not a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeTier {
    /// World Identity Check `minimum_age` claim (the only World 18+ path).
    WorldIdentityCheck,
    /// Wallet-presented `age_over_18`, OpenID4VP shape.
    WalletPresented,
    /// Self-declared age. UNVERIFIED — the label travels with the data.
    DeclaredUnverified,
}

/// A Verifiable-Credential-shaped claim, as presented by the client.
/// `proof` is the issuer's Ed25519 signature (base64url) over
/// [`Attestation::canonical_payload`]. (Production credential format pin:
/// SD-JWT VC, RFC 9901 family — see module docs.)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attestation {
    pub issuer: String,
    pub subject: String, // DID
    pub kind: AttestationKind,
    /// Age attestations only: the ONLY age fact the server ever learns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
    /// Human attestations (World ID 4.0) only: ONE-TIME-USE nullifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nullifier: Option<String>,
    /// World ID 4.0 only: the persistent session link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_session_id: Option<String>,
    pub expires_at: i64,
    pub proof: String,
}

impl Attestation {
    pub fn canonical_payload(&self) -> String {
        format!(
            "{:?}|{}|{}|{}|{}|{}",
            self.kind,
            self.issuer,
            self.subject,
            self.adult.map(|a| a.to_string()).unwrap_or_default(),
            self.nullifier.clone().unwrap_or_default(),
            self.expires_at
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonhoodTier {
    /// World ID Orb Proof of Human (strongest). Assumed UNAVAILABLE in
    /// Canada for this build (no Canadian Orb location confirmed).
    Orb,
    /// World ID Proof of Attributes–Passport (NFC, one-per-document).
    Passport,
    /// World ID Proof of Presence / Selfie (seconds; medium assurance;
    /// no strict 1-person-1-account guarantee).
    Presence,
    /// Device attestation (Play Integrity / App Attest class): proves a
    /// genuine device/app, NOT a unique human.
    Device,
}

#[derive(Debug, Clone)]
pub struct VerifiedAttestation {
    pub subject: Did,
    pub kind: AttestationKind,
    pub adult: Option<bool>,
    pub age_tier: Option<AgeTier>,
    pub nullifier: Option<String>,
    pub world_session_id: Option<String>,
    pub tier: Option<PersonhoodTier>,
}

#[derive(Debug, thiserror::Error)]
pub enum AttestationError {
    #[error("attestation kind does not match this verifier")]
    WrongKind,
    #[error("issuer signature does not verify")]
    BadProof,
    #[error("attestation expired")]
    Expired,
    #[error("attestation is malformed: {0}")]
    Malformed(&'static str),
    #[error("attestation does not assert adult status")]
    NotAdult,
    #[error("personhood attestation carries no nullifier")]
    MissingNullifier,
}

pub trait AttestationVerifier: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError>;
}

fn verify_issuer_sig(issuer_key: &VerifyingKey, att: &Attestation) -> Result<(), AttestationError> {
    let sig_bytes = URL_SAFE_NO_PAD.decode(&att.proof).map_err(|_| AttestationError::BadProof)?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|_| AttestationError::BadProof)?;
    issuer_key
        .verify(att.canonical_payload().as_bytes(), &sig)
        .map_err(|_| AttestationError::BadProof)
}

fn check_common(att: &Attestation, kind: AttestationKind, now_unix: i64) -> Result<Did, AttestationError> {
    if att.kind != kind {
        return Err(AttestationError::WrongKind);
    }
    if att.expires_at < now_unix {
        return Err(AttestationError::Expired);
    }
    Ok(Did(att.subject.clone()))
}

/// World ID 4.0 personhood adapter (primary). Production verification
/// runs against `POST https://developer.world.org/api/v4/verify/{rp_id}`;
/// this adapter verifies the resulting credential's issuer signature
/// and enforces the 4.0 shape: a ONE-TIME-USE nullifier (registry-side
/// replay rejection) and a persistent `session_id` link.
pub struct WorldIdShapedVerifier {
    issuer_key: VerifyingKey,
    tier: PersonhoodTier,
}

impl WorldIdShapedVerifier {
    pub fn new(issuer_key: VerifyingKey, tier: PersonhoodTier) -> Self {
        WorldIdShapedVerifier { issuer_key, tier }
    }
}

impl AttestationVerifier for WorldIdShapedVerifier {
    fn adapter_name(&self) -> &'static str {
        "world-id-4.0-shaped (primary personhood)"
    }
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError> {
        let subject = check_common(att, AttestationKind::Human, now_unix)?;
        verify_issuer_sig(&self.issuer_key, att)?;
        let nullifier = att
            .nullifier
            .clone()
            .filter(|n| !n.is_empty())
            .ok_or(AttestationError::MissingNullifier)?;
        Ok(VerifiedAttestation {
            subject,
            kind: att.kind,
            adult: None,
            age_tier: None,
            nullifier: Some(nullifier),
            world_session_id: att.world_session_id.clone(),
            tier: Some(self.tier),
        })
    }
}

/// Fallback personhood tier: device attestation (Play Integrity / App
/// Attest class). Uniqueness is per-device at best; the registry records
/// the weaker tier on the account.
pub struct DeviceAttestationVerifier {
    issuer_key: VerifyingKey,
}

impl DeviceAttestationVerifier {
    pub fn new(issuer_key: VerifyingKey) -> Self {
        DeviceAttestationVerifier { issuer_key }
    }
}

impl AttestationVerifier for DeviceAttestationVerifier {
    fn adapter_name(&self) -> &'static str {
        "device-attestation (fallback personhood tier)"
    }
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError> {
        let subject = check_common(att, AttestationKind::Human, now_unix)?;
        verify_issuer_sig(&self.issuer_key, att)?;
        Ok(VerifiedAttestation {
            subject,
            kind: att.kind,
            adult: None,
            age_tier: None,
            nullifier: att.nullifier.clone(),
            world_session_id: None,
            tier: Some(PersonhoodTier::Device),
        })
    }
}

/// Age step-up via World Identity Check `minimum_age` — the only World
/// 18+ path. Verifies the issuer signature and `adult: true`.
pub struct WorldAgeVerifier {
    issuer_key: VerifyingKey,
}

impl WorldAgeVerifier {
    pub fn new(issuer_key: VerifyingKey) -> Self {
        WorldAgeVerifier { issuer_key }
    }
}

impl AttestationVerifier for WorldAgeVerifier {
    fn adapter_name(&self) -> &'static str {
        "age: world identity check minimum_age"
    }
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError> {
        let subject = check_common(att, AttestationKind::Age, now_unix)?;
        verify_issuer_sig(&self.issuer_key, att)?;
        require_adult(att)?;
        Ok(VerifiedAttestation {
            subject,
            kind: att.kind,
            adult: Some(true),
            age_tier: Some(AgeTier::WorldIdentityCheck),
            nullifier: None,
            world_session_id: att.world_session_id.clone(),
            tier: None,
        })
    }
}

/// Age step-up via a wallet-presented `age_over_18` claim (OpenID4VP
/// shape): the wallet's issuer signature is verified; the server learns
/// the boolean and nothing else.
pub struct WalletAgeVerifier {
    issuer_key: VerifyingKey,
}

impl WalletAgeVerifier {
    pub fn new(issuer_key: VerifyingKey) -> Self {
        WalletAgeVerifier { issuer_key }
    }
}

impl AttestationVerifier for WalletAgeVerifier {
    fn adapter_name(&self) -> &'static str {
        "age: wallet-presented age_over_18 (OpenID4VP shape)"
    }
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError> {
        let subject = check_common(att, AttestationKind::Age, now_unix)?;
        verify_issuer_sig(&self.issuer_key, att)?;
        require_adult(att)?;
        Ok(VerifiedAttestation {
            subject,
            kind: att.kind,
            adult: Some(true),
            age_tier: Some(AgeTier::WalletPresented),
            nullifier: None,
            world_session_id: None,
            tier: None,
        })
    }
}

/// Declared-age tier: a self-declaration with NO issuer proof. Accepted
/// only so the account can carry the claim — stamped
/// [`AgeTier::DeclaredUnverified`] in the data model wherever it lands.
pub struct DeclaredAgeVerifier;

impl AttestationVerifier for DeclaredAgeVerifier {
    fn adapter_name(&self) -> &'static str {
        "age: declared (UNVERIFIED tier)"
    }
    fn verify(&self, att: &Attestation, now_unix: i64) -> Result<VerifiedAttestation, AttestationError> {
        let subject = check_common(att, AttestationKind::Age, now_unix)?;
        require_adult(att)?;
        Ok(VerifiedAttestation {
            subject,
            kind: att.kind,
            adult: Some(true),
            age_tier: Some(AgeTier::DeclaredUnverified),
            nullifier: None,
            world_session_id: None,
            tier: None,
        })
    }
}

fn require_adult(att: &Attestation) -> Result<(), AttestationError> {
    match att.adult {
        Some(true) => Ok(()),
        Some(false) => Err(AttestationError::NotAdult),
        None => Err(AttestationError::Malformed("age attestation without adult flag")),
    }
}

// ------------------------------------------------------------- passkeys ---

/// Synced-passkey verification seam: the second authenticator and the
/// recovery authoriser. Production: WebAuthn assertion verification
/// against the registered credential public key. Dev/test shape below
/// checks a shared-secret digest so the recovery flow is exercised
/// end-to-end; the trait is the swap point.
pub trait PasskeyVerifier: Send + Sync {
    fn verify_assertion(&self, account: &Account, credential_id: &str, assertion: &str) -> bool;
}

/// DEV/TEST passkey verifier: the account stores the SHA-256 hex of a
/// test secret; an assertion presenting the secret verifies. Stands in
/// for WebAuthn — never deploy this shape.
pub struct TestPasskeyVerifier;

impl PasskeyVerifier for TestPasskeyVerifier {
    fn verify_assertion(&self, account: &Account, credential_id: &str, assertion: &str) -> bool {
        let Some(stored) = &account.passkey_test_digest else {
            return false;
        };
        if account.passkey_credential_id.as_deref() != Some(credential_id) {
            return false;
        }
        let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(assertion.as_bytes()));
        &digest == stored
    }
}

// ------------------------------------------------------------- registry ---

#[derive(Debug, Clone, Serialize)]
pub struct Account {
    /// The account's CURRENT device DID. Recovery replaces it.
    pub did: Did,
    /// Device DIDs revoked by recovery. They can never authenticate again.
    pub revoked_dids: Vec<Did>,
    /// Age step-up state: `None` until a step-up lands. `adult` is only
    /// ever the boolean; `age_tier` records how it was established,
    /// including the UNVERIFIED declared tier.
    pub adult: Option<bool>,
    pub age_tier: Option<AgeTier>,
    /// Personhood step-up state.
    pub personhood_tier: Option<PersonhoodTier>,
    pub nullifier: Option<String>,
    pub world_session_id: Option<String>,
    /// Synced passkey (second authenticator / recovery authoriser).
    pub passkey_credential_id: Option<String>,
    /// DEV/TEST ONLY: digest standing in for the passkey credential
    /// public key (see [`TestPasskeyVerifier`]).
    #[serde(skip)]
    pub passkey_test_digest: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("attestation subject does not match the account DID")]
    SubjectMismatch,
    #[error("this human is already registered (nullifier replay)")]
    NullifierReplay,
    #[error("account already exists for this DID")]
    AlreadyRegistered,
    #[error("no account for this DID")]
    NotRegistered,
    #[error("passkey assertion does not verify")]
    BadPasskey,
    #[error("new DID is already bound to an account")]
    DidTaken,
}

/// DID → account registry. In-memory here; the Postgres shape is in
/// migrations (`accounts` table, `human_nullifier` UNIQUE,
/// `revoked_dids` array).
pub struct Registry {
    accounts: Mutex<HashMap<Did, Account>>,
    nullifiers: Mutex<HashSet<String>>,
}

impl Registry {
    pub fn new() -> Self {
        Registry { accounts: Mutex::new(HashMap::new()), nullifiers: Mutex::new(HashSet::new()) }
    }

    /// DEVICE-TIER SIGNUP: DID only. No attestation is asked for, none
    /// is recorded. Attestations arrive later as step-ups.
    pub fn register_device(&self, did: &Did, now_unix: i64) -> Result<Account, RegistryError> {
        let mut accounts = self.accounts.lock().expect("registry lock");
        if accounts.contains_key(did) {
            return Err(RegistryError::AlreadyRegistered);
        }
        let account = Account {
            did: did.clone(),
            revoked_dids: vec![],
            adult: None,
            age_tier: None,
            personhood_tier: None,
            nullifier: None,
            world_session_id: None,
            passkey_credential_id: None,
            passkey_test_digest: None,
            created_at: now_unix,
        };
        accounts.insert(did.clone(), account.clone());
        Ok(account)
    }

    /// Attach the synced passkey (second authenticator) to an account.
    pub fn attach_passkey(
        &self,
        did: &Did,
        credential_id: &str,
        test_digest: Option<String>,
    ) -> Result<Account, RegistryError> {
        let mut accounts = self.accounts.lock().expect("registry lock");
        let account = accounts.get_mut(did).ok_or(RegistryError::NotRegistered)?;
        account.passkey_credential_id = Some(credential_id.to_string());
        account.passkey_test_digest = test_digest;
        Ok(account.clone())
    }

    /// AGE STEP-UP: independent of signup and of personhood. Accepts any
    /// of the three age sources; the tier is stored with the claim.
    pub fn step_up_age(&self, verified: &VerifiedAttestation) -> Result<Account, RegistryError> {
        let mut accounts = self.accounts.lock().expect("registry lock");
        let account = accounts.get_mut(&verified.subject).ok_or(RegistryError::NotRegistered)?;
        account.adult = verified.adult;
        account.age_tier = verified.age_tier;
        Ok(account.clone())
    }

    /// PERSONHOOD STEP-UP: independent of signup and of age. World ID
    /// 4.0 nullifiers are one-time-use: a nullifier seen before is a
    /// replay and is rejected, whoever presents it.
    pub fn step_up_personhood(&self, verified: &VerifiedAttestation) -> Result<Account, RegistryError> {
        if let Some(n) = &verified.nullifier {
            let mut nullifiers = self.nullifiers.lock().expect("nullifier lock");
            if !nullifiers.insert(n.clone()) {
                return Err(RegistryError::NullifierReplay);
            }
        }
        let mut accounts = self.accounts.lock().expect("registry lock");
        let account = accounts.get_mut(&verified.subject).ok_or(RegistryError::NotRegistered)?;
        account.personhood_tier = verified.tier;
        account.nullifier = verified.nullifier.clone();
        account.world_session_id = verified.world_session_id.clone();
        Ok(account.clone())
    }

    /// RECOVERY (synced-passkey pattern): a valid passkey assertion
    /// authorises registering a NEW device DID under the same account.
    /// The old DID is revoked in the registry and can never authenticate
    /// again. Step-ups (age, personhood, nullifier) carry over — they
    /// belong to the human, not the handset.
    pub fn recover_with_passkey(
        &self,
        old_did: &Did,
        new_did: &Did,
        credential_id: &str,
        assertion: &str,
        passkeys: &dyn PasskeyVerifier,
    ) -> Result<Account, RegistryError> {
        let mut accounts = self.accounts.lock().expect("registry lock");
        if accounts.contains_key(new_did) {
            return Err(RegistryError::DidTaken);
        }
        let mut account = accounts.remove(old_did).ok_or(RegistryError::NotRegistered)?;
        if !passkeys.verify_assertion(&account, credential_id, assertion) {
            accounts.insert(old_did.clone(), account);
            return Err(RegistryError::BadPasskey);
        }
        account.revoked_dids.push(old_did.clone());
        account.did = new_did.clone();
        accounts.insert(new_did.clone(), account.clone());
        Ok(account)
    }

    pub fn get(&self, did: &Did) -> Option<Account> {
        self.accounts.lock().expect("registry lock").get(did).cloned()
    }

    pub fn is_revoked(&self, did: &Did) -> bool {
        self.accounts
            .lock()
            .expect("registry lock")
            .values()
            .any(|a| a.revoked_dids.contains(did))
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

// -------------------------------------------------------------- service ---

/// The identity service: DID challenges + registry + session issuance.
pub struct IdentityService {
    pub challenges: ChallengeService,
    pub registry: Registry,
    pub issuer: SessionTokenIssuer,
}

impl IdentityService {
    pub fn new(issuer: SessionTokenIssuer) -> Self {
        IdentityService { challenges: ChallengeService::new(300), registry: Registry::new(), issuer }
    }

    /// Prove key possession and receive a session token. DID + signature
    /// only — attestations are step-ups and are NOT consulted here.
    pub fn authenticate(&self, nonce: &str, signature_b64: &str, now_unix: i64) -> Result<String, ChallengeError> {
        let did = self.challenges.verify(nonce, signature_b64, now_unix)?;
        if self.registry.is_revoked(&did) {
            return Err(ChallengeError::KeyRevoked);
        }
        if self.registry.get(&did).is_none() {
            return Err(ChallengeError::NotRegistered);
        }
        Ok(self.issuer.issue(&did.0, vec![], now_unix))
    }
}

#[cfg(test)]
pub mod test_issuers {
    //! Genuinely-signing fake issuers for tests: credentials they mint
    //! are verified by the real verification path above.
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    pub fn issuer_keypair(seed: u8) -> (SigningKey, VerifyingKey) {
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let vk = sk.verifying_key();
        (sk, vk)
    }

    pub fn sign_attestation(sk: &SigningKey, mut att: Attestation) -> Attestation {
        let sig = sk.sign(att.canonical_payload().as_bytes());
        att.proof = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        att
    }

    pub fn age_attestation(issuer: &str, subject: &Did, adult: bool, expires_at: i64) -> Attestation {
        Attestation {
            issuer: issuer.to_string(),
            subject: subject.0.clone(),
            kind: AttestationKind::Age,
            adult: Some(adult),
            nullifier: None,
            world_session_id: None,
            expires_at,
            proof: String::new(),
        }
    }

    pub fn human_attestation(
        issuer: &str,
        subject: &Did,
        nullifier: Option<&str>,
        expires_at: i64,
    ) -> Attestation {
        Attestation {
            issuer: issuer.to_string(),
            subject: subject.0.clone(),
            kind: AttestationKind::Human,
            adult: None,
            nullifier: nullifier.map(|n| n.to_string()),
            world_session_id: Some("world-session-1".to_string()),
            expires_at,
            proof: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_issuers::*;
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn device(seed: u8) -> (SigningKey, Did) {
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let did = Did::from_key(&sk.verifying_key());
        (sk, did)
    }

    fn sign_nonce(sk: &SigningKey, nonce: &str) -> String {
        URL_SAFE_NO_PAD.encode(sk.sign(nonce.as_bytes()).to_bytes())
    }

    #[test]
    fn did_key_round_trip() {
        let (_, did) = device(7);
        let key = did.resolve_key().unwrap();
        assert_eq!(Did::from_key(&key), did);
        assert!(Did("did:web:example.com".to_string()).resolve_key().is_err());
        assert!(Did("did:key:z123".to_string()).resolve_key().is_err());
    }

    #[test]
    fn signup_is_device_tier_only_and_session_issues_from_did_alone() {
        let (sk, did) = device(9);
        let svc = IdentityService::new(SessionTokenIssuer::new("sess-key", 3600));
        // No attestations anywhere: signup + session issuance still work.
        let account = svc.registry.register_device(&did, 1_000).unwrap();
        assert_eq!(account.adult, None);
        assert_eq!(account.personhood_tier, None);
        let nonce = svc.challenges.issue(&did, 1_000);
        let token = svc.authenticate(&nonce, &sign_nonce(&sk, &nonce), 1_001).unwrap();
        assert!(!token.is_empty());
        // challenge replay fails
        assert!(svc.authenticate(&nonce, &sign_nonce(&sk, &nonce), 1_002).is_err());
        // wrong key fails
        let (sk2, _) = device(10);
        let nonce2 = svc.challenges.issue(&did, 1_000);
        assert!(matches!(
            svc.authenticate(&nonce2, &sign_nonce(&sk2, &nonce2), 1_001),
            Err(ChallengeError::BadSignature)
        ));
        // unregistered DID cannot authenticate even with a valid signature
        let (sk3, did3) = device(12);
        let nonce3 = svc.challenges.issue(&did3, 1_000);
        assert!(matches!(
            svc.authenticate(&nonce3, &sign_nonce(&sk3, &nonce3), 1_000),
            Err(ChallengeError::NotRegistered)
        ));
    }

    #[test]
    fn age_step_up_accepts_three_sources_and_rejects_bad_ones() {
        let (_, did) = device(11);
        let registry = Registry::new();
        registry.register_device(&did, 1_000).unwrap();

        // (1) World Identity Check minimum_age
        let (wsk, wvk) = issuer_keypair(31);
        let world = WorldAgeVerifier::new(wvk);
        let att = sign_attestation(&wsk, age_attestation("world", &did, true, 9_999));
        let verified = world.verify(&att, 1_000).unwrap();
        assert_eq!(verified.age_tier, Some(AgeTier::WorldIdentityCheck));
        let account = registry.step_up_age(&verified).unwrap();
        assert_eq!(account.age_tier, Some(AgeTier::WorldIdentityCheck));

        // (2) wallet-presented age_over_18
        let (ksk, kvk) = issuer_keypair(33);
        let wallet = WalletAgeVerifier::new(kvk);
        let att = sign_attestation(&ksk, age_attestation("wallet", &did, true, 9_999));
        let verified = wallet.verify(&att, 1_000).unwrap();
        assert_eq!(verified.age_tier, Some(AgeTier::WalletPresented));

        // (3) declared — accepted but stamped UNVERIFIED
        let declared = DeclaredAgeVerifier;
        let att = age_attestation("self", &did, true, 9_999);
        let verified = declared.verify(&att, 1_000).unwrap();
        assert_eq!(verified.age_tier, Some(AgeTier::DeclaredUnverified));
        let account = registry.step_up_age(&verified).unwrap();
        assert_eq!(account.age_tier, Some(AgeTier::DeclaredUnverified));

        // under-age rejected by every verifying source
        let under = sign_attestation(&wsk, age_attestation("world", &did, false, 9_999));
        assert!(matches!(world.verify(&under, 1_000), Err(AttestationError::NotAdult)));
        // malformed (no adult flag) rejected
        let mut malformed = age_attestation("world", &did, true, 9_999);
        malformed.adult = None;
        let malformed = sign_attestation(&wsk, malformed);
        assert!(matches!(world.verify(&malformed, 1_000), Err(AttestationError::Malformed(_))));
        // expired rejected
        let expired = sign_attestation(&wsk, age_attestation("world", &did, true, 500));
        assert!(matches!(world.verify(&expired, 1_000), Err(AttestationError::Expired)));
        // forged issuer signature rejected
        let (osk, _) = issuer_keypair(34);
        let forged = sign_attestation(&osk, age_attestation("world", &did, true, 9_999));
        assert!(matches!(world.verify(&forged, 1_000), Err(AttestationError::BadProof)));
    }

    #[test]
    fn personhood_nullifier_replay_rejected() {
        let (_, did_a) = device(41);
        let (_, did_b) = device(42);
        let (hsk, hvk) = issuer_keypair(52);
        let registry = Registry::new();
        registry.register_device(&did_a, 1_000).unwrap();
        registry.register_device(&did_b, 1_000).unwrap();
        let step_up = |did: &Did, nullifier: &str| {
            let v = WorldIdShapedVerifier::new(hvk, PersonhoodTier::Passport)
                .verify(&sign_attestation(&hsk, human_attestation("world", did, Some(nullifier), 9_999)), 1_000)
                .unwrap();
            registry.step_up_personhood(&v)
        };
        let account = step_up(&did_a, "one-time-nullifier").unwrap();
        assert_eq!(account.personhood_tier, Some(PersonhoodTier::Passport));
        assert_eq!(account.world_session_id.as_deref(), Some("world-session-1"));
        // World ID 4.0 nullifiers are one-time-use: same human, new DID = replay
        assert!(matches!(step_up(&did_b, "one-time-nullifier"), Err(RegistryError::NullifierReplay)));
        // a different human is fine
        step_up(&did_b, "other-human").unwrap();
    }

    #[test]
    fn passkey_recovery_rotates_did_and_revokes_old_key() {
        let (old_sk, old_did) = device(71);
        let (new_sk, new_did) = device(72);
        let svc = IdentityService::new(SessionTokenIssuer::new("sess-key", 3600));
        svc.registry.register_device(&old_did, 1_000).unwrap();
        let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(b"passkey-test-secret"));
        svc.registry.attach_passkey(&old_did, "cred-1", Some(digest)).unwrap();

        // wrong passkey assertion: refused, nothing changes
        assert!(matches!(
            svc.registry.recover_with_passkey(&old_did, &new_did, "cred-1", "wrong", &TestPasskeyVerifier),
            Err(RegistryError::BadPasskey)
        ));
        // correct assertion: new DID bound, old DID revoked
        let account = svc
            .registry
            .recover_with_passkey(&old_did, &new_did, "cred-1", "passkey-test-secret", &TestPasskeyVerifier)
            .unwrap();
        assert_eq!(account.did, new_did);
        assert!(account.revoked_dids.contains(&old_did));
        // old key can no longer authenticate
        let nonce = svc.challenges.issue(&old_did, 1_000);
        assert!(matches!(
            svc.authenticate(&nonce, &sign_nonce(&old_sk, &nonce), 1_000),
            Err(ChallengeError::KeyRevoked)
        ));
        // new key can
        let nonce = svc.challenges.issue(&new_did, 1_000);
        assert!(svc.authenticate(&nonce, &sign_nonce(&new_sk, &nonce), 1_000).is_ok());
    }
}
