use crate::{AuthProviderId, CoreError, OrgId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum AuthProviderKind {
    Oidc,
    Ldap,
    Saml,
    Scim,
}

impl AuthProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Oidc => "oidc",
            Self::Ldap => "ldap",
            Self::Saml => "saml",
            Self::Scim => "scim",
        }
    }
}

impl TryFrom<&str> for AuthProviderKind {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "oidc" => Ok(Self::Oidc),
            "ldap" => Ok(Self::Ldap),
            "saml" => Ok(Self::Saml),
            "scim" => Ok(Self::Scim),
            _ => Err(CoreError::validation(format!(
                "Unsupported auth provider type: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LdapTlsMode {
    #[default]
    Plain,
    StartTls,
    Ldaps,
}

impl TryFrom<&str> for LdapTlsMode {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "plain" => Ok(Self::Plain),
            "start_tls" | "starttls" => Ok(Self::StartTls),
            "ldaps" => Ok(Self::Ldaps),
            _ => Err(CoreError::validation(format!(
                "Invalid LDAP TLS mode: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OidcProviderConfig {
    pub id: AuthProviderId,
    pub org_id: OrgId,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: Vec<String>,
    pub limit_self_registration: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LdapProviderConfig {
    pub id: AuthProviderId,
    pub org_id: OrgId,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub tls_mode: LdapTlsMode,
    pub verify_peer: bool,
    pub tls_certificate_pem: Option<String>,
    pub bind_dn: Option<String>,
    pub account_password: Option<String>,
    pub base_dn: String,
    pub user_filter: String,
    pub attr_login: String,
    pub attr_firstname: String,
    pub attr_lastname: String,
    pub attr_mail: String,
    pub onthefly_register: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SamlProviderConfig {
    pub id: AuthProviderId,
    pub org_id: OrgId,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub sp_entity_id: Option<String>,
    pub idp_entity_id: Option<String>,
    pub idp_sso_service_url: String,
    pub idp_slo_service_url: Option<String>,
    pub idp_cert: String,
    pub name_identifier_format: String,
    pub want_assertions_signed: bool,
    pub allowed_clock_drift_secs: i64,
    pub attr_login: String,
    pub attr_mail: String,
    pub attr_firstname: String,
    pub attr_lastname: String,
    pub attr_uid: Option<String>,
    pub limit_self_registration: bool,
}
