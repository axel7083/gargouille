//! Briefs (#41) of the open items of the inbox (an event feed's, #418) that need the user, in a task of their own woken after each
//! round of background details reads and when an item is opened (taken first); rounds asked for
//! while one runs make one more, not one each. Items of a connection not connected are left as they
//! are. Each brief: the rules first ([`gargouille_brief::rules`]), then, when `providers.toml` gives the
//! `brief` role a model, a call to it with a schema, then the guard; never over ACP. Without a
//! model only the rules run, and no text is written.
//!
//! An item is briefed again only when what its brief is asked from changes (its fingerprint: the
//! prompt, the model, the actions offered with what they carry, the prompt's version); a brief
//! asked from the same still holds for the
//! item's newer versions. A round calls the model in batches of [`MAX_CALLS_PER_ROUND`] items (the
//! newest first, the one just opened next), batch after batch until none is due, and for none once
//! [`MAX_CALLS_PER_DAY`] calls were sent in the last day: the others keep the rules' brief while
//! they wait. A call that gave no answer is tried again after [`RETRY_AFTER`]; an answer the guard
//! refused, only when the item changes; both at once when the user asks
//! ([`crate::Engine::retry_briefs`]). How far a round is, and which briefs failed, is in
//! [`crate::Status::briefs`].
//!
//! A round that wrote a brief prunes the earlier ones the improvement loop's eval sets will not
//! need: a brief the user did something with (accepted, edited, corrected, rated) is kept, and so
//! are each item's [`KEPT_PER_ITEM`] latest; the others go with their `ignored` outcome.

use std::time::Duration;

use gargouille_brief::{Facts, Found, Group, Outcome, PROMPT_VERSION, Rule, Suggested, Written};
use gargouille_llm::Role;
use gargouille_model::{Care, ItemKey, ItemState, Timestamp};
use gargouille_store::{BriefRow, NewBrief, WrittenRow};

use crate::{Result, Shared, agents, inbox, models};

/// The most items a batch of a round asks the model about.
pub(crate) const MAX_CALLS_PER_ROUND: usize = 4;

/// The most brief calls sent in a day (the last 24 hours).
pub(crate) const MAX_CALLS_PER_DAY: u64 = 200;

/// How long a call that gave no answer waits before it is tried again.
pub(crate) const RETRY_AFTER: Duration = Duration::from_mins(30);

/// How many of an item's latest briefs pruning keeps ([`gargouille_store::Writer::prune_briefs`]):
/// its brief and the two before it. Those the user did something with are kept whatever their age.
pub(crate) const KEPT_PER_ITEM: usize = 3;

/// The most of an item's text a prompt holds (12 KiB): enough for a brief, cheap to send.
const MAX_ITEM_BYTES: usize = 12 * 1024;

/// An item's brief, as the inbox and the item's page show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemBrief {
    /// Its id, for [`crate::Engine::record_outcome`].
    pub id: i64,
    /// What the rules found.
    pub rule: Option<Rule>,
    /// Where it puts the item: the model's say, or the rules'.
    pub group: Option<Group>,
    /// What it suggests, as the source offered it: the model's, or the rules'.
    pub actions: Vec<Suggested>,
    /// What the model wrote; none without a model (or when its answer was refused).
    pub written: Option<BriefText>,
    /// When it was written.
    pub at: Timestamp,
}

/// What the model wrote of an item, once guarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefText {
    /// One line.
    pub title: String,
    /// A sentence or two.
    pub body: String,
    /// Why it is here.
    pub why: String,
    /// The model that wrote it.
    pub model: String,
}

impl ItemBrief {
    /// The brief `row` stores; none when it says nothing (no rule held, no text).
    pub(crate) fn of(row: &BriefRow) -> Option<Self> {
        let rule = row.rule.as_deref().and_then(Rule::parse);
        let written = row.written.as_ref().map(|written| BriefText {
            title: written.title.clone(),
            body: written.body.clone(),
            why: written.why.clone(),
            model: written.model.clone(),
        });
        if rule.is_none() && written.is_none() {
            return None;
        }
        Some(Self {
            id: row.id,
            rule,
            group: row.group.as_deref().and_then(Group::parse),
            actions: serde_json::from_str(&row.actions).unwrap_or_default(),
            written,
            at: row.at,
        })
    }
}

/// Where the briefs a model writes stand, for the status bar: published by each round of briefs
/// as it goes ([`crate::Status::briefs`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BriefsStatus {
    /// The items whose brief is still to be written by the round running, in order.
    pub queued: Vec<ItemKey>,
    /// The item whose brief is being written.
    pub writing: Option<ItemKey>,
    /// How many briefs the round running asked the model for so far, answered or not.
    pub written: usize,
    /// The open items that need the user whose brief the model did not write (no answer, or an
    /// answer refused), once no round runs: [`crate::Engine::retry_briefs`] asks again.
    pub failed: Vec<ItemKey>,
}

