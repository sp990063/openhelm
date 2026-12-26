use crate::DbError;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use sqlx::PgPool;

pub const DEFAULT_ADMIN_PASSWORD: &str = "OpenHelmAdmin123!";

pub async fn ensure_admin_bootstrap(pool: &PgPool) -> Result<(), DbError> {
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM user_credentials WHERE org_id = 1 AND user_id = 1",
    )
    .fetch_optional(pool)
    .await?;

    if existing.is_some() {
        return Ok(());
    }

    let admin_exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM users WHERE org_id = 1 AND id = 1")
            .fetch_optional(pool)
            .await?;

    if admin_exists.is_none() {
        return Ok(());
    }

    let allow_dev = std::env::var("OPENHELM_ALLOW_DEV_SECRETS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let raw_pw = match std::env::var("OPENHELM_ADMIN_PASSWORD")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        Some(pw) => pw,
        None if allow_dev => DEFAULT_ADMIN_PASSWORD.to_string(),
        None => {
            // Never ship a publicly known admin password: generate one and
            // print it exactly once for the operator running first setup.
            use argon2::password_hash::rand_core::RngCore;
            let mut buf = [0u8; 18];
            OsRng.fill_bytes(&mut buf);
            let pw = format!("Oh-{}", hex_encode(&buf));
            eprintln!(
                "OPENHELM_ADMIN_PASSWORD not set: generated one-time admin password: {pw}                  (store it now, it will not be shown again)"
            );
            pw
        }
    };

    let hash = tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(raw_pw.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| DbError::Internal(format!("Admin bootstrap hash failed: {e}")))
    })
    .await
    .map_err(|e| DbError::Internal(format!("Admin bootstrap task panicked: {e}")))??;

    sqlx::query(
        "INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
         VALUES (1, 1, 'argon2id', $1)
         ON CONFLICT (org_id, user_id) DO NOTHING",
    )
    .bind(hash)
    .execute(pool)
    .await?;

    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
