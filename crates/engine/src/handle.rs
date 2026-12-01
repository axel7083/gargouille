use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::sync::oneshot;

use crate::{Error, Result};

/// The result of an engine call, to await on **any** executor: gpui's, `futures::executor`, tokio.
///
/// The work runs on the engine's own runtime; this only waits for its answer, so awaiting it never
/// needs a tokio reactor and never blocks a UI thread.
#[derive(Debug)]
#[must_use = "the call's result is only known by awaiting its handle"]
pub struct Handle<T> {
    receiver: oneshot::Receiver<Result<T>>,
}

impl<T: Send + 'static> Handle<T> {
    /// Runs `work` on `runtime` and returns its handle.
    pub(crate) fn spawn<F>(runtime: &tokio::runtime::Handle, work: F) -> Self
    where
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let (sender, receiver) = oneshot::channel();
        runtime.spawn(async move {
            // The caller may have dropped the handle: then nobody wants the answer.
            let _ = sender.send(work.await);
        });
        Self { receiver }
    }
}

impl<T> Future for Handle<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.receiver)
            .poll(cx)
            .map(|answer| answer.unwrap_or(Err(Error::Stopped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_is_awaited_outside_tokio() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let handle = Handle::spawn(runtime.handle(), async {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            Ok(42)
        });
        // A plain executor, as gpui's foreground or the CLI would use: no tokio context here.
        assert_eq!(futures::executor::block_on(handle).unwrap(), 42);
    }

    #[test]
    fn a_stopped_engine_answers_with_an_error() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle: Handle<()> = Handle::spawn(runtime.handle(), std::future::pending());
        drop(runtime);
        assert!(matches!(futures::executor::block_on(handle), Err(Error::Stopped)));
    }
}