impl BriefsStatus {
    /// The briefs of the round running: written, being written and queued; 0 when none runs.
    #[must_use]
    pub fn total(&self) -> usize {
        self.written + usize::from(self.writing.is_some()) + self.queued.len()
    }

    /// Whether briefs are being written.
    #[must_use]
    pub fn running(&self) -> bool {
        self.writing.is_some() || !self.queued.is_empty()
    }
}

/// Item `key` was just opened (its details read): briefed next by the round running, or first by
/// the next round, which is woken; rounds asked for while one runs make one more round, not one
/// each.
pub(crate) fn opened(shared: &Shared, key: ItemKey) {
    *shared
        .briefs_first
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(key);
    shared.briefs_wake.notify_one();
}

/// The briefs that failed are written again, in a round of their own.
pub(crate) async fn retry(shared: &Shared) {
    let failed = shared.status.borrow().briefs.failed.clone();
    shared
        .briefs_retry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .extend(failed);
    round(shared).await;
}

/// Briefs in the background each time a round is asked for ([`opened`], a round of details).
pub(crate) async fn in_background(shared: std::sync::Arc<Shared>) {
    loop {
        shared.briefs_wake.notified().await;
        round(&shared).await;
    }
}

/// Briefs the open items that need the user whose brief is due, a batch of calls after the
/// other until none is left (or the day's calls are spent), then says which failed.
pub(crate) async fn round(shared: &Shared) {
    let _round = shared.briefs_round.lock().await;
    let mut written = 0;
    let mut wrote = false;
    loop {
        match run(shared, &mut written).await {
            Ok(batch) => {
                wrote |= batch.wrote;
                if !batch.more {
                    break;
                }
            }
            Err(error) => {
                tracing::warn!("cannot brief the items that need the user: {error}");
                break;
            }
        }
    }
    let failed = failed(shared).await.unwrap_or_else(|error| {
        tracing::warn!("cannot tell which briefs failed: {error}");
        Vec::new()
    });
    shared.status.send_modify(|status| {
        status.briefs = BriefsStatus {
            failed,
            ..BriefsStatus::default()
        };
    });
    // Only a new brief makes one more to prune; nothing the user sees changes.
    if wrote {
        match shared
            .store(|store| store.write(|w| w.prune_briefs(KEPT_PER_ITEM)))
            .await
        {
            Ok((removed, _)) if removed > 0 => tracing::debug!("briefs: pruned {removed} earlier ones"),
            Ok(_) => {}
            Err(error) => tracing::warn!("cannot prune the earlier briefs: {error}"),
        }
    }
}

/// The open items of the inbox that need the user, the newest first.
async fn open_needing(shared: &Shared) -> Result<(Vec<inbox::InboxRow>, inbox::Known)> {
    let (entries, known) = inbox::event_entries(shared).await?;
    let mut open: Vec<inbox::InboxRow> = inbox::merge(entries, &known)
        .into_iter()
        .filter(|row| {
            row.care == Care::NeedsMe && !row.done && matches!(row.item.state, ItemState::Open | ItemState::Draft)
        })
        .collect();
    open.sort_by_key(|row| std::cmp::Reverse(row.item.updated_at));
    Ok((open, known))
}

/// The open items that need the user whose latest brief the model failed to write.
async fn failed(shared: &Shared) -> Result<Vec<ItemKey>> {
    let (open, known) = open_needing(shared).await?;
    Ok(open
        .into_iter()
        .filter(|row| {
            known
                .briefs
                .get(&row.item.key)
                .is_some_and(|brief| matches!(brief.failure.as_deref(), Some("call" | "guard")))
        })
        .map(|row| row.item.key)
        .collect())
}

/// What a batch did.
struct Batch {
    /// It wrote a brief.
    wrote: bool,
    /// Briefs are left for the next batch: it ran out of calls before the day did, or an item
    /// it did not have was asked first.
    more: bool,
}

/// An item's brief to write.
struct Due {
    /// Its rules' brief, which the model's replaces.
    brief: NewBrief,
    prompt: gargouille_llm::Prompt,
    offered: Vec<gargouille_brief::Offered>,
    /// It already waits for a call (its brief is the rules', with nothing changed since).
    waiting: bool,
}

