# Guidelines

Where a tool can enforce a rule, it does; the column says which.

| Rule | Enforced by |
|---|---|
| No `unsafe`, anywhere ([decision](decisions/0001-no-unsafe.md)) | `unsafe_code = "forbid"` |
| Every public item is documented | `missing_docs = "deny"` |
| Clippy `all` and `pedantic`; an exception is listed in `Cargo.toml` with its reason, not as a scattered `#[allow]` | clippy `-D warnings` |
| No configuration or test hook from environment variables | clippy `disallowed-methods` (`std::env::var*`) |
| Formatting | `rustfmt` (`max_width = 120`) |
| A maintained crate over our own code | review, [dependencies](dependencies.md), `cargo deny` |
| One crate per capability once its state and boundary merit it; no catch-all `shared` crate; group by capability, not by `models/`, `views/` | review |
