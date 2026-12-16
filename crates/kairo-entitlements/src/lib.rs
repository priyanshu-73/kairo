//! # kairo-entitlements
//!
//! Kairo Cloud gives a signed-in user a small **entitlement token**: a JWT
//! signed with Ed25519 (`alg: "EdDSA"`) that says which plan they're on and
//! until when. The desktop app checks the signature with Kairo Cloud's
//! **public** key, which is baked into the app. Nobody can forge a token
//! without the private key, which lives only on the server.
//!
//! Important for open source: the free app never needs a token. Without one,
//! you get [`Entitlements::free`], which unlocks every local feature. Tokens
//! only unlock features that need Kairo's servers anyway (managed models, sync).

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine as _;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Plans a user can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    /// Open-source app with your own keys. Everything local works.
    #[default]
    Free,
    /// Kairo Cloud for one person.
    Pro,
    /// Kairo Cloud for a team.
    Team,
    /// Kairo Cloud with SSO, audit logs and custom contracts.
    Enterprise,
}

/// Cloud features a token can unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// Use Kairo's models without your own API key.
    ManagedModels,
    /// Sync settings and history across devices.
    Sync,
    /// Faster model routing.
    Turbo,
    /// Safety policies pushed by your organization.
    OrgPolicy,
    /// Action audit log uploaded to your organization.
    AuditLog,
}

/// The contents of a token (JWT "claims").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entitlements {
    /// User id.
    pub sub: String,
    /// Organization id, for Team/Enterprise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    /// Which plan.
    pub plan: Plan,
    /// What's unlocked.
    #[serde(default)]
    pub features: Vec<Feature>,
    /// Issued at (Unix seconds).
    pub iat: i64,
    /// Expires at (Unix seconds).
    pub exp: i64,
}

impl Entitlements {
    /// What you get with no account: the full local app, no cloud features.
    pub fn free() -> Self {
        Self {
            sub: "local".into(),
            org: None,
            plan: Plan::Free,
            features: vec![],
            iat: 0,
            exp: i64::MAX,
        }
    }

    /// Is `f` unlocked?
    pub fn has(&self, f: Feature) -> bool {
        self.features.contains(&f)
    }
}

/// Why a token was rejected.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TokenError {
    /// Not three dot-separated base64 parts, or bad JSON.
    #[error("malformed token")]
    Malformed,
    /// Header says something other than EdDSA.
    #[error("unsupported algorithm")]
    WrongAlgorithm,
    /// Signature doesn't match: forged or corrupted.
    #[error("bad signature")]
    BadSignature,
    /// Past its expiry time.
    #[error("token expired")]
    Expired,
}

/// JWT header. Only `alg` matters for verification; `typ` is written for
/// compatibility with standard JWT tools.
#[derive(Serialize, Deserialize)]
struct Header {
    alg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(dead_code)] // read only by external JWT tools
    typ: Option<String>,
}

/// Check `token` with Kairo Cloud's public key. `now` is Unix seconds.
/// Allows 60 seconds of clock skew.
pub fn verify(token: &str, key: &VerifyingKey, now: i64) -> Result<Entitlements, TokenError> {
    let mut parts = token.split('.');
    let (h, p, s) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(h), Some(p), Some(s), None) => (h, p, s),
        _ => return Err(TokenError::Malformed),
    };
    let header: Header = serde_json::from_slice(&B64.decode(h).map_err(|_| TokenError::Malformed)?)
        .map_err(|_| TokenError::Malformed)?;
    if header.alg != "EdDSA" {
        return Err(TokenError::WrongAlgorithm);
    }
    let sig_bytes = B64.decode(s).map_err(|_| TokenError::Malformed)?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|_| TokenError::Malformed)?;
    let signed = &token[..h.len() + 1 + p.len()];
    key.verify(signed.as_bytes(), &sig)
        .map_err(|_| TokenError::BadSignature)?;
    let claims: Entitlements =
        serde_json::from_slice(&B64.decode(p).map_err(|_| TokenError::Malformed)?)
            .map_err(|_| TokenError::Malformed)?;
    if now > claims.exp.saturating_add(60) {
        return Err(TokenError::Expired);
    }
    Ok(claims)
}

/// Create a signed token. Only the cloud API (feature `issuer`) does this.
#[cfg(any(feature = "issuer", test))]
pub fn sign(claims: &Entitlements, key: &ed25519_dalek::SigningKey) -> String {
    use ed25519_dalek::Signer as _;
    let header = Header {
        alg: "EdDSA".into(),
        typ: Some("JWT".into()),
    };
    let h = B64.encode(serde_json::to_vec(&header).expect("header serializes"));
    let p = B64.encode(serde_json::to_vec(claims).expect("claims serialize"));
    let signed = format!("{h}.{p}");
    let sig = key.sign(signed.as_bytes());
    format!("{signed}.{}", B64.encode(sig.to_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn claims(exp: i64) -> Entitlements {
        Entitlements {
            sub: "user_1".into(),
            org: None,
            plan: Plan::Pro,
            features: vec![Feature::ManagedModels, Feature::Sync],
            iat: 1_000,
            exp,
        }
    }

    #[test]
    fn valid_token_round_trips() {
        let sk = SigningKey::from_bytes(&[7; 32]);
        let t = sign(&claims(2_000), &sk);
        let e = verify(&t, &sk.verifying_key(), 1_500).unwrap();
        assert_eq!(e.plan, Plan::Pro);
        assert!(e.has(Feature::Sync));
        assert!(!e.has(Feature::AuditLog));
    }

    #[test]
    fn forged_or_tampered_tokens_fail() {
        let real = SigningKey::from_bytes(&[7; 32]);
        let fake = SigningKey::from_bytes(&[8; 32]);
        let t = sign(&claims(2_000), &fake);
        assert_eq!(
            verify(&t, &real.verifying_key(), 1_500),
            Err(TokenError::BadSignature)
        );

        // Swap in an "enterprise" payload but keep the old signature.
        let t = sign(&claims(2_000), &real);
        let mut parts: Vec<&str> = t.split('.').collect();
        let mut c = claims(2_000);
        c.plan = Plan::Enterprise;
        let evil = B64.encode(serde_json::to_vec(&c).unwrap());
        parts[1] = &evil;
        assert_eq!(
            verify(&parts.join("."), &real.verifying_key(), 1_500),
            Err(TokenError::BadSignature)
        );
    }

    #[test]
    fn expired_and_malformed() {
        let sk = SigningKey::from_bytes(&[7; 32]);
        let t = sign(&claims(2_000), &sk);
        assert_eq!(
            verify(&t, &sk.verifying_key(), 2_061),
            Err(TokenError::Expired)
        );
        assert_eq!(
            verify("a.b", &sk.verifying_key(), 0),
            Err(TokenError::Malformed)
        );
    }

    #[test]
    fn free_plan_has_no_cloud_features() {
        let f = Entitlements::free();
        assert_eq!(f.plan, Plan::Free);
        assert!(!f.has(Feature::ManagedModels));
    }
}
