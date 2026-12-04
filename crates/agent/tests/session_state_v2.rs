//! The tests of `session_state.rs`, against the fake agent speaking ACP v2 (`--protocol 2`): the same
//! behaviour through the v2 adapter.

/// The fake agent speaks v2 too.
const OVER_V2: bool = true;

#[path = "session_state.rs"]
mod suite;
