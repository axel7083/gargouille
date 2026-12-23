//! Where updates come from, and the key that must have signed them (docs/updates.md).

use std::fmt::Write as _;

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// An update source: the manifest's URL and the public key its packages are signed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    /// The `latest.json` manifest.
    pub endpoint: &'static str,
    /// The minisign public key, as `cargo packager signer generate` writes it (base64).
    pub public_key: &'static str,
}

impl Channel {
    /// The release channel: GitHub releases, signed with the release key.
    pub const RELEASE: Self = Self {
        endpoint: "https://github.com/gargouille-dev/gargouille/releases/latest/download/latest.json",
        public_key: include_str!("../keys/release.pub"),
    };

    /// The end-to-end test's channel: a local server, signed with the test key committed in
    /// `keys/` (its private half is public on purpose).
    #[cfg(feature = "e2e-key")]
    pub const E2E: Self = Self {
        endpoint: "http://127.0.0.1:38917/latest.json",
        public_key: include_str!("../keys/e2e-test.pub"),
    };

    /// The channel this build uses.
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(feature = "e2e-key")]
        return Self::E2E;
        #[cfg(not(feature = "e2e-key"))]
        Self::RELEASE
    }

    /// The minisign key id (16 upper-case hex digits), read from the key itself.
    ///
    /// # Errors
    ///
    /// When the key is not a minisign public key.
    pub fn key_id(&self) -> Result<String> {
        let file = STANDARD
            .decode(self.public_key.trim())
            .context("the key file is not base64")?;
        let file = String::from_utf8(file).context("the key file is not text")?;
        let key = file.lines().nth(1).context("the key file has no key line")?;
        let key = STANDARD.decode(key.trim()).context("the key is not base64")?;
        // Two bytes of algorithm ("Ed"), eight of key id (little-endian), 32 of key.
        ensure!(
            key.len() == 42 && key.starts_with(b"Ed"),
            "not a minisign Ed25519 public key"
        );
        Ok(key[2..10].iter().rev().fold(String::new(), |mut id, byte| {
            let _ = write!(id, "{byte:02X}");
            id
        }))
    }
}

#[cfg(all(feature = "e2e-key", not(debug_assertions)))]
compile_error!("the `e2e-key` feature needs debug assertions: it must never reach a release build");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_key_is_the_maintainers() {
        assert_eq!(Channel::RELEASE.key_id().unwrap(), "55495E00C5E4DEA7");
    }

    #[test]
    fn the_release_endpoint_is_https() {
        assert!(Channel::RELEASE.endpoint.starts_with("https://"));
    }

    #[test]
    fn a_key_that_is_not_minisign_is_refused() {
        let channel = Channel {
            endpoint: "https://example.com/latest.json",
            public_key: "bm90IGEga2V5",
        };
        assert!(channel.key_id().is_err());
    }

    #[cfg(feature = "e2e-key")]
    #[test]
    fn the_e2e_channel_has_the_test_key() {
        assert_eq!(Channel::current(), Channel::E2E);
        assert_eq!(Channel::E2E.key_id().unwrap(), "12719E2CC679EAA0");
    }

    #[cfg(not(feature = "e2e-key"))]
    #[test]
    fn without_e2e_key_the_channel_is_the_release() {
        assert_eq!(Channel::current(), Channel::RELEASE);
    }
}
