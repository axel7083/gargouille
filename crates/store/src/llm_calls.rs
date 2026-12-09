//! Gargouille's own model calls, every attempt recorded, and what they cost (migration 9,
//! `sql/user/0009.sql`). Append-only: a call is never changed once recorded, nor is a price; a
//! call's cost is computed once, when it is recorded, from the price known then.

use gargouille_model::Timestamp;
use rusqlite::{OptionalExtension as _, params};

use crate::{Error, Reader, Result, Writer};

/// One attempt of a model call, to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLlmCall {
    /// When it was sent.
    pub at: Timestamp,
    /// What it was for: `brief`, `suggestion`, `next_prompt`…
    pub role: String,
    /// The provider's id.
    pub provider: String,
    /// The API form: `openai`, `anthropic`.
    pub form: String,
    /// The model's id.
    pub model: String,
    /// How the answer's shape was asked for: `schema`, `json`, `prompt`.
    pub mode: String,
    /// Tokens read, when the provider said.
    pub input_tokens: Option<u64>,
    /// Tokens written, when the provider said.
    pub output_tokens: Option<u64>,
    /// How long it took.
    pub duration_ms: u64,
    /// How it ended: `ok`, `invalid`, `refused`, `rate_limited`, `server_error`, `unauthorized`,
    /// `timeout`, `unreachable`, `unsupported`, `failed`.
    pub outcome: String,
    /// What went wrong, never a key.
    pub error: Option<String>,
}

/// A model's price on a provider, from a time on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPrice {
    /// The provider's id.
    pub provider: String,
    /// The model's id.
    pub model: String,
    /// Micro-dollars per million tokens read ($4/MTok: 4 000 000).
    pub input_micros_per_mtok: u64,
    /// Micro-dollars per million tokens written.
    pub output_micros_per_mtok: u64,
    /// Who said: `user`, `provider` (a LiteLLM's `/model/info`).
    pub source: String,
    /// From when.
    pub at: Timestamp,
}

/// One recorded attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmCallRow {
    /// Its id.
    pub id: i64,
    /// Its call: the call's first attempt's id.
    pub call: i64,
    /// Which attempt of its call, from 1.
    pub attempt: u32,
    /// The rest, as recorded.
    pub at: Timestamp,
    /// What it was for.
    pub role: String,
    /// The provider's id.
    pub provider: String,
    /// The API form.
    pub form: String,
    /// The model's id.
    pub model: String,
    /// How the answer's shape was asked for.
    pub mode: String,
    /// Tokens read.
    pub input_tokens: Option<u64>,
    /// Tokens written.
    pub output_tokens: Option<u64>,
    /// The price it was costed with.
    pub price: Option<i64>,
    /// What it cost, in nano-dollars; none without a price or tokens.
    pub cost_nanos: Option<u64>,
    /// How long it took.
    pub duration_ms: u64,
    /// How it ended.
    pub outcome: String,
    /// What went wrong.
    pub error: Option<String>,
}

/// What a day's calls of one role through one provider spent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpendRow {
    /// The day, `YYYY-MM-DD`, at the offset asked.
    pub day: String,
    /// The role.
    pub role: String,
    /// The provider's id.
    pub provider: String,
    /// Calls (a call's attempts count once).
    pub calls: u64,
    /// Attempts, failures and retries included.
    pub attempts: u64,
    /// Attempts that did not end with a valid answer.
    pub failed: u64,
    /// Tokens read.
    pub input_tokens: u64,
    /// Tokens written.
    pub output_tokens: u64,
    /// What the priced attempts cost, in nano-dollars.
    pub cost_nanos: u64,
    /// Attempts with tokens but no price: the cost leaves them out.
    pub unpriced: u64,
}

