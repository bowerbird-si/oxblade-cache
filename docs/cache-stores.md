# Cache stores

`@cache` uses the application's default cache store, the one `CACHE_STORE` selects, so chunks share the store's prefix and its lifetime with everything else the application caches.

A view renders synchronously, on the thread that asked for it, and the framework's cache methods are
asynchronous. The package runs each cache operation on that thread: it first polls the operation once
without waiting, which completes for the stores that answer at once, and otherwise lets the thread wait
for the store where waiting is allowed. Which stores work depends on where the render runs.

## Store drivers

| Store | Plain render on the runtime `Application::run` starts | Any other thread | Notes |
| --- | --- | --- | --- |
| `memory` | works | works | Each process has its own store; the default when `CACHE_STORE` is unset. |
| `discard` | works | works | Every read misses, so every block is rendered and nothing is kept. |
| `database` | works | needs `render_blocking` | Each read and each miss waits for a query. |
| `redis` | works | needs `render_blocking` | Needs the framework's `redis` feature; Redis expires values on its own clock. |
| `failover` | as its first store that answers | as that store | Tested with `memory` as its only store, and behind a chain of failovers. |
| a custom driver | when it answers at once, or as `database` | as `database` | Tested with an in-memory custom driver on the main runtime. |

The runtime `Application::run` starts is multi-threaded: a worker that waits for the cache hands its
other work to another worker first. The framework's tests, `#[laravel::test]` and a plain
`#[tokio::test]`, run on a single-threaded runtime, where only `memory`, `discard` and a `failover`
that leads to one of them answer a plain render.

## Waiting for the store

On a single-threaded runtime, or on a thread with no runtime at all, a `database` or `redis` store is
refused before anything is sent to it. The render fails with a message that names the store and the two
ways out.

The first is `render_blocking`, which runs the whole render on a blocking thread while the runtime keeps
driving the store:

```rust
use oxblade_cache::laravel::render_blocking;

let html = render_blocking(|| view("reports.summary", ()).render()).await?;
```

Await it as a future. On the runtime `Application::run` starts it is not needed, and it costs a thread
per render there.

The second is the `memory` store, which answers every runtime.

Two more places cannot wait. On a runtime that was built without its timer, a store that waits for I/O
is refused before it is asked, because the store needs the timer itself. Inside a `LocalSet`, which
forbids blocking, it is refused after it was asked. The render fails with a message that says which.

## What waiting costs


On `database` and `redis`, every `@cache` block costs one read per render and one write per miss, and
the request waits for each. A render that runs inside a database transaction must not share the
transaction's connection with the cache store: the transaction stays open while the render waits. Give
the store its own connection with `DB_CACHE_CONNECTION`.

One operation may wait for the store for at most 5 seconds. The bound is cooperative: it fires when the
runtime's clock can run, and it cannot cut short an operation that does not return.

## Errors from the store

- An operation that fails fails the render with the store's message, as an exception does in PHP.
- An operation that does not answer within 5 seconds fails the render. The operation was started and
  may still complete.
- An entry under the key that is not a chunk, such as a number another part of the application cached,
  fails the render and names the key. PHP casts whatever it finds.

In the last two cases a write that was already submitted may still complete, so a chunk that failed to
render once can be served from the next request on. The directive never retries an operation.
