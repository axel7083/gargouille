//! LLM providers ([`gargouille_llm`]): `providers.toml` changed in place, each provider's key in
//! the keychain (`provider/<id>`), tests per API form. One change at a time: the file and the
//! keychain are changed together under one lock.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use gargouille_llm::{
    ApiKey, ModelChoice, NewProvider, ProviderConfig, ProviderTest, ProvidersConfig, ProvidersFile, Role, account,
    probe,
};

use crate::{Error, Result, Shared};

/// A provider as configured, and whether its key is in the keychain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredProvider {
    /// What `providers.toml` says.
    pub provider: ProviderConfig,
    /// Its key is in the keychain (a local provider may take none).
    pub has_key: bool,
}

/// What an edit does to a provider's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyChange {
    /// Leaves it as it is.
    Keep,
    /// Stores this one instead.
    Replace(ApiKey),
    /// Removes it: the provider takes no key.
    Remove,
}

impl From<gargouille_llm::Error> for Error {
    fn from(error: gargouille_llm::Error) -> Self {
        match error {
            gargouille_llm::Error::Config(message) => Self::Config(message),
        }
    }
}

/// An empty key is no key.
pub(crate) fn given(key: Option<ApiKey>) -> Option<ApiKey> {
    key.filter(|key| !key.expose().is_empty())
}

/// Runs a call on `providers.toml` on the blocking pool.
async fn file<T: Send + 'static>(
    shared: &Shared,
    call: impl FnOnce(PathBuf) -> Result<T> + Send + 'static,
) -> Result<T> {
    let path = shared.providers.clone();
    tokio::task::spawn_blocking(move || call(path))
        .await
        .map_err(|_| Error::Stopped)?
}

pub(crate) async fn config(shared: &Shared) -> Result<ProvidersConfig> {
    file(shared, |path| Ok(ProvidersConfig::load(&path)?)).await
}

/// Opens the file and applies `change`, without saving: a change refused leaves it as it was.
async fn changed(
    shared: &Shared,
    change: impl FnOnce(&mut ProvidersFile, &ProvidersConfig) -> Result<()> + Send + 'static,
) -> Result<ProvidersFile> {
    Ok(changed_saying(shared, change).await?.0)
}

/// [`changed`], with what `change` says.
async fn changed_saying<T: Send + 'static>(
    shared: &Shared,
    change: impl FnOnce(&mut ProvidersFile, &ProvidersConfig) -> Result<T> + Send + 'static,
) -> Result<(ProvidersFile, T)> {
    file(shared, move |path| {
        let mut file = ProvidersFile::open(&path)?;
        let before = file.config()?;
        let said = change(&mut file, &before)?;
        Ok((file, said))
    })
    .await
}

async fn save(shared: &Shared, changed: ProvidersFile) -> Result<()> {
    file(shared, move |_| Ok(changed.save()?)).await
}

/// Fails with [`Error::UnknownProvider`] when `config` has no provider `id`.
fn known(config: &ProvidersConfig, id: &str) -> Result<()> {
    config
        .provider(id)
        .map(|_| ())
        .ok_or_else(|| Error::UnknownProvider(id.to_owned()))
}

/// Provider `id`'s revision: bumped by every change to it (its entry or its key), so a test
/// that a change overtook does not record what it found with what is no longer there.
fn revision(shared: &Shared, id: &str) -> u64 {
    let revisions = shared.provider_revisions.lock().unwrap_or_else(PoisonError::into_inner);
    revisions.get(id).copied().unwrap_or_default()
}

fn bump(shared: &Shared, id: &str) {
    let mut revisions = shared.provider_revisions.lock().unwrap_or_else(PoisonError::into_inner);
    *revisions.entry(id.to_owned()).or_default() += 1;
}

/// Sets provider `id`'s key as `key` says (none: removed).
async fn set_key(shared: &Shared, id: &str, key: Option<&ApiKey>) -> Result<()> {
    match key {
        Some(key) => shared.tokens.put(&account(id), key.expose()).await,
        None => shared.tokens.remove(&account(id)).await,
    }
}

