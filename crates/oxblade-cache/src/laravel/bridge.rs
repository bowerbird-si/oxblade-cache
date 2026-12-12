//! Reaching the cache repository's async methods from a synchronous view render.

use std::{
    cell::Cell,
    future::Future,
    sync::{
        LazyLock,
        mpsc::{RecvTimeoutError, sync_channel},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

use laravel::context::Context as LaravelContext;
use tokio::runtime::{Builder, Handle, Runtime, RuntimeFlavor};

const WAIT: Duration = Duration::from_secs(5);

// The store may need both I/O and timers. Keep it independent of the runtime driving the render.
static STORE_RUNTIME: LazyLock<std::io::Result<Runtime>> = LazyLock::new(|| {
    Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("oxblade-cache")
        .enable_all()
        .build()
});

thread_local! {
    static OFF_RUNTIME: Cell<bool> = const { Cell::new(false) };
}

fn can_wait() -> bool {
    OFF_RUNTIME.with(Cell::get)
        || Handle::try_current().is_ok_and(|handle| handle.runtime_flavor() == RuntimeFlavor::MultiThread)
}

/// Why an operation did not finish, with the store's name.
#[derive(Debug)]
pub(crate) enum Refusal<'a> {
    BeforePoll(&'a str),
    AfterPoll(&'a str),
    TimedOut(&'a str),
    Start(&'a str, &'a std::io::Error),
    Stopped(&'a str),
}

/// Polls an immediate store on the render thread, or sends the operation to the store runtime.
pub(crate) fn run<'a, F>(future: F, at_once: bool, store: &'a str) -> Result<F::Output, Refusal<'a>>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let mut future = Box::pin(future);
    if at_once {
        if let Poll::Ready(output) = future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return Ok(output);
        }
        if !can_wait() {
            return Err(Refusal::AfterPoll(store));
        }
    } else if !can_wait() {
        return Err(Refusal::BeforePoll(store));
    }

    let context = LaravelContext::current().ok_or(Refusal::BeforePoll(store))?;
    let runtime = STORE_RUNTIME
        .as_ref()
        .map_err(|error| Refusal::Start(store, error))?;
    wait(runtime, context.scope(future), WAIT, store)
}

fn wait<'a, F>(
    runtime: &Runtime,
    future: F,
    limit: Duration,
    store: &'a str,
) -> Result<F::Output, Refusal<'a>>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let (send, receive) = sync_channel(1);
    let task = runtime.spawn(async move {
        let _ = send.send(future.await);
    });
    // On a spawned multi-thread worker, hand off the scheduler core so waiting on
    // the store cannot starve I/O tasks (such as a shared Redis connection) running
    // on the application's runtime.
    let on_worker = !OFF_RUNTIME.with(Cell::get)
        && Handle::try_current()
            .is_ok_and(|handle| handle.runtime_flavor() == RuntimeFlavor::MultiThread)
        && tokio::task::try_id().is_some();
    let received = if on_worker {
        tokio::task::block_in_place(|| receive.recv_timeout(limit))
    } else {
        receive.recv_timeout(limit)
    };
    match received {
        Ok(output) => Ok(output),
        Err(RecvTimeoutError::Disconnected) => Err(Refusal::Stopped(store)),
        Err(RecvTimeoutError::Timeout) => {
            task.abort();
            Err(Refusal::TimedOut(store))
        }
    }
}

/// Sets the current thread's flag for the duration of a render.
pub(crate) fn off_runtime<T>(render: impl FnOnce() -> T) -> T {
    struct Reset(bool);

    impl Drop for Reset {
        fn drop(&mut self) {
            OFF_RUNTIME.with(|flag| flag.set(self.0));
        }
    }

    let _reset = Reset(OFF_RUNTIME.with(|flag| flag.replace(true)));
    render()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_has_a_deadline_and_cancels_the_store_task() {
        let runtime = STORE_RUNTIME.as_ref().unwrap();
        struct NotifyOnDrop(std::sync::mpsc::Sender<()>);
        impl Drop for NotifyOnDrop {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }

        let (send, receive) = std::sync::mpsc::channel();
        let notify = NotifyOnDrop(send);
        let never = async move {
            let _notify = notify;
            std::future::pending::<()>().await;
        };
        assert!(matches!(
            wait(runtime, never, Duration::from_millis(20), "test"),
            Err(Refusal::TimedOut("test"))
        ));
        receive.recv_timeout(Duration::from_secs(2)).unwrap();
    }
}
