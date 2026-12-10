# Troubleshooting

Each entry starts with what you see, then the cause, then the fix. The messages are the start of the render error or startup error.

## `@cache` cannot use cache store `database`: it waits on I/O, and this view renders on a thread that cannot wait

**Cause.** The render runs on a single-threaded runtime, as `#[laravel::test]` and a plain
`#[tokio::test]` do. Only the `memory` and `discard` stores answer there; nothing was sent to the
store.

**Fix.** Render with `render_blocking`, or use the `memory` store for that test. See
[Cache stores](cache-stores.md).

## `@cache` cannot use cache store `database`: it needs the runtime's timer, and this runtime was built without one

**Cause.** The runtime was built without its timer, as `Builder::new_multi_thread().enable_io()` is
without `enable_time()`. A store that waits for I/O needs the timer, so nothing was sent to it.

**Fix.** Build the runtime with its timer enabled, as `Application::run` does, or use the `memory`
store.

## `@cache` cannot use cache store `database`: it cannot be waited for on this thread

**Cause.** The render runs inside a `LocalSet`, which does not let its thread block for the store. The
read was started and may still complete.

**Fix.** Render that view through `render_blocking` before the application enters the `LocalSet`.

## The store did not answer within 5 seconds

**Cause.** The store is slow or unreachable, or the render waited for a database connection that the
request's own open transaction holds.

**Fix.** Give the cache store its own connection with `DB_CACHE_CONNECTION`, then check the store. The
operation was started and may still complete.

## `@cache` needs a string or integer cache key, not null

**Cause.** The key expression is `null`, a boolean, a float, a list or a map. A missing variable is
`null`.

**Fix.** Give a key that evaluates to a string or an integer, and make sure the variable it reads is
passed to the view.

## `@cache` takes a cache key and an optional TTL: 3 arguments given

**Cause.** `@cache` takes a key and one optional TTL.

**Fix.** Remove the extra arguments. `blade:check` reports the same in advance.

## `@cache` needs a TTL in seconds or a date, not a string that is not a number

**Cause.** The TTL is a string such as `'1 hour'`, or something PHP accepted by accident.

**Fix.** Give seconds, such as `3600`, or a date, such as `now().add_hours(1)`.

## `@cache` cannot store a chunk without an expiry

**Cause.** The TTL is `null`, which PHP stores forever.

**Fix.** Give a TTL. Laravel for Rust's cache has no entry without one.

## `@cache` TTL is over 100 years

**Cause.** The TTL, or the configured default, is more than 100 years. The cache store cannot represent
such an expiry and would keep the chunk forever.

**Fix.** Lower the TTL. A configured default that long stops the application when it boots, with
`BLADE_CACHE_DIRECTIVE_TTL is over 100 years`.

## `@cache` is not supported in a plain-text view

**Cause.** The view is rendered as plain text, for example the text alternative of a mail whose body
is a plain view. A chunk is HTML.

**Fix.** Take `@cache` out of that view. A Markdown mail is not affected: its text part is rendered
from HTML.

## `@cache` found an entry for key … that is not a cached chunk

**Cause.** Something else cached a value under the same key.

**Fix.** Give chunk keys a prefix of their own. Chunks share the application's cache namespace.

## The second request shows the first request's data

**Cause.** The key does not name the data the block reads. A hit skips the body, so the data passed to
the view is not read.

**Fix.** Put everything the block depends on in the key, such as the user's id. See
[Name the key after the data](getting-started.md#name-the-key-after-the-data).

## An `@can` or `@auth` inside the block does not run again

**Cause.** A hit skips the body, checks included. The result of the first render is served to
everyone the key matches.

**Fix.** Keep authorization checks outside the cached block, or give each user an entry by putting
their id in the key.

## The block never updates

**Cause.** The TTL has not passed. In a test the application's clock does not move by itself.

**Fix.** Move the clock with `app.travel(std::time::Duration::from_secs(301))`, or lower the TTL. To
render every block on every request, set `BLADE_CACHE_DIRECTIVE_ENABLED=false`.

## Caching is off although `BLADE_CACHE_DIRECTIVE_ENABLED` is `off` or `no`

**Cause.** The framework parses the environment: `off`, `no`, `0`, `false` and `(false)` all disable
the directive. PHP's truthiness treats `off` and `no` as true.

**Fix.** Remove the variable or set it to `true`.

## The application does not start: closing name `@endcache` is already a directive

**Cause.** Another extension registered `@endcache`, which `@cache` needs as its closing tag.

**Fix.** Use the other name in one of the two packages. The provider refuses to replace a directive
silently.
