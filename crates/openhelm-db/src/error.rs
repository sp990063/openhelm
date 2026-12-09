use openhelm_core::CoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("Validation error: {0}")]
    Validation(String),
    #[error("Migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("Database error: {0}")]
    Sqlx(sqlx::Error),
    #[error("Internal database error: {0}")]
    Internal(String),
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl From<sqlx::Error> for DbError {
    fn from(err: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db_err) = &err {
            if let Some(code) = db_err.code() {
                match code.as_ref() {
                    "23505" => return Self::Conflict(db_err.message().to_string()),
                    "23503" | "23514" | "22P02" => {
                        return Self::Validation(db_err.message().to_string())
                    }
                    _ => {}
                }
            }
        }
        Self::Sqlx(err)
    }
}

impl From<DbError> for CoreError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::NotFound(entity) => CoreError::NotFound { entity },
            DbError::Conflict(msg) => CoreError::Conflict(msg),
            DbError::Validation(msg) => CoreError::validation(msg),
            DbError::Migrate(e) => CoreError::Internal(format!("Migration failed: {e}")),
            DbError::Sqlx(e) => CoreError::Internal(format!("Database error: {e}")),
            DbError::Internal(msg) => CoreError::Internal(msg),
            DbError::Core(c) => c,
        }
    }
}