/// The next brief to write: the one asked first when the batch has it (and calls left), else the
/// next in order.
fn next(shared: &Shared, due: &mut std::collections::VecDeque<Due>, calls_left: bool) -> Option<Due> {
    if calls_left {
        let mut first = shared
            .briefs_first
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = first
            .as_ref()
            .and_then(|first| due.iter().position(|due| &due.brief.item == first))
        {
            *first = None;
            return due.remove(at);
        }
    }
    due.pop_front()
}

/// Briefs what is due, [`MAX_CALLS_PER_ROUND`] calls at most; `written` counts the calls made.
#[allow(
    clippy::too_many_lines,
    reason = "one pass over the items, then one over their calls"
)]
async fn run(shared: &Shared, written: &mut usize) -> Result<Batch> {
    let (mut open, known) = open_needing(shared).await?;
    // The item just opened first: the user is looking at it.
    let first = shared
        .briefs_first
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(at) = first.and_then(|first| open.iter().position(|row| row.item.key == first)) {
        let opened = open.remove(at);
        open.insert(0, opened);
    }
    let retrying = std::mem::take(
        &mut *shared
            .briefs_retry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    // A configuration that cannot be read is no model: the rules still run.
    let choice = models::model(shared, Role::Brief).await.unwrap_or_else(|error| {
        tracing::warn!("briefs: rules only, {error}");
        None
    });
    let mut day_left = match &choice {
        Some(_) => {
            let day_ago = Timestamp(Timestamp::now().0 - 24 * 3600 * 1000);
            let sent = shared
                .store(move |store| store.read(|r| r.llm_calls_since(Role::Brief.as_str(), day_ago)))
                .await?;
            usize::try_from(MAX_CALLS_PER_DAY.saturating_sub(sent)).unwrap_or(usize::MAX)
        }
        None => 0,
    };
    let mut calls_left = day_left.min(MAX_CALLS_PER_ROUND);
    let model_name = choice.as_ref().map_or("rules", |choice| choice.model.as_str());
    let mut due = std::collections::VecDeque::new();
    for row in open {
        let item = row.item;
        let lookup = item.key.clone();
        let details = shared.store(move |store| store.read(|r| r.details(&lookup))).await?;
        let sections = details.map(|details| details.sections);
        // Not connected (yet): nothing it offers is known, its brief stays as it is.
        let Ok(connector) = shared.connector(&item.connection) else {
            continue;
        };
        // Details read in the background come first: a brief written without them would be
        // written again once they are.
        if sections.is_none() && connector.refresh_every(&item, Some(Care::NeedsMe)).is_some() {
            continue;
        }
        let actions = connector.actions(&item, sections.as_deref().unwrap_or_default());
        let found = gargouille_brief::rules(&Facts {
            item: &item,
            reason: row.reason,
            by_me: row.by_me,
            sections: sections.as_deref().unwrap_or_default(),
            actions: &actions,
        });
        let reference = gargouille_source::reference(&shared.kinds, &item.key);
        let text = agents::context::render(&reference, &item, sections.as_deref(), MAX_ITEM_BYTES).unwrap_or_default();
        let offered = gargouille_brief::offered(&actions, sections.as_deref().unwrap_or_default());
        let prompt = gargouille_brief::prompt(&reference, &text, found.as_ref(), &offered);
        let fingerprint = gargouille_brief::fingerprint(&prompt, model_name, &offered);
        let latest = known.briefs.get(&item.key);
        let mut waiting = false;
        if let Some(latest) = latest.filter(|latest| latest.fingerprint == fingerprint) {
            let retry = match latest.failure.as_deref() {
                // Asked again by the user.
                Some("call" | "guard") if retrying.contains(&item.key) => calls_left > 0,
                // A clock gone back waits; no call left: it would only be written again as waiting.
                Some("call") => {
                    let waited = Timestamp::now().0.saturating_sub(latest.at.0);
                    calls_left > 0 && u128::try_from(waited).is_ok_and(|waited| waited >= RETRY_AFTER.as_millis())
                }
                Some("budget") => {
                    waiting = true;
                    calls_left > 0
                }
                _ => false,
            };
            if !retry {
                if latest.version < item.updated_at {
                    let (id, version) = (latest.id, item.updated_at);
                    let ((), commit) = shared
                        .store(move |store| store.write(|w| w.brief_holds(id, version)))
                        .await?;
                    shared.publish(commit);
                }
                continue;
            }
        }
        due.push_back(Due {
            brief: rules_brief(&item, fingerprint, found.as_ref()),
            prompt,
            offered,
            waiting,
        });
    }

    let mut batch = Batch {
        wrote: false,
        more: false,
    };
    // What the model is to write, this batch and the next ones, as far as the day's calls go.
    let queued = |due: &std::collections::VecDeque<Due>, day_left: usize| -> Vec<ItemKey> {
        due.iter().take(day_left).map(|due| due.brief.item.clone()).collect()
    };
    if choice.is_some() {
        let queued = queued(&due, day_left);
        let written = *written;
        shared.status.send_modify(|status| {
            status.briefs.queued = queued;
            status.briefs.writing = None;
            status.briefs.written = written;
        });
    }
    let mut deferred = Vec::new();
    while let Some(Due {
        mut brief,
        prompt,
        offered,
        waiting,
    }) = next(shared, &mut due, calls_left > 0)
    {
        if let Some(choice) = &choice {
            if calls_left == 0 {
                batch.more |= day_left > 0;
                if day_left > 0 {
                    deferred.push(brief.item.clone());
                }
                // Already written as waiting: nothing to write again.
                if waiting {
                    continue;
                }
                brief.failure = Some("budget".to_owned());
            } else {
                calls_left -= 1;
                day_left -= 1;
                // Told with the count of those before: one change, never a brief counted twice.
                let (writing, queued, count) = (brief.item.clone(), queued(&due, day_left), *written);
                shared.status.send_modify(|status| {
                    status.briefs.writing = Some(writing);
                    status.briefs.queued = queued;
                    status.briefs.written = count;
                });
                ask(shared, &mut brief, prompt, &offered, choice).await;
                *written += 1;
            }
        }
        let (_, commit) = shared.store(move |store| store.write(|w| w.put_brief(&brief))).await?;
        shared.publish(commit);
        batch.wrote = true;
    }
    if choice.is_some() {
        let count = *written;
        shared.status.send_modify(|status| {
            status.briefs.writing = None;
            status.briefs.written = count;
            status.briefs.queued = deferred;
        });
    }
    // Asked first while this batch had nothing of it: the next one takes it.
    batch.more |= shared
        .briefs_first
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some();
    Ok(batch)
}

/// Asks `choice` (the `brief` role's model) `prompt`, `offered` actions to suggest: `brief` takes
/// what it wrote once guarded, or says why it did not.
async fn ask(
    shared: &Shared,
    brief: &mut NewBrief,
    prompt: gargouille_llm::Prompt,
    offered: &[gargouille_brief::Offered],
    choice: &gargouille_llm::ModelChoice,
) {
    let schema = gargouille_brief::schema(offered);
    let answer = models::call(shared, Role::Brief, choice, prompt, schema.clone()).await;
    brief.call = answer.call;
    match answer.result {
        Ok(value) => match gargouille_brief::guard(&value, &schema, offered) {
            Ok(written) => with_text(brief, written, &choice.provider, &choice.model),
            Err(rejected) => {
                brief.failure = Some("guard".to_owned());
                brief.rejected = Some(rejected.to_string());
            }
        },
        Err(error) => {
            tracing::info!("an item's brief gave no answer: {error}");
            brief.failure = Some("call".to_owned());
            brief.rejected = Some(error.to_string());
        }
    }
}

/// The brief of the rules alone: their finding, its group and actions.
fn rules_brief(item: &gargouille_model::Item, fingerprint: String, found: Option<&Found>) -> NewBrief {
    NewBrief {
        item: item.key.clone(),
        version: item.updated_at,
        fingerprint,
        rule: found.map(|found| found.rule.as_str().to_owned()),
        group: found.map(|found| found.group.as_str().to_owned()),
        actions: serde_json::to_string(&found.map_or_else(Vec::new, |found| found.actions.clone()))
            .unwrap_or_else(|_| "[]".to_owned()),
        written: None,
        call: None,
        failure: None,
        rejected: None,
        at: Timestamp::now(),
    }
}

/// `brief` with what model `model` of `provider` wrote: its text, its group and its actions.
fn with_text(brief: &mut NewBrief, written: Written, provider: &str, model: &str) {
    brief.group = Some(written.group.as_str().to_owned());
    brief.actions = serde_json::to_string(&written.actions).unwrap_or_else(|_| "[]".to_owned());
    brief.written = Some(WrittenRow {
        title: written.title,
        body: written.body,
        why: written.why,
        prompt_version: PROMPT_VERSION.to_owned(),
        provider: provider.to_owned(),
        model: model.to_owned(),
    });
}

/// Records what the user did with brief `brief`.
pub(crate) async fn record_outcome(shared: &Shared, brief: i64, outcome: Outcome) -> Result<()> {
    let ((), commit) = shared
        .store(move |store| {
            store.write(|w| w.record_outcome(brief, outcome.kind(), outcome.detail(), Timestamp::now()))
        })
        .await?;
    shared.publish(commit);
    Ok(())
}
