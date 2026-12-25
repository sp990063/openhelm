use openhelm_core::{AuthProviderId, AuthProviderKind};
use serde::{Deserialize, Serialize};

/// Type-level guardrail for Decoupled Local Governance:
/// External OIDC / LDAP providers ONLY return identity and profile attributes.
/// They intentionally carry ZERO fields for groups, roles, admin, department, or supervisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedExternalIdentity {
    pub provider_id: AuthProviderId,
    pub provider_kind: AuthProviderKind,
    pub external_subject: String,
    pub login: String,
    pub email: String,
    pub email_verified: Option<bool>,
    pub firstname: String,
    pub lastname: String,
    pub raw_claims: serde_json::Value,
}