pub(crate) async fn list(shared: &Shared) -> Result<Vec<ConfiguredProvider>> {
    let config = config(shared).await?;
    let mut providers = Vec::with_capacity(config.providers.len());
    for provider in config.providers {
        let has_key = given(shared.tokens.get(&account(&provider.id)).await?.map(ApiKey::from)).is_some();
        providers.push(ConfiguredProvider { provider, has_key });
    }
    Ok(providers)
}

pub(crate) async fn add(shared: Arc<Shared>, provider: NewProvider, key: Option<ApiKey>) -> Result<()> {
    let _changing = shared.providers_lock.lock().await;
    add_locked(&shared, provider, key, None).await
}

/// Stores `key`, which a sign-in to `known` gave, for the provider at `known`'s URL, recorded as
/// signed in: the one configured, its key replaced, or a new one. Its id. Found and changed
/// under one lock: an edit, a removal or another sign-in meanwhile cannot make it lose the key
/// or add the provider twice.
pub(crate) async fn store_signed_in(
    shared: Arc<Shared>,
    known: &'static gargouille_llm::KnownProvider,
    key: ApiKey,
) -> Result<String> {
    let _changing = shared.providers_lock.lock().await;
    let config = config(&shared).await?;
    if let Some(configured) = config.providers.iter().find(|provider| provider.url == known.url) {
        let provider = NewProvider {
            id: configured.id.clone(),
            name: configured.name.clone(),
            url: configured.url.clone(),
            forms: configured.forms.clone(),
        };
        edit_locked(&shared, provider, KeyChange::Replace(key), Some(known.id)).await?;
        return Ok(configured.id.clone());
    }
    // Its id may name something else (a gateway the user called so).
    let taken = |id: &str| config.providers.iter().any(|provider| provider.id == id);
    // One more candidate than there are providers: one is free.
    let id = std::iter::once(known.id.to_owned())
        .chain((2..config.providers.len() + 3).map(|number| format!("{}-{number}", known.id)))
        .find(|id| !taken(id))
        .expect("more ids than providers");
    let provider = NewProvider {
        id: id.clone(),
        name: known.name.to_owned(),
        url: known.url.to_owned(),
        forms: known.forms.to_vec(),
    };
    add_locked(&shared, provider, Some(key), Some(known.id)).await?;
    Ok(id)
}

/// Adds `provider`, [`Shared::providers_lock`] held; `sign_in`: the known provider a sign-in gave
/// its key for.
async fn add_locked(
    shared: &Shared,
    provider: NewProvider,
    key: Option<ApiKey>,
    sign_in: Option<&'static str>,
) -> Result<()> {
    let id = provider.id.clone();
    let changed = changed(shared, move |file, _| {
        file.add_provider(&provider)?;
        Ok(file.set_sign_in(&provider.id, sign_in)?)
    })
    .await?;
    bump(shared, &id);
    // The key first: a provider in the file never misses the key it was added with.
    let key = given(key);
    if let Some(key) = &key {
        shared.tokens.put(&account(&id), key.expose()).await?;
    }
    if let Err(error) = save(shared, changed).await {
        if key.is_some() {
            let _ = shared.tokens.remove(&account(&id)).await;
        }
        return Err(error);
    }
    Ok(())
}

pub(crate) async fn edit(shared: Arc<Shared>, provider: NewProvider, key: KeyChange) -> Result<()> {
    let _changing = shared.providers_lock.lock().await;
    edit_locked(&shared, provider, key, None).await
}

/// Edits `provider`, [`Shared::providers_lock`] held; `sign_in`: the known provider a sign-in
/// gave the new key for.
async fn edit_locked(
    shared: &Shared,
    provider: NewProvider,
    key: KeyChange,
    sign_in: Option<&'static str>,
) -> Result<()> {
    let id = provider.id.clone();
    // A key typed, or taken away, is no longer the one a sign-in gave; neither is the key of a
    // provider moved to another URL.
    let keeps_sign_in = matches!(key, KeyChange::Keep);
    let changed = changed(shared, move |file, before| {
        known(before, &provider.id)?;
        let moved = before
            .provider(&provider.id)
            .is_some_and(|before| gargouille_llm::normalize_url(&provider.url).ok().as_deref() != Some(&before.url));
        file.edit_provider(&provider)?;
        if sign_in.is_some() || !keeps_sign_in || moved {
            file.set_sign_in(&provider.id, sign_in)?;
        }
        Ok(())
    })
    .await?;
    bump(shared, &id);
    let key = match key {
        KeyChange::Keep => return save(shared, changed).await,
        KeyChange::Replace(key) => given(Some(key)),
        KeyChange::Remove => None,
    };
    // The key first, then the file: a new URL never goes with the old URL's key. When the file
    // cannot be saved, the old key is put back.
    let old = shared.tokens.get(&account(&id)).await?.map(ApiKey::from);
    set_key(shared, &id, key.as_ref()).await?;
    if let Err(error) = save(shared, changed).await {
        let _ = set_key(shared, &id, old.as_ref()).await;
        return Err(error);
    }
    Ok(())
}

