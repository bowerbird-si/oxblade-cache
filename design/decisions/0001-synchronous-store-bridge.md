# 0001: a synchronous store bridge under a lazy block directive

2026-12-06.

## Context

`laravel::view::Engine::render` is synchronous and runs on the caller's thread; the cache
repository's methods are async and need the application's task-local context. The PHP directive calls
the cache twice on a hit and once on a miss, from inside the view. oxblade's lazy block directive
(0.3.2) gives the body to the callback only on request, which is what a hit needs: the body is not
rendered at all.

Three designs were considered: a broker thread with its own runtime; choosing by tokio worker count;
and a contract named by execution context.

## Decision

- `@cache` is one lazy block directive. On a hit the callback never calls `body.render()`.
- The directive talks to a private synchronous `Store` trait (two operations). The Laravel bridge
  implements it over the application's default cache repository.
- The bridge polls immediate stores such as `memory` and `discard` on the render thread.
- A render on a multi-threaded runtime or through `render_blocking` can wait for I/O. The store
  operation runs on a shared dedicated runtime with its own I/O and timer drivers and receives
  the caller's Laravel context. Other threads refuse waiting stores before their first poll.
- The render waits up to 5 seconds on a result channel. On timeout it requests cancellation.
  Work already sent to the backend may still complete. The directive makes one attempt.
- One repository is resolved per block, at its first operation, after checking that an application
  context exists.

## Consequences

- `memory` and `discard` work everywhere. `database` and `redis` work on the runtime
  `Application::run` starts, and anywhere inside `oxblade_cache::laravel::render_blocking`.
- On a single-threaded runtime, as the framework's tests use, an I/O store fails a plain render with a
  message that names the store and `render_blocking`; nothing is sent to the store.
- Each read and each miss on an I/O store blocks a worker for the store round trip.
- A render inside a database transaction must not share the transaction's connection with the cache
  store.
- A store replaced behind the name of an at-once driver is polled once before it is refused.
- The public surface stays small: the config section, the provider and `render_blocking`. The store
  trait is private, so a custom store is not a supported use case.
