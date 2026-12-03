//! Sessions' transcripts written to the store as their agents' events arrive: one queue, in the
//! order the events were published, written by one task in batches (what queued up meanwhile, in
//! one transaction), each batch's changes published like the inbox's.
//!
//! When the engine is dropped (the app quits), the queue takes nothing more, and what it holds is
//! written before the runtime stops ([`Queue::drain`]), for a while at most: what is still not
//! written past it is lost, and logged. The wait is a plain thread wait, never a runtime's: a drop
//! inside async code neither panics nor waits for longer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use gargouille_model::Timestamp;
use gargouille_model::agent::{PermissionAnswer, QuestionAnswer, RequestId, SessionKey, Update};
use gargouille_store::{Commit, Store};
use tokio::sync::{broadcast, mpsc, oneshot};

/// How many records one transaction writes at most.
const BATCH: usize = 1024;

/// Something to write about a session.
enum Record {
    /// What its agent told.
    Update(SessionKey, Update, Timestamp),
    /// The user's prompt.
    UserMessage(SessionKey, String, Timestamp),
    /// The user's answer to a permission request.
    PermissionAnswer(SessionKey, RequestId, PermissionAnswer, Timestamp),
    /// The user's answer to a question.
    QuestionAnswer(SessionKey, RequestId, QuestionAnswer, Timestamp),
    /// Everything queued before is written: tell.
    Flush(oneshot::Sender<()>),
    /// The same, told to a thread waiting outside the runtime ([`Queue::drain`]).
    Drain(std::sync::mpsc::Sender<()>),
}

/// Where what is written about sessions goes.
#[derive(Clone)]
pub(crate) struct Queue {
    sender: mpsc::UnboundedSender<Record>,
    /// Records are taken: until the engine is dropped.
    open: Arc<AtomicBool>,
    /// Records taken and not written yet.
    pending: Arc<AtomicUsize>,
}

impl Queue {
    /// The queue, and its writer: run it on the engine's runtime. It ends with the last queue.
    pub(crate) fn new(
        store: Arc<Store>,
        changes: broadcast::Sender<Commit>,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let (sender, receiver) = mpsc::unbounded_channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let queue = Self {
            sender,
            open: Arc::new(AtomicBool::new(true)),
            pending: Arc::clone(&pending),
        };
        (queue, write(receiver, store, changes, pending))
    }

    pub(crate) fn update(&self, session: SessionKey, update: Update) {
        self.send(Record::Update(session, update, Timestamp::now()));
    }

    pub(crate) fn user_message(&self, session: SessionKey, text: String) {
        self.send(Record::UserMessage(session, text, Timestamp::now()));
    }

    pub(crate) fn permission_answer(&self, session: SessionKey, request: RequestId, answer: PermissionAnswer) {
        self.send(Record::PermissionAnswer(session, request, answer, Timestamp::now()));
    }

    pub(crate) fn question_answer(&self, session: SessionKey, request: RequestId, answer: QuestionAnswer) {
        self.send(Record::QuestionAnswer(session, request, answer, Timestamp::now()));
    }

    /// Resolves once everything queued before is written (or the writer stopped).
    pub(crate) async fn flush(&self) {
        let (done, written) = oneshot::channel();
        self.send(Record::Flush(done));
        let _ = written.await;
    }

    /// Records taken and not written yet.
    pub(crate) fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }

    /// The engine is dropped: takes nothing more, and waits (`wait` at most, on this thread, never
    /// a runtime's) until what was taken is written. What is still not written past it is logged:
    /// it is lost with the runtime.
    pub(crate) fn drain(&self, wait: Duration) {
        self.open.store(false, Ordering::Release);
        let (done, drained) = std::sync::mpsc::channel();
        if self.sender.send(Record::Drain(done)).is_err() {
            return;
        }
        if drained.recv_timeout(wait).is_err() {
            let lost = self.pending();
            if lost > 0 {
                tracing::warn!("{lost} updates of agent sessions not written in {wait:?}: they are lost");
            }
        }
    }

    fn send(&self, record: Record) {
        let counted = !matches!(record, Record::Flush(_) | Record::Drain(_));
        if !self.open.load(Ordering::Acquire) {
            // Dropping: nothing more is taken (a flush resolves at once).
            if counted {
                tracing::debug!("the engine is stopping: an update of an agent session is not written");
            }
            return;
        }
        if counted {
            self.pending.fetch_add(1, Ordering::AcqRel);
        }
        // The writer stops with the runtime only: then nothing is written any more.
        if self.sender.send(record).is_err() && counted {
            self.pending.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

async fn write(
    mut receiver: mpsc::UnboundedReceiver<Record>,
    store: Arc<Store>,
    changes: broadcast::Sender<Commit>,
    pending: Arc<AtomicUsize>,
) {
    while let Some(first) = receiver.recv().await {
        let mut batch = vec![first];
        while batch.len() < BATCH {
            match receiver.try_recv() {
                Ok(record) => batch.push(record),
                Err(_) => break,
            }
        }
        let (mut flushed, mut drained) = (Vec::new(), Vec::new());
        let mut records = Vec::with_capacity(batch.len());
        for record in batch {
            match record {
                Record::Flush(done) => flushed.push(done),
                Record::Drain(done) => drained.push(done),
                record => records.push(record),
            }
        }
        if !records.is_empty() {
            let store = Arc::clone(&store);
            let count = records.len();
            let commits = tokio::task::spawn_blocking(move || written(&store, &records)).await;
            pending.fetch_sub(count, Ordering::AcqRel);
            let Ok(commits) = commits else {
                return;
            };
            for commit in commits {
                if !commit.changes.is_empty() {
                    let _ = changes.send(commit);
                }
            }
        }
        for done in flushed {
            let _ = done.send(());
        }
        for done in drained {
            let _ = done.send(());
        }
    }
}

/// Writes `records` in one transaction; when it fails, one at a time, so that one that cannot be
/// written loses only itself.
fn written(store: &Store, records: &[Record]) -> Vec<Commit> {
    match store.write(|w| apply(w, records)) {
        Ok(((), commit)) => vec![commit],
        Err(error) => {
            tracing::warn!("cannot store what agents told at once, one at a time: {error}");
            records
                .iter()
                .filter_map(|record| match store.write(|w| apply(w, std::slice::from_ref(record))) {
                    Ok(((), commit)) => Some(commit),
                    Err(error) => {
                        tracing::warn!("cannot store what an agent told: {error}");
                        None
                    }
                })
                .collect()
        }
    }
}

fn apply(writer: &mut gargouille_store::Writer<'_>, records: &[Record]) -> gargouille_store::Result<()> {
    for record in records {
        match record {
            Record::Update(session, update, at) => writer.apply_update(*session, update, *at)?,
            Record::UserMessage(session, text, at) => writer.add_user_message(*session, text, *at)?,
            Record::PermissionAnswer(session, request, answer, at) => {
                writer.record_permission_answer(*session, *request, answer, *at)?;
            }
            Record::QuestionAnswer(session, request, answer, at) => {
                writer.record_question_answer(*session, *request, answer, *at)?;
            }
            Record::Flush(_) | Record::Drain(_) => {}
        }
    }
    Ok(())
}
