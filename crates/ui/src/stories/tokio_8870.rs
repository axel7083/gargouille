//! tokio-rs/tokio#8870, "rt: handle panicking `LocalSet` waker in `wake_by_val`": the real public
//! pull request the code-review stories show.

use crate::ChangedFile;

pub(super) const HARNESS: &str = "tokio/src/runtime/task/harness.rs";
pub(super) const MOD: &str = "tokio/src/runtime/task/mod.rs";
pub(super) const LOCAL: &str = "tokio/src/task/local.rs";
pub(super) const TEST: &str = "tokio/tests/task_local_set.rs";

/// The pull request's four files, with what you have seen of them.
pub(super) fn tokio_files() -> Vec<ChangedFile> {
    vec![
        ChangedFile::new(HARNESS, 10, 6).comments(1),
        ChangedFile::new(MOD, 1, 0).viewed(true),
        ChangedFile::new(LOCAL, 8, 3).comments(5),
        ChangedFile::new(TEST, 47, 0),
    ]
}
