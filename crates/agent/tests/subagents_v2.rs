//! The tests of `subagents.rs`, against the fake agent speaking ACP v2 (`--protocol 2`): the same
//! behaviour through the v2 adapter.

/// The fake agent speaks v2 too.
const OVER_V2: bool = true;

#[path = "subagents.rs"]
mod suite;
