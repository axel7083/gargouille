//! The repositories a new session can work in, as its picker reads them: the clones on this
//! machine, then the repositories the connections list that are not cloned here
//! ([`Engine::repository_choices`]). Shared by every draft that shows them, read once when the
//! first one asks, and again when the clones found change ([`Changed::LocalClones`]).
//!
//! [`Changed::LocalClones`]: gargouille_engine::Changed::LocalClones

use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::agent::RepositoryChoice;
use gpui_kit::{Context, SharedString, Task};

/// What was read of the repositories a new session can work in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoicesRead {
    /// On their way, read for the first time.
    Reading,
    /// Read: the clones first, then the repositories not cloned.
    Read(Arc<[RepositoryChoice]>),
    /// Why they could not be read.
    Failed(SharedString),
}

/// The repositories a new session can work in, kept current while a draft shows them.
pub struct RepositoryChoices {
    engine: Arc<Engine>,
    read: ChoicesRead,
    reading: Option<Task<()>>,
    /// Read again once the read going on answers: something changed meanwhile.
    again: bool,
}

impl std::fmt::Debug for RepositoryChoices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepositoryChoices")
            .field("read", &self.read)
            .finish_non_exhaustive()
    }
}

impl RepositoryChoices {
    /// The choices `engine` gives, read now.
    pub(super) fn new(engine: Arc<Engine>, cx: &mut Context<Self>) -> Self {
        let mut choices = Self {
            engine,
            read: ChoicesRead::Reading,
            reading: None,
            again: false,
        };
        choices.refresh(cx);
        choices
    }

    /// What was read; the last list while it is read again.
    #[must_use]
    pub fn read(&self) -> &ChoicesRead {
        &self.read
    }

    /// Reads them again (the clones as the engine keeps them); once the read going on answers,
    /// when one is.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        let call = self.engine.repository_choices(false);
        self.reading = Some(cx.spawn(async move |choices, cx| {
            let read = call.await;
            let _ = choices.update(cx, |choices, cx| {
                choices.reading = None;
                match read {
                    Ok(read) => choices.read = ChoicesRead::Read(read.into()),
                    // A list read before stays: what failed is only this read.
                    Err(error) if !matches!(choices.read, ChoicesRead::Read(_)) => {
                        choices.read = ChoicesRead::Failed(super::explain_git(&error));
                    }
                    Err(error) => tracing::warn!("cannot read the repositories again: {error}"),
                }
                cx.notify();
                if std::mem::take(&mut choices.again) {
                    choices.refresh(cx);
                }
            });
        }));
    }
}
