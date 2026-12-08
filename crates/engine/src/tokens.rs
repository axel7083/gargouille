use futures::future::BoxFuture;
use gargouille_platform::Keychain;
use gargouille_source::TokenUse;

use crate::{Error, Result};

/// Where the engine reads tokens: the system keychain, a fake in tests.
pub trait TokenStore: Send + Sync {
    /// The secret stored under `account`.
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Result<Option<String>>>;
}

impl TokenStore for Keychain {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        let (keychain, account) = (*self, account.to_owned());
        Box::pin(async move {
            // The system store may block (macOS and Windows calls are synchronous; a prompt can
            // wait on the user): never on a runtime worker.
            tokio::task::spawn_blocking(move || futures::executor::block_on(keychain.get(&account)))
                .await
                .map_err(|_| Error::Stopped)?
                .map_err(|error| Error::Secrets(error.to_string()))
        })
    }
}

/// The keychain account of a connection's token: `<id>` to read, `<id>:write` to write.
#[must_use]
pub fn account(connection: &str, usage: TokenUse) -> String {
    match usage {
        TokenUse::Read => connection.to_owned(),
        TokenUse::Write => format!("{connection}:write"),
    }
}

/// A connection's tokens, read once when connecting: sources ask synchronously.
#[derive(Default)]
pub(crate) struct Tokens {
    read: Option<String>,
    write: Option<String>,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print a token: only whether there is one.
        f.debug_struct("Tokens")
            .field("read", &self.read.is_some())
            .field("write", &self.write.is_some())
            .finish()
    }
}

impl Tokens {
    /// A token given, to read and write with: a connection being tested, not stored.
    pub(crate) fn given(token: Option<String>) -> Self {
        Self {
            read: token,
            write: None,
        }
    }

    pub(crate) async fn load(store: &dyn TokenStore, connection: &str) -> Result<Self> {
        Ok(Self {
            read: store.get(&account(connection, TokenUse::Read)).await?,
            write: store.get(&account(connection, TokenUse::Write)).await?,
        })
    }
}

impl gargouille_source::Secrets for Tokens {
    fn token(&self, _connection: &str, usage: TokenUse) -> Option<String> {
        match usage {
            TokenUse::Read => self.read.clone(),
            // The write token falls back to the read one: one token can do both.
            TokenUse::Write => self.write.clone().or_else(|| self.read.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use gargouille_source::Secrets as _;

    use super::*;

    #[test]
    fn the_write_token_falls_back_to_the_read_one() {
        let tokens = Tokens {
            read: Some("r".into()),
            write: None,
        };
        assert_eq!(tokens.token("github", TokenUse::Write).as_deref(), Some("r"));
        assert_eq!(account("github", TokenUse::Write), "github:write");
    }

    #[test]
    fn tokens_never_print() {
        let tokens = Tokens {
            read: Some("secret-read".into()),
            write: Some("secret-write".into()),
        };
        let printed = format!("{tokens:?}");
        assert!(!printed.contains("secret"), "{printed}");
    }
}
