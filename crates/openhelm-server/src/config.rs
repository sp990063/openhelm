use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub starttls: bool,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub database_url: String,
    pub listen_addr: String,
    pub jwt_secret: String,
    pub jwt_issuer: String,
    pub jwt_ttl_secs: i64,
    pub base_url: String,
    pub default_org_id: i64,
    pub files_dir: PathBuf,
    pub max_attachment_bytes: usize,
    /// Explicit CORS allowlist (OPENHELM_CORS_ORIGINS, comma-separated).
    /// Empty = same-origin only.
    pub cors_origins: Vec<String>,
    pub smtp: Option<SmtpConfig>,
    pub allow_dev_secrets: bool,
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.trim().is_empty())
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            database_url: String::new(),
            listen_addr: "0.0.0.0:8080".to_string(),
            jwt_secret: String::new(),
            jwt_issuer: "openhelm".to_string(),
            jwt_ttl_secs: 86_400,
            base_url: "http://localhost:8080".to_string(),
            default_org_id: 1,
            files_dir: PathBuf::from("./files"),
            max_attachment_bytes: 50 * 1024 * 1024,
            cors_origins: Vec::new(),
            smtp: None,
            allow_dev_secrets: false,
        }
    }
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let allow_dev_secrets = env_nonempty("OPENHELM_ALLOW_DEV_SECRETS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        Self {
            database_url: env_nonempty("DATABASE_URL").unwrap_or_else(|| {
                "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
            }),
            listen_addr: env_nonempty("OPENHELM_LISTEN_ADDR")
                .unwrap_or_else(|| "0.0.0.0:8080".to_string()),
            jwt_secret: env_nonempty("OPENHELM_JWT_SECRET").unwrap_or_else(|| {
                "openhelm_dev_jwt_secret_change_in_production_at_least_32_bytes".to_string()
            }),
            jwt_issuer: env_nonempty("OPENHELM_JWT_ISSUER")
                .unwrap_or_else(|| "openhelm".to_string()),
            jwt_ttl_secs: env_nonempty("OPENHELM_JWT_TTL_SECS")
                .and_then(|s| s.parse().ok())
                .unwrap_or(86_400),
            base_url: env_nonempty("OPENHELM_BASE_URL")
                .unwrap_or_else(|| "http://localhost:8080".to_string()),
            default_org_id: 1,
            files_dir: PathBuf::from(
                env_nonempty("OPENHELM_FILES_DIR").unwrap_or_else(|| "./files".to_string()),
            ),
            max_attachment_bytes: env_nonempty("OPENHELM_MAX_ATTACHMENT_BYTES")
                .and_then(|s| s.parse().ok())
                .unwrap_or(50 * 1024 * 1024),
            cors_origins: env_nonempty("OPENHELM_CORS_ORIGINS")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().trim_end_matches('/').to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            smtp: env_nonempty("OPENHELM_SMTP_HOST").map(|host| SmtpConfig {
                host,
                port: env_nonempty("OPENHELM_SMTP_PORT")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(587),
                username: env_nonempty("OPENHELM_SMTP_USERNAME"),
                password: env_nonempty("OPENHELM_SMTP_PASSWORD"),
                from: env_nonempty("OPENHELM_SMTP_FROM")
                    .unwrap_or_else(|| "openhelm@localhost".to_string()),
                starttls: env_nonempty("OPENHELM_SMTP_STARTTLS")
                    .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
                    .unwrap_or(true),
            }),
            allow_dev_secrets,
        }
    }

    /// Fail fast instead of silently running on publicly known dev secrets.
    /// Local development can opt in with OPENHELM_ALLOW_DEV_SECRETS=1.
    pub fn validate(&self) -> Result<(), String> {
        if self.allow_dev_secrets {
            return Ok(());
        }
        let mut problems = Vec::new();
        const KNOWN_PLACEHOLDERS: &[&str] = &[
            "openhelm_dev_jwt_secret_change_in_production_at_least_32_bytes",
            "change_me_to_a_long_random_secret_at_least_32_chars",
            "changeme",
            "secret",
        ];
        if env_nonempty("OPENHELM_JWT_SECRET").is_none()
            || self.jwt_secret.len() < 32
            || KNOWN_PLACEHOLDERS.contains(&self.jwt_secret.as_str())
        {
            problems.push(
                "OPENHELM_JWT_SECRET must be set to a random value of at least 32 characters",
            );
        }
        if env_nonempty("DATABASE_URL").is_none() {
            problems.push("DATABASE_URL must be set explicitly");
        }
        if env_nonempty("OPENHELM_ADMIN_PASSWORD").as_deref()
            == Some(openhelm_db::bootstrap::DEFAULT_ADMIN_PASSWORD)
        {
            problems.push(
                "OPENHELM_ADMIN_PASSWORD is set to the publicly known development default; \
                 unset it for a random one-time password or set your own",
            );
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Refusing to start with development defaults: {}. \
                 For local development only, set OPENHELM_ALLOW_DEV_SECRETS=1.",
                problems.join("; ")
            ))
        }
    }
}
