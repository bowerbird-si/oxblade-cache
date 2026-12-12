# Cache stores

`@cache` stores HTML chunks in the application's default `CACHE_STORE`, sharing its prefix and expiry behavior.

A view renders synchronously, on the thread that asked for it, and the framework's cache methods are
asynchronous. The package polls stores such as `memory` and `discard` on the render thread. A cache
operation that waits runs on a dedicated runtime with the caller's Laravel context while the render
thread waits for its result.

## Store drivers

| Store | Plain render on the runtime `Application::run` starts | Any other thread | Notes |
| --- | --- | --- | --- |
| `memory` | works | works | Each process has its own store; the default when `CACHE_STORE` is unset. |
| `discard` | works | works | Every read misses, so every block is rendered and nothing is kept. |
| `database` | works | needs `render_blocking` | Each read and each miss waits for a query. |
| `redis` | works | needs `render_blocking` | Needs the framework's `redis` feature; Redis expires values on its own clock. |
| `failover` | as its first store that answers | as that store | Tested with `memory` as its only store, and behind a chain of failovers. |
| a custom driver | works | needs `render_blocking` | Tested with in-memory and waiting custom drivers. |

PHP's `file` store has no Laravel for Rust driver counterpart.

The runtime `Application::run` starts is multi-threaded. The framework's tests, `#[laravel::test]`
and a plain `#[tokio::test]`, run on a single-threaded runtime, where `memory`, `discard` and a
`failover` that leads to one of them answer a plain render.

## Waiting for the store

On a single-threaded runtime, or on a thread with no runtime at all, a `database` or `redis` store is
refused before anything is sent to it. The render fails with a message that names the store and the two
ways out.

The first is `render_blocking`, which runs the whole render on a blocking thread:

```rust
use oxblade_cache::laravel::render_blocking;

let html = render_blocking(|| view("reports.summary", ()).render()).await?;
```

Await it as a future. On the runtime `Application::run` starts it is not needed, and it costs a thread
per render there.

The second is the `memory` store, which answers every runtime.

The dedicated runtime drives I/O and timers for the operation, and a spawned multi-threaded worker
hands off its scheduler core while waiting so shared cache I/O tasks on the application runtime can
keep running. A plain render on a multi-threaded runtime can use a waiting store even when that
runtime has no timer (or in `LocalSet::block_on`); inside `LocalSet::spawn_local`, where Tokio
forbids `block_in_place`, use `render_blocking`.

## What waiting costs

On `database` and `redis`, every `@cache` block costs one read per render and one write per miss, and
the request waits for each. A render that runs inside a database transaction must not share the
transaction's connection with the cache store: the transaction stays open while the render waits. Give
the store its own connection with `DB_CACHE_CONNECTION`.

The render waits up to 5 seconds per operation. When the wait expires, the package requests
cancellation. Work already sent to the backend may still finish.

## Errors from the store

- An operation that fails fails the render with the store's message, as an exception does in PHP.
- An operation that does not answer within 5 seconds fails the render. An operation already sent to the backend may still
  complete.
- An entry under the key that is not a chunk, such as a number another part of the application cached,
  fails the render and names the key, except a stored `null`, which counts as a miss and is replaced
  when the body renders. PHP casts whatever it finds.

An earlier write that completes after a timeout may supply the next render. The directive makes one
attempt per operation.
