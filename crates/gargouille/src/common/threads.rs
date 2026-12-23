//! Work the UI thread does not wait on.

/// Resolves with what `asked` answers, awaited on a thread of its own named `name`: what it asks
/// may block (a bus call, a keychain call, a prompt waiting on the user), and the UI thread never
/// waits on one.
///
/// # Errors
///
/// When that thread could not start, or stopped with no answer.
pub(crate) async fn on_its_thread<T: Send + 'static>(
    name: &'static str,
    asked: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let (answer, answered) = futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let _ = answer.send(futures::executor::block_on(asked));
        })
        .map_err(|error| error.to_string())?;
    answered.await.map_err(|_| format!("the {name} call stopped"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_answers_from_a_thread_of_that_name() {
        let named = on_its_thread("asking", async { std::thread::current().name().map(str::to_owned) });
        assert_eq!(futures::executor::block_on(named), Ok(Some("asking".to_owned())));
    }
}
