use crate::governance::VerifiedExternalIdentity;
use openhelm_core::{AuthProviderKind, CoreError, OidcProviderConfig};
use openidconnect::core::{
    CoreAuthenticationFlow, CoreClient, CoreIdTokenClaims, CoreProviderMetadata,
};
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier,
    RedirectUrl, Scope, TokenResponse,
};

pub fn validate_oidc_redirect_uri(
    raw: &str,
    base_url: &str,
    allowed_origins: &[String],
) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err(CoreError::validation("Invalid OIDC redirect_uri"));
    }

    let base_parsed = openidconnect::url::Url::parse(base_url.trim())
        .map_err(|e| CoreError::Internal(format!("Invalid server base_url: {e}")))?;
    let base_origin = base_parsed.origin();

    if trimmed.starts_with('/') {
        if trimmed.starts_with("//") || trimmed.starts_with("/\\") {
            return Err(CoreError::validation(
                "Relative OIDC redirect_uri must not start with '//'",
            ));
        }
        let joined = base_parsed
            .join(trimmed)
            .map_err(|e| CoreError::validation(format!("Invalid OIDC redirect_uri: {e}")))?;
        if joined.origin() != base_origin {
            return Err(CoreError::validation(
                "OIDC redirect_uri origin does not match configured base_url",
            ));
        }
        return Ok(joined.to_string());
    }

    let parsed = openidconnect::url::Url::parse(trimmed)
        .map_err(|_| CoreError::validation("OIDC redirect_uri must be a valid relative path or URL"))?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::validation(
            "OIDC redirect_uri scheme must be http or https",
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(CoreError::validation(
            "OIDC redirect_uri must not contain userinfo",
        ));
    }

    let candidate_origin = parsed.origin();
    if candidate_origin == base_origin {
        return Ok(parsed.to_string());
    }

    for allowed in allowed_origins {
        if let Ok(allowed_url) = openidconnect::url::Url::parse(allowed.trim()) {
            if matches!(allowed_url.scheme(), "http" | "https")
                && allowed_url.origin() == candidate_origin
            {
                return Ok(parsed.to_string());
            }
        }
    }

    Err(CoreError::validation(
        "OIDC redirect_uri origin is not allowed",
    ))
}

pub type DiscoveredCoreClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

#[derive(Debug, Clone)]
pub struct OidcAuthStart {
    pub authorize_url: String,
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
}

#[derive(Clone)]
pub struct OidcService {
    http_client: openidconnect::reqwest::Client,
}

impl OidcService {
    pub fn new() -> Result<Self, CoreError> {
        let http_client = openidconnect::reqwest::ClientBuilder::new()
            .redirect(openidconnect::reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| CoreError::Internal(format!("OIDC HTTP client init failed: {e}")))?;
        Ok(Self { http_client })
    }

    pub fn http_client(&self) -> &openidconnect::reqwest::Client {
        &self.http_client
    }

    pub async fn build_client(
        &self,
        config: &OidcProviderConfig,
        redirect_uri: &str,
    ) -> Result<DiscoveredCoreClient, CoreError> {
        let issuer = IssuerUrl::new(config.issuer_url.clone())
            .map_err(|e| CoreError::validation(format!("Invalid OIDC issuer URL: {e}")))?;

        let metadata = CoreProviderMetadata::discover_async(issuer, &self.http_client)
            .await
            .map_err(|e| CoreError::ExternalProvider(format!("OIDC discovery failed: {e}")))?;

        let redirect = RedirectUrl::new(redirect_uri.to_string())
            .map_err(|e| CoreError::validation(format!("Invalid redirect URI: {e}")))?;

        let client = CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(config.client_id.clone()),
            if config.client_secret.is_empty() {
                None
            } else {
                Some(ClientSecret::new(config.client_secret.clone()))
            },
        )
        .set_redirect_uri(redirect);