impl Writer<'_> {
    /// Records a call's attempts, in order; their call is the first one's id, returned. Nothing
    /// is published: no view shows them yet.
    ///
    /// # Errors
    ///
    /// When there is no attempt, or a statement fails.
    pub fn record_llm_call(&mut self, attempts: &[NewLlmCall]) -> Result<i64> {
        if attempts.is_empty() {
            return Err(Error::Unstorable {
                column: "llm_calls",
                reason: "a call has at least one attempt".to_owned(),
            });
        }
        let mut call = None;
        for (index, attempt) in attempts.iter().enumerate() {
            let price: Option<(i64, i64, i64)> = self
                .transaction
                .prepare_cached(
                    "SELECT id, input, output FROM prices WHERE provider = ?1 AND model = ?2 AND at <= ?3
                     ORDER BY at DESC, id DESC LIMIT 1",
                )?
                .query_row(params![attempt.provider, attempt.model, attempt.at.0], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?;
            let cost = match (price, attempt.input_tokens, attempt.output_tokens) {
                (Some((_, input, output)), Some(read), Some(written)) => cost(read, input, written, output),
                _ => None,
            };
            self.transaction
                .prepare_cached(
                    "INSERT INTO llm_calls (call, attempt, at, role, provider, form, model, mode, input_tokens,
                       output_tokens, price, cost, duration, outcome, error)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                )?
                .execute(params![
                    call.unwrap_or(0),
                    i64::try_from(index + 1).unwrap_or(i64::MAX),
                    attempt.at.0,
                    attempt.role,
                    attempt.provider,
                    attempt.form,
                    attempt.model,
                    attempt.mode,
                    attempt.input_tokens.map(signed),
                    attempt.output_tokens.map(signed),
                    // The price it was costed with: none when no cost was computed.
                    cost.and(price.map(|(id, _, _)| id)),
                    cost,
                    signed(attempt.duration_ms),
                    attempt.outcome,
                    attempt.error,
                ])?;
            if call.is_none() {
                let id = self.transaction.last_insert_rowid();
                self.transaction
                    .execute("UPDATE llm_calls SET call = ?1 WHERE id = ?1", [id])?;
                call = Some(id);
            }
        }
        Ok(call.unwrap_or_default())
    }

    /// Adds a price; the prices before it stay, for the calls costed with them.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn add_price(&mut self, price: &NewPrice) -> Result<i64> {
        self.transaction.execute(
            "INSERT INTO prices (provider, model, input, output, source, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                price.provider,
                price.model,
                signed(price.input_micros_per_mtok),
                signed(price.output_micros_per_mtok),
                price.source,
                price.at.0,
            ],
        )?;
        Ok(self.transaction.last_insert_rowid())
    }
}

impl Reader<'_> {
    /// The latest `limit` attempts, newest first.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn llm_calls(&self, limit: u32) -> Result<Vec<LlmCallRow>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, call, attempt, at, role, provider, form, model, mode, input_tokens, output_tokens, price,
               cost, duration, outcome, error
             FROM llm_calls ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            Ok(LlmCallRow {
                id: row.get(0)?,
                call: row.get(1)?,
                attempt: row.get(2)?,
                at: Timestamp(row.get(3)?),
                role: row.get(4)?,
                provider: row.get(5)?,
                form: row.get(6)?,
                model: row.get(7)?,
                mode: row.get(8)?,
                input_tokens: row.get::<_, Option<i64>>(9)?.map(unsigned),
                output_tokens: row.get::<_, Option<i64>>(10)?.map(unsigned),
                price: row.get(11)?,
                cost_nanos: row.get::<_, Option<i64>>(12)?.map(unsigned),
                duration_ms: unsigned(row.get(13)?),
                outcome: row.get(14)?,
                error: row.get(15)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What the calls sent since `since` spent, per day (at `offset_seconds` from UTC), role and
    /// provider, in that order.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn llm_spend(&self, since: Timestamp, offset_seconds: i32) -> Result<Vec<SpendRow>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT date(at / 1000 + ?2, 'unixepoch') AS day, role, provider, COUNT(DISTINCT call), COUNT(*),
               SUM(outcome <> 'ok'), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),
               COALESCE(SUM(cost), 0),
               SUM(cost IS NULL AND (input_tokens IS NOT NULL OR output_tokens IS NOT NULL))
             FROM llm_calls WHERE at >= ?1
             GROUP BY day, role, provider ORDER BY day, role, provider",
        )?;
        let rows = statement.query_map(params![since.0, offset_seconds], |row| {
            Ok(SpendRow {
                day: row.get(0)?,
                role: row.get(1)?,
                provider: row.get(2)?,
                calls: unsigned(row.get(3)?),
                attempts: unsigned(row.get(4)?),
                failed: unsigned(row.get(5)?),
                input_tokens: unsigned(row.get(6)?),
                output_tokens: unsigned(row.get(7)?),
                cost_nanos: unsigned(row.get(8)?),
                unpriced: unsigned(row.get(9)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// What `read` tokens at `input` and `written` at `output` (micro-dollars per million) cost, in
/// nano-dollars: exact for whole micro-dollar prices.
fn cost(read: u64, input: i64, written: u64, output: i64) -> Option<i64> {
    let nanos =
        (u128::from(read) * u128::try_from(input).ok()? + u128::from(written) * u128::try_from(output).ok()?) / 1000;
    i64::try_from(nanos).ok()
}

/// SQLite's integers are signed: a count past `i64::MAX` is stored as the most there is.
fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// The tables' checks keep these non-negative.
fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
