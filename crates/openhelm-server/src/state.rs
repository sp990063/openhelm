use crate::config::ServerConfig;
use chrono::{DateTime, Utc};
use openhelm_auth::{JwtService, LdapService, OidcService, SamlService, TotpService};
use openhelm_core::CoreError;
use openhelm_db::NotificationRow;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::broadcast;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NotificationDto {
    pub id: i64,
    pub org_id: i64,
    pub recipient_id: i64,
    pub actor_id: Option<i64>,
    pub resource_type: String,
    pub resource_id: i64,
    pub journal_id: Option<i64>,
    pub reason: String,
    pub payload: serde_json::Value,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<NotificationRow> for NotificationDto {
    fn from(n: NotificationRow) -> Self {
        Self {
            id: n.id,
            org_id: n.org_id,
            recipient_id: n.recipient_id,
            actor_id: n.actor_id,
            resource_type: n.resource_type,
            resource_id: n.resource_id,
            journal_id: n.journal_id,
            reason: n.reason,
            payload: n.payload,
            read_at: n.read_at,
            created_at: n.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationBroadcastEvent {
    pub org_id: i64,
    pub recipient_id: i64,
    pub notification: NotificationDto,
}

#[derive(Clone)]
pub struct AppState(pub Arc<AppStateInner>);

pub struct AppStateInner {
    pub pool: PgPool,
    pub config: ServerConfig,
    pub jwt: JwtService,
    pub totp: TotpService,
    pub oidc: OidcService,
    pub ldap: LdapService,
    pub saml: SamlService,
    pub notification_tx: broadcast::Sender<NotificationBroadcastEvent>,
}

impl AppState {
    pub fn new(pool: PgPool, config: ServerConfig) -> Result<Self, CoreError> {
        let jwt = JwtService::new(
            &config.jwt_secret,
            config.jwt_issuer.clone(),
            config.jwt_ttl_secs,
        )?;
        let totp = TotpService::new("OpenHelm");
        let oidc = OidcService::new()?;
        let ldap = LdapService::new();
        let saml = SamlService::new();
        let (notification_tx, _) = broadcast::channel(1024);

        Ok(Self(Arc::new(AppStateInner {
            pool,
            config,
            jwt,
            totp,
            oidc,
            ldap,
            saml,
            notification_tx,
        })))
    }

    pub fn broadcast_notifications(&self, rows: &[NotificationRow]) {
        for r in rows {
            let evt = NotificationBroadcastEvent {
                org_id: r.org_id,
                recipient_id: r.recipient_id,
                notification: NotificationDto::from(r.clone()),
            };
            let _ = self.0.notification_tx.send(evt);
        }
    }
}
