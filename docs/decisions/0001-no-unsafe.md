# 0001. No unsafe Rust

Date: 2026-12-01. Status: accepted.

## Decision

`unsafe_code = "forbid"` for the whole workspace. Operating-system calls go through maintained
crates with safe APIs.

## Consequences

- `forbid` cannot be overridden by `#[allow]`. The only way out is a separate leaf crate that opts
  out of the workspace lints, and that needs its own decision record explaining why no maintained
  crate does the job.
- Dependencies may use `unsafe` internally; they are chosen by [their own criteria](../dependencies.md).
