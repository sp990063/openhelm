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
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        for (id, url, secret, events) in hooks {
            if !events.is_empty() && !events.iter().any(|e| e == event) {
                continue;
            }
            // One retry with backoff on transport error / 5xx.
            let mut attempt = 0;
            let (status, error) = loop {
                attempt += 1;
                let mut r = client
                    .post(&url)
                    .header("Content-Type", "application/json")
                    .header("X-OpenHelm-Event", event)
                    .body(body.clone());
                if !secret.is_empty() {
                    r = r.header("X-OpenHelm-Signature", sign(&secret, body.as_bytes()));
                }
                match r.send().await {
                    Ok(resp) if resp.status().is_server_error() && attempt < 2 => {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                    Ok(resp) => break (Some(resp.status().as_u16() as i32), None),
                    Err(_) if attempt < 2 => {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                    Err(e) => break (None, Some(e.to_string())),
                }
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

#[cfg(test)]
mod tests {
    use super::sign;
    #[test]
    fn hmac_signature_vector() {
        // RFC 4231-style check with a known key/body.
        let sig = sign("key", b"The quick brown fox jumps over the lazy dog");
        assert_eq!(
            sig,
            "sha256=f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }
}
