use sea_orm::DbErr;

#[derive(thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("invalid credentials or expired session")]
    Unauthorized,
    #[error("permission denied")]
    Forbidden,
    #[error("password change required")]
    PasswordChangeRequired,
    #[error("initial password and Cookie setup required")]
    InitialSetupRequired,
    #[error("HoYoLAB request failed")]
    Upstream(#[from] attoshoyodashboard::hoyolab::Error),
    #[error("resource not found")]
    NotFound,
    #[error("username already exists")]
    Conflict,
    /// The request contradicts stored state (the message says which part).
    #[error("{0}")]
    Mismatch(&'static str),
    #[error("too many login attempts; try again later")]
    RateLimited,
    #[error("too many requests; try again later")]
    Throttled,
    #[error("authentication service busy; try again later")]
    Busy,
    #[error("{0}")]
    Unavailable(&'static str),
    #[error("database operation failed")]
    Database(#[from] DbErr),
    #[error("password operation failed")]
    Password,
    #[error("secure random generation failed")]
    Random,
    #[error("server operation failed")]
    Internal,
}

// Driver Debug/source chains may contain credentials or a rejected row's hash.
impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

pub(super) type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_display_and_debug_never_echo_driver_content() {
        let error = Error::Database(DbErr::Custom("synthetic-password-hash-and-url".into()));
        assert_eq!(error.to_string(), "database operation failed");
        assert_eq!(format!("{error:?}"), "database operation failed");
    }
}
