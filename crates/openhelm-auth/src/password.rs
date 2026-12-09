use openhelm_core::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordVerifyResult {
    ValidArgon2,
    ValidLegacyBcrypt,
}

pub async fn hash_password_argon2(plaintext: String) -> Result<String, CoreError> {
    if plaintext.is_empty() {
        return Err(CoreError::validation("Password cannot be empty"));
    }
    tokio::task::spawn_blocking(move || {
        use argon2::{
            password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
            Argon2,
        };
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(plaintext.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| CoreError::Internal(format!("Password hashing failed: {e}")))
    })
    .await
    .map_err(|e| CoreError::Internal(format!("Hashing task panicked: {e}")))?
}

pub async fn verify_password(
    plaintext: String,
    stored_hash: String,
) -> Result<PasswordVerifyResult, CoreError> {
    if plaintext.is_empty() || stored_hash.is_empty() {
        return Err(CoreError::InvalidCredentials);
    }

    tokio::task::spawn_blocking(move || {
        if stored_hash.starts_with("$2a$")
            || stored_hash.starts_with("$2b$")
            || stored_hash.starts_with("$2y$")
        {
            match bcrypt::verify(&plaintext, &stored_hash) {
                Ok(true) => Ok(PasswordVerifyResult::ValidLegacyBcrypt),
                Ok(false) | Err(_) => Err(CoreError::InvalidCredentials),
            }
        } else if stored_hash.starts_with("$argon2") {
            use argon2::{
                password_hash::{PasswordHash, PasswordVerifier},
                Argon2,
            };
            let parsed =
                PasswordHash::new(&stored_hash).map_err(|_| CoreError::InvalidCredentials)?;
            Argon2::default()
                .verify_password(plaintext.as_bytes(), &parsed)
                .map(|()| PasswordVerifyResult::ValidArgon2)
                .map_err(|_| CoreError::InvalidCredentials)
        } else {
            Err(CoreError::InvalidCredentials)
        }
    })
    .await
    .map_err(|e| CoreError::Internal(format!("Verification task panicked: {e}")))?
}
