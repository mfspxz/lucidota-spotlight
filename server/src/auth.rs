//! Authentication seam.
//!
//! Primary identity path (operator order, Addendum 2): DID-based signup —
//! see [`crate::identity`]. After a DID challenge succeeds, the identity
//! service issues a session token through [`SessionTokenIssuer`]; requests
//! are authenticated by verifying that token behind the [`TokenVerifier`]
//! trait.
//!
//! Alternate adapter: the OTP/phone fallback, shaped for **Logto**
//! (MPL-2.0) per the FOSS re-pin — Logto is the only FOSS candidate with
//! native first-class phone/OTP sign-in (generic HTTP SMS connector).
//! [`LogtoShapedVerifier`] verifies Logto-shaped OIDC claims (`sub`,
//! `phone_number`, `exp`). In dev/test it verifies HS256 tokens with a
//! test key. PRODUCTION SWAP POINT, not implemented and not faked: real
//! Logto access tokens are RS256, verified against the Logto instance's
//! JWKS with `iss`/`aud` checks. The swap is local to this module.
//! (Firebase-shaped claims remain compatible through the same trait;
//! Firebase itself was rejected in the re-pin — SMS is Blaze-gated.)

use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Claims {
    /// Subject: a DID for the primary path, a Firebase uid for the alternate.
    pub sub: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_number: Option<String>,
    /// Expiry, unix seconds.
    pub exp: i64,
    #[serde(default)]
    pub roles: Vec<String>,
}

impl Claims {
    pub fn is_admin(&self) -> bool {
        self.roles.iter().any(|r| r == "admin")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("malformed token")]
    Malformed,
    #[error("bad signature")]
    BadSignature,
    #[error("token expired")]
    Expired,
    #[error("wrong issuer or audience")]
    WrongIssuer,
}

#[async_trait]
pub trait TokenVerifier: Send + Sync {
    async fn verify(&self, token: &str) -> Result<Claims, AuthError>;
    fn adapter_name(&self) -> &'static str;
}

fn hs256_sign(key: &[u8], signing_input: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(signing_input.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

fn hs256_verify(key: &[u8], signing_input: &str, signature_b64: &str) -> bool {
    let Ok(sig) = URL_SAFE_NO_PAD.decode(signature_b64) else {
        return false;
    };
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(signing_input.as_bytes());
    mac.verify_slice(&sig).is_ok()
}

/// Minimal JWT (HS256) encode/decode. Used by the dev/test signer and by
/// the server-side session token issuer. NOT a general JWT library.
pub fn jwt_encode(key: &[u8], claims: &Claims) -> String {
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_string(claims).expect("claims serialize"));
    let input = format!("{header}.{payload}");
    let sig = hs256_sign(key, &input);
    format!("{input}.{sig}")
}

pub fn jwt_decode_verify(key: &[u8], token: &str, now_unix: i64) -> Result<Claims, AuthError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(AuthError::Malformed);
    }
    let input = format!("{}.{}", parts[0], parts[1]);
    if !hs256_verify(key, &input, parts[2]) {
        return Err(AuthError::BadSignature);
    }
    let payload = URL_SAFE_NO_PAD.decode(parts[1]).map_err(|_| AuthError::Malformed)?;
    let claims: Claims = serde_json::from_slice(&payload).map_err(|_| AuthError::Malformed)?;
    if claims.exp <= now_unix {
        return Err(AuthError::Expired);
    }
    Ok(claims)
}

/// Issues session tokens after a successful DID challenge (primary path).
/// The key comes from configuration (Secret Manager in production).
#[derive(Clone)]
pub struct SessionTokenIssuer {
    key: Vec<u8>,
    ttl_secs: i64,
}

impl SessionTokenIssuer {
    pub fn new(key: impl Into<Vec<u8>>, ttl_secs: i64) -> Self {
        SessionTokenIssuer { key: key.into(), ttl_secs }
    }

    pub fn issue(&self, subject_did: &str, roles: Vec<String>, now_unix: i64) -> String {
        let claims = Claims {
            sub: subject_did.to_string(),
            phone_number: None,
            exp: now_unix + self.ttl_secs,
            roles,
        };
        jwt_encode(&self.key, &claims)
    }
}

/// Verifies server-issued session tokens (primary path).
pub struct LocalSessionVerifier {
    key: Vec<u8>,
}

impl LocalSessionVerifier {
    pub fn new(key: impl Into<Vec<u8>>) -> Self {
        LocalSessionVerifier { key: key.into() }
    }
}

#[async_trait]
impl TokenVerifier for LocalSessionVerifier {
    async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        jwt_decode_verify(&self.key, token, chrono::Utc::now().timestamp())
    }
    fn adapter_name(&self) -> &'static str {
        "did-session"
    }
}

/// DEV/TEST ONLY signer standing in for the Logto fallback adapter.
/// Production Logto verification is RS256 + instance JWKS (see module
/// docs) — this HS256 test signer exists so the alternate adapter's claims
/// shape is exercised end-to-end in tests. It must never be deployed.
pub struct TestSigner {
    key: Vec<u8>,
}

impl TestSigner {
    pub fn new(key: impl Into<Vec<u8>>) -> Self {
        TestSigner { key: key.into() }
    }
    pub fn sign(&self, claims: &Claims) -> String {
        jwt_encode(&self.key, claims)
    }
}

/// Alternate adapter: verifies Firebase-shaped tokens. Dev/test build
/// verifies HS256 with the test key; the production RS256/JWKS verifier
/// replaces `verify`'s internals without changing the trait.
pub struct LogtoShapedVerifier {
    key: Vec<u8>,
}

impl LogtoShapedVerifier {
    pub fn new(key: impl Into<Vec<u8>>) -> Self {
        LogtoShapedVerifier { key: key.into() }
    }
}

#[async_trait]
impl TokenVerifier for LogtoShapedVerifier {
    async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        jwt_decode_verify(&self.key, token, chrono::Utc::now().timestamp())
    }
    fn adapter_name(&self) -> &'static str {
        "logto-shaped (alternate OTP fallback; production = RS256/JWKS swap)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claims() -> Claims {
        Claims {
            sub: "did:key:z6MkTest".to_string(),
            phone_number: Some("+16045550101".to_string()),
            exp: 4_000_000_000,
            roles: vec![],
        }
    }

    #[tokio::test]
    async fn session_token_round_trip() {
        let issuer = SessionTokenIssuer::new("k", 3600);
        let verifier = LocalSessionVerifier::new("k");
        let token = issuer.issue("did:key:z6MkTest", vec![], chrono::Utc::now().timestamp());
        let c = verifier.verify(&token).await.unwrap();
        assert_eq!(c.sub, "did:key:z6MkTest");
    }

    #[tokio::test]
    async fn expired_and_forged_tokens_rejected() {
        let verifier = LocalSessionVerifier::new("k");
        let expired = jwt_encode(b"k", &Claims { exp: 10, ..claims() });
        assert!(matches!(verifier.verify(&expired).await, Err(AuthError::Expired)));
        let forged = jwt_encode(b"other-key", &claims());
        assert!(matches!(verifier.verify(&forged).await, Err(AuthError::BadSignature)));
    }

    #[tokio::test]
    async fn logto_shaped_test_signer_round_trip() {
        let signer = TestSigner::new("test-key");
        let verifier = LogtoShapedVerifier::new("test-key");
        let token = signer.sign(&claims());
        let c = verifier.verify(&token).await.unwrap();
        assert_eq!(c.phone_number.as_deref(), Some("+16045550101"));
    }
}
