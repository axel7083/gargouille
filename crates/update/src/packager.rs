//! The real updater: cargo-packager's, which verifies the minisign signature of each package and
//! that the signed version is the advertised one.

use anyhow::{Context as _, Result};
use cargo_packager_updater::semver::Version;
use cargo_packager_updater::url::Url;
use cargo_packager_updater::{Config, Update, UpdaterBuilder};

use crate::{Channel, Release, Updater};

/// cargo-packager's updater on a [`Channel`].
#[derive(Debug)]
pub struct PackagerUpdater {
    current_version: Version,
    config: Config,
}

impl PackagerUpdater {
    /// An updater for an app at `current_version` (its `CARGO_PKG_VERSION`), on `channel`.
    ///
    /// # Errors
    ///
    /// When the version or the endpoint cannot be parsed.
    pub fn new(current_version: &str, channel: Channel) -> Result<Self> {
        Ok(Self {
            current_version: current_version.parse().context("the app version")?,
            config: Config {
                endpoints: vec![Url::parse(channel.endpoint).context("the update endpoint")?],
                pubkey: channel.public_key.trim().to_owned(),
                ..Config::default()
            },
        })
    }
}

impl Updater for PackagerUpdater {
    fn check(&self) -> Result<Option<Release>> {
        let updater = UpdaterBuilder::new(self.current_version.clone(), self.config.clone()).build()?;
        Ok(updater.check()?.map(|update| {
            let version = update.version.clone();
            let notes = update.body.clone();
            Release::new(version, notes, std::sync::Arc::new(update))
        }))
    }

    fn install(&self, release: &Release) -> Result<()> {
        let update = release
            .handle::<Update>()
            .context("the release was not found by this updater")?;
        update.download_and_install()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_is_never_allowed() {
        // clippy bans the builder method; this covers the `Config` field, set only here.
        let updater = PackagerUpdater::new("0.0.1", Channel::RELEASE).unwrap();
        assert!(!updater.config.dangerous_insecure_transport_protocol);
        assert_eq!(updater.config.endpoints[0].scheme(), "https");
    }

    #[test]
    fn the_key_is_passed_as_the_key_file() {
        let updater = PackagerUpdater::new("0.0.1", Channel::RELEASE).unwrap();
        assert_eq!(updater.config.pubkey, Channel::RELEASE.public_key.trim());
    }
}