pub(crate) async fn remove(shared: Arc<Shared>, id: String) -> Result<()> {
    // Agents reaching their model through it would stop starting: refused, so that the user
    // chooses for them first, rather than their sessions going another way unseen.
    let agents = crate::agents::provider_users(&shared, &id);
    if !agents.is_empty() {
        return Err(Error::ProviderInUse { provider: id, agents });
    }
    let _changing = shared.providers_lock.lock().await;
    let removed = id.clone();
    let (changed, models_named) = changed_saying(&shared, move |file, before| {
        known(before, &removed)?;
        Ok(file.remove_provider(&removed)?)
    })
    .await?;
    bump(&shared, &id);
    save(&shared, changed).await?;
    if models_named {
        // Its models went with it: the briefs follow.
        models_changed(&shared).await;
    }
    // Nothing is left in the keychain for a provider that is gone.
    shared.tokens.remove(&account(&id)).await
}

pub(crate) async fn set_model(shared: Arc<Shared>, role: Option<Role>, choice: Option<ModelChoice>) -> Result<()> {
    let _changing = shared.providers_lock.lock().await;
    let changed = changed(&shared, move |file, before| {
        if let Some(choice) = &choice {
            known(before, &choice.provider)?;
        }
        Ok(file.set_model(role, choice.as_ref())?)
    })
    .await?;
    save(&shared, changed).await?;
    models_changed(&shared).await;
    Ok(())
}

/// `[models]` changed: the briefs are written again with the model now chosen (or by the rules
/// alone), and the frontends told ([`crate::Changed::Models`]; nothing is recorded: it is a
/// file).
async fn models_changed(shared: &Arc<Shared>) {
    // A round of its own, whether the feeds are read in the background or not.
    let briefing = Arc::clone(shared);
    tokio::spawn(async move { crate::briefs::round(&briefing).await });
    shared
        .publish_unrecorded(gargouille_store::Entity::Models, String::new())
        .await;
}

pub(crate) async fn test(shared: Arc<Shared>, id: String) -> Result<ProviderTest> {
    // The provider and its key as one change left them: none is half done.
    let (provider, key, tested_revision) = {
        let _changing = shared.providers_lock.lock().await;
        let config = config(&shared).await?;
        let provider = config
            .provider(&id)
            .cloned()
            .ok_or_else(|| Error::UnknownProvider(id.clone()))?;
        let key = given(shared.tokens.get(&account(&id)).await?.map(ApiKey::from));
        (provider, key, revision(&shared, &id))
    };
    let test = probe(shared.llm.as_ref(), &provider.url, key.as_ref()).await;
    // What it found is recorded, if no change overtook it.
    let _changing = shared.providers_lock.lock().await;
    if revision(&shared, &id) != tested_revision {
        return Ok(test);
    }
    let tested = test.clone();
    file(&shared, move |path| {
        let mut file = ProvidersFile::open(&path)?;
        let now = file.config()?;
        let Some(current) = now.provider(&id) else {
            return Ok(());
        };
        let forms = tested.recorded(&current.forms);
        // A change by hand to the file is not counted: its URL is checked too.
        if current.url == provider.url && forms != current.forms {
            file.set_forms(&id, &forms)?;
            file.save()?;
        }
        Ok(())
    })
    .await?;
    Ok(test)
}

pub(crate) async fn test_new(shared: Arc<Shared>, url: String, key: Option<ApiKey>) -> Result<ProviderTest> {
    let url = gargouille_llm::normalize_url(&url)?;
    Ok(probe(shared.llm.as_ref(), &url, given(key).as_ref()).await)
}
