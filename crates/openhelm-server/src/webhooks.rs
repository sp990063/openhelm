//! Outbound webhooks: POST JSON events to admin-configured URLs,
//! HMAC-SHA256 signed (X-OpenHelm-Signature: sha256=<hex>) when a secret
//! is set. Deliveries are recorded for audit; failures never block the
//! originating request (fire-and-forget task).

use hmac::{Hmac, Mac};
use sha2::Sha256;
use sqlx::PgPool;

type HmacSha256 = Hmac<Sha256>;

pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Dispatch `event` with `payload` to every active webhook in the org
/// subscribed to it (empty events list = all events).
pub fn dispatch(pool: PgPool, org_id: i64, event: &'static str, payload: serde_json::Value) {
    tokio::spawn(async move {
        let hooks: Vec<(i64, String, String, Vec<String>)> = match sqlx::query_as(
            "SELECT id, url, secret, events FROM webhooks WHERE org_id = $1 AND active = TRUE",
        )
        .bind(org_id)
        .fetch_all(&pool)
        .await
        {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("webhook lookup failed: {e}");
                return;
            }
        };
        let body = serde_json::json!({ "event": event, "data": payload }).to_string();
        let client = reqwest::Client::new();
        for (id, url, secret, events) in hooks {
            if !events.is_empty() && !events.iter().any(|e| e == event) {
                continue;
            }
            let mut req = client
                .post(&url)
                .header("Content-Type", "application/json")
                .header("X-OpenHelm-Event", event)
                .body(body.clone());
            if !secret.is_empty() {
                req = req.header("X-OpenHelm-Signature", sign(&secret, body.as_bytes()));
            }
            let (status, error) = match req.send().await {
                Ok(r) => (Some(r.status().as_u16() as i32), None),
                Err(e) => (None, Some(e.to_string())),
            };
            let _ = sqlx::query(
                "INSERT INTO webhook_deliveries (org_id, webhook_id, event, status_code, error)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(org_id)
            .bind(id)
            .bind(event)
            .bind(status)
            .bind(error)
            .execute(&pool)
            .await;
        }
    });
}