        Ok(client)
    }

    pub async fn start_login(
        &self,
        config: &OidcProviderConfig,
        redirect_uri: &str,
    ) -> Result<OidcAuthStart, CoreError> {
        let client = self.build_client(config, redirect_uri).await?;
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

        let mut req = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(pkce_challenge);

        let scopes = if config.scopes.is_empty() {
            vec!["openid".to_string(), "profile".to_string(), "email".to_string()]
        } else {
            config.scopes.clone()
        };

        for scope in scopes {
            req = req.add_scope(Scope::new(scope));
        }

        let (auth_url, csrf_state, nonce) = req.url();
        Ok(OidcAuthStart {
            authorize_url: auth_url.to_string(),
            state: csrf_state.secret().clone(),
            nonce: nonce.secret().clone(),
            pkce_verifier: pkce_verifier.secret().clone(),
        })
    }

    pub async fn exchange_code(
        &self,
        config: &OidcProviderConfig,
        redirect_uri: &str,
        code: &str,
        expected_nonce: &str,
        pkce_verifier: &str,
    ) -> Result<VerifiedExternalIdentity, CoreError> {
        let client = self.build_client(config, redirect_uri).await?;

        let token_request = client
            .exchange_code(AuthorizationCode::new(code.to_string()))
            .map_err(|e| CoreError::ExternalProvider(format!("Missing OIDC token endpoint: {e}")))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_string()));

        let token_response = token_request
            .request_async(&self.http_client)
            .await
            .map_err(|e| {
                tracing::warn!("OIDC token exchange error: {e}");
                CoreError::InvalidCredentials
            })?;

        let id_token = token_response
            .id_token()
            .ok_or_else(|| CoreError::ExternalProvider("OIDC response omitted id_token".into()))?;

        let verifier = client.id_token_verifier();
        let claims: &CoreIdTokenClaims = id_token
            .claims(&verifier, &Nonce::new(expected_nonce.to_string()))
            .map_err(|e| {
                tracing::warn!("OIDC ID token verification failed: {e}");
                CoreError::InvalidCredentials
            })?;

        let subject = claims.subject().to_string();
        let mut email = claims
            .email()
            .map(|e| e.to_string())
            .unwrap_or_default();
        let mut email_verified: Option<bool> = claims.email_verified();
        let mut preferred_username = claims
            .preferred_username()
            .map(|u| u.to_string())
            .unwrap_or_default();
        let mut firstname = claims
            .given_name()
            .and_then(|n| n.get(None))
            .map(|n| n.to_string())
            .unwrap_or_default();
        let mut lastname = claims
            .family_name()
            .and_then(|n| n.get(None))
            .map(|n| n.to_string())
            .unwrap_or_default();

        if email.is_empty() || preferred_username.is_empty() || email_verified.is_none() {
            if let Ok(userinfo_req) = client.user_info(
                token_response.access_token().clone(),
                Some(claims.subject().clone()),
            ) {
                let ui_res: Result<openidconnect::core::CoreUserInfoClaims, _> =
                    userinfo_req.request_async(&self.http_client).await;
                if let Ok(ui) = ui_res {
                    if email.is_empty() {
                        if let Some(e) = ui.email() {
                            email = e.to_string();
                        }
                    }
                    if email_verified.is_none() {
                        email_verified = ui.email_verified();
                    }
                    if preferred_username.is_empty() {
                        if let Some(u) = ui.preferred_username() {
                            preferred_username = u.to_string();
                        }
                    }
                    if firstname.is_empty() {
                        if let Some(f) = ui.given_name().and_then(|n| n.get(None)) {
                            firstname = f.to_string();
                        }
                    }
                    if lastname.is_empty() {
                        if let Some(l) = ui.family_name().and_then(|n| n.get(None)) {
                            lastname = l.to_string();
                        }
                    }
                }
            }
        }

        let login = if !preferred_username.is_empty() {
            preferred_username
        } else if !email.is_empty() {
            email.clone()
        } else {
            subject.clone()
        };

        let raw_claims = serde_json::json!({
            "sub": subject,
            "email": email,
            "email_verified": email_verified,
            "login": login,
            "firstname": firstname,
            "lastname": lastname,
        });

        Ok(VerifiedExternalIdentity {
            provider_id: config.id,
            provider_kind: AuthProviderKind::Oidc,
            external_subject: subject,
            login,
            email,
            email_verified,
            firstname,
            lastname,
            raw_claims,
        })
    }
}
