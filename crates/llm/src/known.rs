//! The providers Gargouille knows by name: where each one is, the forms it speaks, how it looks,
//! and how a user gets a key for it without typing one. Data only: what signs in is the engine,
//! what draws is the app, and neither names a provider. Adding one is an entry in [`KNOWN`] and
//! its mark.

use crate::ApiForm;

/// A provider known by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownProvider {
    /// Its id: what `providers.toml`'s `sign_in` names, and the id a provider added from it gets.
    pub id: &'static str,
    /// Its name, as the brand writes it (not translated).
    pub name: &'static str,
    /// Its base URL, as `providers.toml` stores it (without `/v1`).
    pub url: &'static str,
    /// The API forms it speaks.
    pub forms: &'static [ApiForm],
    /// Its mark: an SVG drawn in [`KnownProvider::color_light`] or
    /// [`KnownProvider::color_dark`] (its own colours are ignored).
    pub mark: &'static [u8],
    /// The mark's colour on a light background, as `0xRRGGBB`.
    pub color_light: u32,
    /// The mark's colour on a dark background, as `0xRRGGBB`.
    pub color_dark: u32,
    /// How a user signs in to it in their browser; `None`: a key is pasted.
    pub sign_in: Option<SignIn>,
}

/// How a user gets a key for a provider by signing in, in their browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    /// The provider mints a key for the app, proved with PKCE (S256), the browser coming back to
    /// a listener on this machine: no client registered, no secret, no token to refresh.
    ///
    /// The page takes `callback_url`, `code_challenge`, `code_challenge_method`, `state` and
    /// `key_label`; it comes back with `code` and `state`; the exchange is a JSON `POST` of
    /// `code`, `code_verifier` and `code_challenge_method`, answered with `{"key": …}`.
    KeyByPkce {
        /// The page where the user approves.
        authorize: &'static str,
        /// The path of the exchange, under the provider's URL.
        exchange: &'static str,
        /// The page of one key, where its owner revokes it: this, then the SHA-256 of the key in
        /// lowercase hexadecimal.
        key_page: &'static str,
    },
}

/// Every provider known by name.
///
/// OpenRouter's mark (`assets/openrouter.svg`): the glyph of its
/// [brand assets](https://openrouter.ai/brand), in a square view box, drawn in the two colours
/// that page gives it: Ink on light backgrounds, Cloud on dark ones. OpenRouter's trademark, used
/// to name its service; not to be stretched, recoloured or remixed.
pub const KNOWN: &[KnownProvider] = &[KnownProvider {
    id: "openrouter",
    name: "OpenRouter",
    url: "https://openrouter.ai/api",
    forms: &[ApiForm::OpenAi],
    mark: include_bytes!("../assets/openrouter.svg"),
    color_light: 0x03_08_0A,
    color_dark: 0xFC_FC_FE,
    sign_in: Some(SignIn::KeyByPkce {
        authorize: "https://openrouter.ai/auth",
        exchange: "/v1/auth/keys",
        key_page: "https://openrouter.ai/keys/",
    }),
}];

impl KnownProvider {
    /// The known provider `id`.
    #[must_use]
    pub fn by_id(id: &str) -> Option<&'static Self> {
        KNOWN.iter().find(|known| known.id == id)
    }

    /// The known provider at `url` (as stored).
    #[must_use]
    pub fn at(url: &str) -> Option<&'static Self> {
        KNOWN.iter().find(|known| known.url == url)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::{normalize_url, valid_id};

    #[test]
    fn every_known_provider_can_be_one_of_providers_toml() {
        let mut ids = HashSet::new();
        for known in KNOWN {
            assert!(valid_id(known.id) && ids.insert(known.id), "{}", known.id);
            assert_eq!(normalize_url(known.url).unwrap(), known.url, "stored as written");
            assert!(known.url.starts_with("https://"), "{}", known.url);
            assert!(!known.forms.is_empty() && !known.name.is_empty());
            assert!(std::str::from_utf8(known.mark).unwrap().starts_with("<svg"));
            if let Some(SignIn::KeyByPkce {
                authorize,
                exchange,
                key_page,
            }) = known.sign_in
            {
                assert!(authorize.starts_with("https://") && key_page.starts_with("https://"));
                assert!(exchange.starts_with('/'));
            }
            assert_eq!(KnownProvider::by_id(known.id), Some(known));
            assert_eq!(KnownProvider::at(known.url), Some(known));
        }
        assert_eq!(KnownProvider::by_id("acme"), None);
    }
}
