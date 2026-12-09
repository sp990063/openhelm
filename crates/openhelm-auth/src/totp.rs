use openhelm_core::CoreError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotpSetupData {
    pub secret_base32: String,
    pub otpauth_url: String,
    pub qr_base64_png: String,
}

#[derive(Clone)]
pub struct TotpService {
    issuer: String,
}

impl TotpService {
    pub fn new(issuer: impl Into<String>) -> Self {
        Self {
            issuer: issuer.into(),
        }
    }

    pub fn generate_setup(&self, account_name: &str) -> Result<TotpSetupData, CoreError> {
        use totp_rs::{Algorithm, Secret, TOTP};

        let secret = Secret::generate_secret();
        let secret_base32 = secret.to_encoded().to_string();
        let secret_bytes = secret
            .to_bytes()
            .map_err(|e| CoreError::Internal(format!("TOTP secret bytes error: {e}")))?;

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            account_name.to_string(),
        )
        .map_err(|e| CoreError::Internal(format!("TOTP construction failed: {e}")))?;

        let otpauth_url = totp.get_url();
        let qr_base64_png = totp
            .get_qr_base64()
            .map_err(|e| CoreError::Internal(format!("TOTP QR generation failed: {e}")))?;

        Ok(TotpSetupData {
            secret_base32,
            otpauth_url,
            qr_base64_png,
        })
    }

    pub fn verify_code(
        &self,
        secret_base32: &str,
        account_name: &str,
        code: &str,
        last_used_step: Option<i64>,
    ) -> Result<Option<i64>, CoreError> {
        self.verify_code_at(
            secret_base32,
            account_name,
            code,
            last_used_step,
            chrono::Utc::now().timestamp(),
        )
    }

    pub fn verify_code_at(
        &self,
        secret_base32: &str,
        account_name: &str,
        code: &str,
        last_used_step: Option<i64>,
        now_unix_secs: i64,
    ) -> Result<Option<i64>, CoreError> {
        use totp_rs::{Algorithm, Secret, TOTP};

        let trimmed = code.trim();
        if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }

        let secret_bytes = Secret::Encoded(secret_base32.trim().to_string())
            .to_bytes()
            .map_err(|e| CoreError::Internal(format!("Invalid stored TOTP secret: {e}")))?;

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            account_name.to_string(),
        )
        .map_err(|e| CoreError::Internal(format!("TOTP init failed: {e}")))?;

        let current_step = now_unix_secs.div_euclid(30);
        let mut matched_step: Option<i64> = None;
        for delta in [-1_i64, 0, 1] {
            let candidate_step = current_step + delta;
            if candidate_step < 0 {
                continue;
            }
            let expected = totp.generate((candidate_step as u64) * 30);
            if constant_time_eq(trimmed.as_bytes(), expected.as_bytes()) {
                matched_step = Some(candidate_step);
                break;
            }
        }

        let Some(step) = matched_step else {
            return Ok(None);
        };

        if let Some(prev_step) = last_used_step {
            if step <= prev_step {
                return Ok(None);
            }
        }

        Ok(Some(step))
    }

    pub fn generate_code_for_step(
        &self,
        secret_base32: &str,
        account_name: &str,
        step: i64,
    ) -> Result<String, CoreError> {
        use totp_rs::{Algorithm, Secret, TOTP};

        if step < 0 {
            return Err(CoreError::validation("TOTP step must be non-negative"));
        }

        let secret_bytes = Secret::Encoded(secret_base32.trim().to_string())
            .to_bytes()
            .map_err(|e| CoreError::Internal(format!("Invalid stored TOTP secret: {e}")))?;

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            account_name.to_string(),
        )
        .map_err(|e| CoreError::Internal(format!("TOTP init failed: {e}")))?;

        Ok(totp.generate((step as u64) * 30))
    }

    pub fn generate_current_code(
        &self,
        secret_base32: &str,
        account_name: &str,
    ) -> Result<String, CoreError> {
        use totp_rs::{Algorithm, Secret, TOTP};

        let secret_bytes = Secret::Encoded(secret_base32.trim().to_string())
            .to_bytes()
            .map_err(|e| CoreError::Internal(format!("Invalid stored TOTP secret: {e}")))?;

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            account_name.to_string(),
        )
        .map_err(|e| CoreError::Internal(format!("TOTP init failed: {e}")))?;

        totp.generate_current()
            .map_err(|e| CoreError::Internal(format!("TOTP generate failed: {e}")))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
