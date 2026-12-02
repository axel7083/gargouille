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

    /// Parses an RFC 3339 time, as the forges send them: `2026-11-24T12:13:02Z`,
    /// `2026-11-24T12:13:02.355+01:00`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        text.parse::<jiff::Timestamp>().ok().map(|at| Self(at.as_millisecond()))
    }

    /// Parses an HTTP date (`Retry-After`, `Last-Modified`): `Wed, 21 Oct 2015 07:28:00 GMT`.
    #[must_use]
    pub fn parse_http_date(text: &str) -> Option<Self> {
        jiff::fmt::rfc2822::DateTimeParser::new()
            .parse_timestamp(text)
            .ok()
            .map(|at| Self(at.as_millisecond()))
    }

    /// As RFC 3339 in UTC, to the second: `2026-11-24T12:13:02Z`.
    #[must_use]
    pub fn to_rfc3339(self) -> String {
        jiff::Timestamp::from_millisecond(self.0).map_or_else(
            |_| String::new(),
            |at| at.round(jiff::Unit::Second).unwrap_or(at).to_string(),
        )
    }
}

/// A rate limit, as the source reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_times_parse_and_print_back() {
        let at = Timestamp::parse("2026-11-24T12:13:02Z").unwrap();
        assert_eq!(at.to_rfc3339(), "2026-11-24T12:13:02Z");
        assert_eq!(Timestamp::parse("2026-11-24T13:13:02.000+01:00"), Some(at));
        assert_eq!(Timestamp::parse("yesterday"), None);
    }
}
