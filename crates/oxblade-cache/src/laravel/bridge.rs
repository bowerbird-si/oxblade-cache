//! Reaching the cache repository's async methods from a synchronous view render.
//!
//! `Engine::render` runs on the caller's thread and the application's task-local context stays on that
//! thread. So a cache operation is polled once without waiting, which finishes for the `memory` and
//! `discard` stores; otherwise the thread blocks for it where that is allowed.

use std::{
    cell::Cell,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
    time::Duration,
};

use tokio::runtime::{Handle, RuntimeFlavor};

/// How long one cache operation may wait for its store.
///
/// The bound is cooperative: it fires when the runtime's time driver can run, and it cannot interrupt a
/// poll that does not return.
pub(crate) const WAIT: Duration = Duration::from_secs(5);

thread_local! {
    // Set while a render runs through `render_blocking`.
    static OFF_RUNTIME: Cell<bool> = const { Cell::new(false) };
}

/// The kind of thread that asks for the store.
#[derive(Clone, Copy, PartialEq)]
enum Thread {
    /// A worker of a multi-thread runtime: `block_in_place` can hand off its core.
    Worker,
    /// A blocking-pool thread that `render_blocking` entered: it may simply block.
    OffRuntime,
    /// Anything else: a worker of a single-threaded runtime, or a thread outside any runtime.
    CannotWait,
}

fn thread() -> Thread {
    let Ok(handle) = Handle::try_current() else {
        return Thread::CannotWait;
    };
    if OFF_RUNTIME.with(Cell::get) {
        Thread::OffRuntime
    } else if handle.runtime_flavor() == RuntimeFlavor::MultiThread {
        Thread::Worker
    } else {
        Thread::CannotWait
    }
}

/// Why an operation did not run, with the store's name.
pub(crate) enum Refusal<'a> {
    /// The thread cannot wait and the store is not known to answer at once: nothing was sent.
    BeforePoll(&'a str),
    /// The store did not answer on the first poll and the thread cannot wait: it was started and may
    /// still complete.
    AfterPoll(&'a str),
    /// The store did not answer within [`WAIT`]: it was started and may still complete.
    TimedOut(&'a str),
    /// The runtime was built without the timer that a store waiting for I/O needs: nothing was sent.
    NoTimer(&'a str),
    /// The thread cannot block for the store after it was asked: the render runs inside a `LocalSet`,
    /// which forbids blocking in place, or the runtime has no timer. The operation was started and may
    /// still complete.
    CannotWait(&'a str),
}

/// Runs one cache operation to completion on the current thread.
///
/// `at_once` says the store's configured driver answers without waiting (`memory`, `discard`).
pub(crate) fn run<F: Future>(future: F, at_once: bool, store: &str) -> Result<F::Output, Refusal<'_>> {
    let thread = thread();
    if thread == Thread::CannotWait && !at_once {
        return Err(Refusal::BeforePoll(store));
    }
    // A store that waits for I/O needs the runtime's timer for its own work, so it is not asked on a
    // runtime that has none: its first poll would panic there.
    if !at_once && !has_timer() {
        return Err(Refusal::NoTimer(store));
    }
    let mut future = pin!(future);
    if let Poll::Ready(output) = future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        return Ok(output);
    }
    if thread == Thread::CannotWait {
        return Err(Refusal::AfterPoll(store));
    }
    if !can_wait(thread) {
        return Err(Refusal::CannotWait(store));
    }
    let handle = Handle::try_current().map_err(|_| Refusal::AfterPoll(store))?;
    // `block_on` may not run on a worker unless the scheduler core was handed off first.
    let waited = if thread == Thread::Worker {
        tokio::task::block_in_place(|| handle.block_on(tokio::time::timeout(WAIT, future.as_mut())))
    } else {
        handle.block_on(tokio::time::timeout(WAIT, future.as_mut()))
    };
    match waited {
        Ok(output) => Ok(output),
        Err(_elapsed) => Err(Refusal::TimedOut(store)),
    }
}

/// Sets the current thread's flag for the duration of a render.
pub(crate) fn off_runtime<T>(render: impl FnOnce() -> T) -> T {
    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            OFF_RUNTIME.with(|flag| flag.set(false));
        }
    }

    OFF_RUNTIME.with(|flag| flag.set(true));
    let _reset = Reset;
    render()
}

/// Whether this thread's runtime has its timer enabled.
///
/// Tokio has no way to ask without panicking, so the attempt is made inside a catch. The panic hook
/// still reports it, and a build with `panic = "abort"` stops there, as it would on any panic.
fn has_timer() -> bool {
    std::panic::catch_unwind(|| drop(tokio::time::timeout(WAIT, std::future::pending::<()>()))).is_ok()
}

/// Whether the wait that `run` needs is allowed here: a timer, and on a worker a core to hand off.
/// `LocalSet` forbids that handoff, and answers the attempt by panicking the same way.
fn can_wait(thread: Thread) -> bool {
    has_timer()
        && (thread != Thread::Worker
            || std::panic::catch_unwind(|| tokio::task::block_in_place(|| ())).is_ok())
}
