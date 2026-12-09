use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use openhelm_core::{CoreError, OrgId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: i64,
    pub org_id: i64,
    pub jti: String,
    pub admin: bool,
    pub iat: usize,
    pub exp: usize,
    pub iss: String,
}

#[derive(Clone)]
pub struct JwtService {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    validation: Validation,
    issuer: String,
    ttl_seconds: i64,
}

impl JwtService {
    pub fn new(secret: &str, issuer: String, ttl_seconds: i64) -> Result<Self, CoreError> {
        if secret.trim().is_empty() {
            return Err(CoreError::Internal(
                "JWT secret must not be empty".to_string(),
            ));
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[&issuer]);
        validation.validate_exp = true;

        Ok(Self {
            encoding_key: EncodingKey::from_secret(secret.as_bytes()),
            decoding_key: DecodingKey::from_secret(secret.as_bytes()),
            validation,
            issuer,
            ttl_seconds,
        })
    }

    pub fn ttl_seconds(&self) -> i64 {
        self.ttl_seconds
    }

    pub fn issue_token(
        &self,
        user_id: UserId,
        org_id: OrgId,
        admin: bool,
    ) -> Result<(String, SessionClaims), CoreError> {
        let now = Utc::now().timestamp().max(0) as usize;
        let exp = now.saturating_add(self.ttl_seconds.max(60) as usize);
        let claims = SessionClaims {
            sub: user_id.get(),
            org_id: org_id.get(),
            jti: Uuid::new_v4().to_string(),
            admin,
            iat: now,
            exp,
            iss: self.issuer.clone(),
        };

        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding_key)
            .map_err(|e| CoreError::Internal(format!("JWT encode failed: {e}")))?;
        Ok((token, claims))
    }

    pub fn verify_token(&self, token: &str) -> Result<SessionClaims, CoreError> {
        decode::<SessionClaims>(token, &self.decoding_key, &self.validation)
            .map(|data| data.claims)
            .map_err(|_| CoreError::TokenInvalid)
    }
}
