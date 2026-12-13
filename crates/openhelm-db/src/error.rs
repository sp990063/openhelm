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
                    "23503" | "23514" | "22P02" | "22008" => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::error::{DatabaseError, ErrorKind};
    use std::borrow::Cow;
    use std::fmt;

    #[derive(Debug)]
    struct MockPgDbError {
        code: &'static str,
        message: &'static str,
    }

    impl fmt::Display for MockPgDbError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.message)
        }
    }

    impl std::error::Error for MockPgDbError {}

    impl DatabaseError for MockPgDbError {
        fn message(&self) -> &str {
            self.message
        }

        fn code(&self) -> Option<Cow<'_, str>> {
            Some(Cow::Borrowed(self.code))
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }

        fn kind(&self) -> ErrorKind {
            ErrorKind::Other
        }
    }

    #[test]
    fn sqlstate_22008_maps_to_validation_422() {
        let sqlx_err = sqlx::Error::Database(Box::new(MockPgDbError {
            code: "22008",
            message: "date out of range",
        }));
        let db_err = DbError::from(sqlx_err);
        assert!(
            matches!(db_err, DbError::Validation(ref msg) if msg == "date out of range"),
            "expected DbError::Validation, got {db_err:?}"
        );
        let core_err = CoreError::from(db_err);
        assert_eq!(core_err.http_status_code(), 422);
        assert_eq!(core_err.error_code(), "VALIDATION_ERROR");
    }
}
