use std::path::PathBuf;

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
}

impl ServerConfig {
    pub fn from_env() -> Self {
        Self {
            database_url: std::env::var("DATABASE_URL").unwrap_or_else(|_| {
                "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
            }),
            listen_addr: std::env::var("OPENHELM_LISTEN_ADDR")
                .unwrap_or_else(|_| "0.0.0.0:8080".to_string()),
            jwt_secret: std::env::var("OPENHELM_JWT_SECRET").unwrap_or_else(|_| {
                "openhelm_dev_jwt_secret_change_in_production_at_least_32_bytes".to_string()
            }),
            jwt_issuer: std::env::var("OPENHELM_JWT_ISSUER")
                .unwrap_or_else(|_| "openhelm".to_string()),
            jwt_ttl_secs: std::env::var("OPENHELM_JWT_TTL_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(86_400),
            base_url: std::env::var("OPENHELM_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:8080".to_string()),
            default_org_id: 1,
            files_dir: PathBuf::from(
                std::env::var("OPENHELM_FILES_DIR").unwrap_or_else(|_| "./files".to_string()),
            ),
            max_attachment_bytes: std::env::var("OPENHELM_MAX_ATTACHMENT_BYTES")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(50 * 1024 * 1024),
        }
    }
}
