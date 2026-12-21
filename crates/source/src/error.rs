use gargouille_model::Timestamp;

/// What can go wrong talking to a source.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// This kind does not do that.
    #[error("not supported by this source")]
    Unsupported,
    /// The token is missing, wrong or lacks a scope.
    #[error("not authorized: {0}")]
    Unauthorized(String),
    /// The quota is spent.
    #[error("rate limited")]
    RateLimited {
        /// When the quota resets, if the source said.
        reset_at: Option<Timestamp>,
    },
    /// The source cannot be reached (no network, VPN down).
    #[error("unreachable: {0}")]
    Unreachable(String),
    /// The item does not exist, or the user cannot see it.
    #[error("not found")]
    NotFound,
    /// The answer is larger than its request allows, in bytes
    /// ([`max_body`](crate::http::Request::max_body)): not read, or not to its end.
    #[error("the answer is larger than {0} bytes")]
    TooLarge(usize),
    /// The source answered something unexpected.
    #[error("{0}")]
    Other(String),
}

/// A source's result.
pub type Result<T> = std::result::Result<T, Error>;
