use serde::{Deserialize, Serialize};

/// A point in time: milliseconds since the Unix epoch, UTC. What the store keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

impl Timestamp {
    /// The current time.
    ///
    /// # Panics
    ///
    /// When the system clock is before 1970 or past the year 292 million.
    #[must_use]
    pub fn now() -> Self {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after 1970");
        Self(i64::try_from(elapsed.as_millis()).expect("the clock fits in i64 milliseconds"))
    }
}

/// A rate limit, as the source reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    /// Requests left.
    pub remaining: u64,
    /// Requests per window.
    pub limit: u64,
    /// When the window resets.
    pub reset_at: Option<Timestamp>,
}

/// The store's revision: bumped by every write transaction. Results and changes carry it, so a
/// reader can tell which of two snapshots is newer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Revision(pub i64);
