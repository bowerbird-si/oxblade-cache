# oxblade-cache: port plan

Dated 5 December 2026. Issue GIN-4082. Revised after two plan reviews on the same day. Read this with
`parity.toml`, which holds one row per ability named in section 2 and, for each, the tests and cases that
prove it.

## 1. What the PHP package does

`ryangjchandler/blade-cache-directive` v1.1.1 (commit `de8c812`, MIT). One service provider registers two
Blade directives; a config file has two keys; `composer.json` adds the provider to Laravel's auto-discovery
and an alias `BladeCacheDirective` for a class the package does not ship.

```blade
@cache('key', 60)
    ... markup ...
@endcache
```

Compiled by PHP into: evaluate the arguments, look the key up, and on a hit echo the stored value; on a miss
start an output buffer, render the body, store it with `Cache::put`, echo it.

Observed with Laravel 13.39 on PHP 8.5 (local probe; the committed fixtures come from PHP 8.4 in the pinned
image and must agree):

| Situation | PHP |
| --- | --- |
| Miss, then renders inside the TTL | The first render stores the body verbatim, newlines and indentation included; later renders echo it and never evaluate the body (helpers in it are not called, `@push` in it does not run). |
| Render at exactly `store time + TTL` | A miss: an entry is gone when `now >= expiresAt`. |
| Calls on the cache | A hit is `has` then `get` (`has` calls `get` itself); a miss is `has` then `put`. Each fires Laravel's cache event. A `put` that returns `false` is ignored and the chunk is still echoed; an exception fails the render. |
| Second argument | Int seconds. A float is truncated (`2.9` keeps 2 s). A numeric string is seconds (`"90"`, `"90.7"` keeps 90). A `DateTimeInterface` stores until that instant (`ceil` of the difference in seconds). A `DateInterval` is added to now. |
| When the TTL is used | Both arguments are evaluated at the opener, also on a hit. The TTL is resolved only when the miss is written, after the body. An unusable TTL on a hit changes nothing, and a hit is never removed by a new zero or past TTL. |
| TTL of 0 or less, or a date in the past | Nothing is stored and an existing entry under that key is removed; every render is fresh. |
| TTL `null` | Stored forever. |
| TTL `true` / `false` | 1 second / never stored. |
| Non-numeric string TTL (`'1 hour'`) | 1 second, by accident of PHP's comparison. |
| Second argument omitted | `config('blade-cache-directive.ttl')`: int seconds, a numeric string, or null (forever). The config is read at every render. |
| More than two arguments | The extras and the second argument are evaluated and ignored: the key, then the configured TTL. |
| No argument | A PHP warning, which Laravel turns into an exception: the render fails. |
| Key | Any expression: a literal, an interpolated string (`"user_profile_{$user->id}"`), a concatenation. An integer and its decimal string share one entry (`123` and `'123'`). `null`, a boolean and a float are coerced with warnings (the `array` store truncates a float key, the other stores keep `1.5`); an array takes Laravel's `many` path and can echo `Array`; an object fails. With caching disabled the body runs before PHP meets the key at `put`. |
| `enabled` false | Never reads, but still writes every render. Once enabled again, the chunks written while disabled are hits. |
| Nested `@cache` blocks | Broken. After an inner miss the outer `@endcache` reads variables the inner one cleared: a warning, so under Laravel's handler the render fails. After an inner hit those variables still hold the inner key, so the outer chunk is stored under it and each later render prints the previous outer chunk inside the inner block. |
| `@endcache` with arguments | The arguments are ignored. |
| `@endcache` without `@cache`, or the reverse | Compiles to broken PHP and fails when evaluated (`Unmatched '}'` / `Unclosed '{'`). |
| `@break` inside the body | Leaves before `@endcache`: the partial output is not stored and the directive's output buffer stays open, so the rest of the view lands in it and the returned HTML loses its beginning. |
| `@continue` inside the body | Leaves before `@endcache` as well: the next iteration's opener nests a second buffer, and its `@endcache` stores everything since the `@continue` as that iteration's chunk. |
| A body that throws | Nothing is stored; the next render runs the body again. |
| An entry under the key that is not a chunk | Echoed as PHP casts it: an integer prints its digits, an array prints `Array` with a warning. |
| Directive spelling | Case-sensitive; `@cache` must not directly follow a letter, a digit or `_` (`x@cache` is text). The opener and the closer swallow the newline after them (`\r\n` counts as one). |
| The view's own output | Laravel's `PhpEngine` returns `ltrim(ob_get_clean())`: leading whitespace of the whole view is removed. The stored chunk is not affected. oxblade trims the same way. |
| Stores | `array`, `file` and `database` behave the same for every case above at whole seconds. `array` keeps millisecond expiry times; `file` and `database` count whole Unix seconds, so a write at `T + 0.9 s` with TTL 1 is gone at `T + 1 s`. |

The README documents: install, publish the config, the directive with a TTL in seconds or the default of one
hour, per-model keys, and disabling with `BLADE_CACHE_DIRECTIVE_ENABLED`.

## 2. Abilities and the coverage matrix

| Row | Upstream | Core | Plan |
| --- | --- | --- | --- |
| `directive.cache` | `@cache($key, $ttl = null)` | yes | covered |
| `directive.endcache` | `@endcache` | yes | covered |
| `directive.spelling` | case-sensitive, word boundary, newline after a tag, `@verbatim`, comments | yes | covered |
| `directive.unbalanced` | `@endcache` alone, `@cache` without `@endcache` | no | covered |
| `directive.endcache-arguments` | `@endcache('x')`: arguments ignored | no | diverged |
| `directive.hit` | a hit echoes the stored chunk and skips the body | yes | covered |
| `directive.miss` | a miss renders, stores and echoes the body once | yes | covered |
| `directive.expiry` | a stored chunk is gone at `store time + TTL` | yes | covered |
| `directive.calls` | `has` then `get`, `has` then `put`, and Laravel's cache events | no | diverged |
| `args.count` | no argument, more than two arguments | no | diverged |
| `key.expression` | a literal, interpolated, concatenated or computed key | yes | covered |
| `key.integer` | an integer key shares its entry with the decimal string | no | covered |
| `key.other-types` | null, boolean, float, array, object keys | no | diverged |
| `ttl.seconds` | an int TTL | yes | covered |
| `ttl.default` | the configured TTL when the argument is omitted | yes | covered |
| `ttl.date` | a `DateTimeInterface` TTL | yes | covered |
| `ttl.float-string` | float and numeric-string TTLs | no | covered |
| `ttl.non-positive` | 0 or less, or a past date: nothing stored, key removed | no | covered |
| `ttl.resolved-on-write` | the TTL is converted only when a miss is written | no | covered |
| `ttl.null` | `null` stores forever | no | diverged |
| `ttl.interval` | a `DateInterval` TTL | no | diverged |
| `ttl.other-types` | booleans and non-numeric strings | no | diverged |
| `ttl.range` | any TTL PHP can represent, up to year 9999 | no | diverged |
| `config.enabled` | `blade-cache-directive.enabled`, default `true`: no reads, writes continue | yes | covered |
| `config.ttl` | `blade-cache-directive.ttl`, default `3600` | yes | covered |
| `config.env` | `BLADE_CACHE_DIRECTIVE_ENABLED`, `BLADE_CACHE_DIRECTIVE_TTL`, and their defaults | yes | covered |
| `config.env-parsing` | PHP's `env()` conversion and truthiness for those two variables | no | diverged |
| `config.runtime` | `config()->set()` between two renders | no | diverged |
| `config.publish` | `vendor:publish --tag=blade-cache-directive-config` | no | diverged |
| `provider.registration` | the service provider registers the config and both directives | yes | covered |
| `provider.discovery` | the provider is auto-discovered from `composer.json` | yes | diverged |
| `facade.alias` | the `BladeCacheDirective` alias in `extra.laravel.aliases` | no | diverged |
| `block.nesting` | nested `@cache` blocks | no | diverged |
| `block.body` | echoes, loops, includes, stacks and conditionals in the body | yes | covered |
| `block.control-flow` | `@break` or `@continue` inside the body | no | diverged |
| `block.plain-text` | a plain-text view | no | diverged |
| `body.error` | a body that throws stores nothing | no | covered |
| `store.default` | the application's default cache store, in its key namespace | yes | covered |
| `store.drivers` | every store driver the framework offers | yes | covered |
| `store.foreign-value` | an entry under the key that is not a chunk | no | diverged |
| `store.write-false` | a write that returns `false` is ignored | no | diverged |
| `store.exception` | an exception from the store fails the render | no | covered |

Every `diverged` row is in the README's "Differences from PHP". The level is `full` when every row is
`covered` or `diverged`.

## 3. What the port builds

One crate, `oxblade-cache`, which depends on `laravel-rust` 0.2, `oxblade` 0.3.2 and `oxblade-laravel` 0.3.2.
The public surface is three items:

```rust
/// The package's configuration, a Laravel for Rust config section: the two keys of PHP's
/// config/blade-cache-directive.php.
#[derive(Clone, Section)]
pub struct BladeCacheDirectiveConfig {
    #[env("BLADE_CACHE_DIRECTIVE_ENABLED", default = true)]
    pub enabled: bool,
    #[env("BLADE_CACHE_DIRECTIVE_TTL", seconds, default = 3600)]
    pub ttl: Duration,
}

pub mod laravel {
    /// Discovers the configuration and registers `@cache` / `@endcache`.
    pub struct CacheServiceProvider;

    /// Renders where `@cache` may wait on its store: the whole render runs on a blocking thread.
    pub async fn render_blocking<T: Send + 'static>(
        render: impl FnOnce() -> laravel::Result<T> + Send + 'static,
    ) -> laravel::Result<T>;
}
```

Everything else is private: the directive's logic over a synchronous store trait, the Laravel bridge over
that trait, and the error values, which all surface as oxblade render errors with distinct messages. A
custom store is not a supported use case, so the trait is not public. The config struct follows the
framework's convention for package sections (public fields, `Section` derive).

### The directive

`CacheDirective::register` registers `@cache`/`@endcache` as one lazy block directive
(`EnvironmentBuilder::block_directive_fn_lazy`). oxblade evaluates the opener's expressions in source
order, as PHP does. The callback then follows PHP's order:

1. Zero arguments, or more than two, is a render error naming the directive.
2. The key is the first argument after scalar normalisation (JSON-backed values included). A string is used
   as is; an integer becomes its decimal string. Anything else is a render error, before the body renders,
   also when caching is disabled. PHP reaches such a key only at `put`, after the body: a tested difference.
3. When `enabled` is false: render the body, resolve the TTL, write the body, then `put`. `get` is never
   called.
4. Otherwise `get`, on a repository resolved now (at the first store operation). A hit writes the stored
   chunk as trusted HTML, and the body is never rendered. The TTL argument is not looked at.
5. A miss renders the body once. A render that fails stores nothing. A body that `@break` or `@continue`
   left early (`Body::interrupted()`) is written and not stored. Otherwise the TTL is resolved now, the
   body is written and `put` stores it.

A stored entry that is not a string is a render error naming the key: PHP casts anything it finds.

The repository is resolved with `laravel::cache::manager().default_store()` after a check that
`Context::current()` is set, once per block, so the read and the write of one block share it. That pins
the configured store object; a `failover` store still picks a member per operation.

### TTL forms, resolved when a miss is written

| Template value | Seconds stored for |
| --- | --- |
| integer `n` | `n` if positive, else 0 |
| float | truncated toward zero, as PHP's `(int)`; NaN, infinities and values beyond 64 bits are errors |
| string that PHP's `is_numeric` accepts (`PhpNumber::from_numeric_str`, which oxblade uses too) | the number, truncated the same way |
| date (a `now()`-style value) | `ceil` of the distance to now, in seconds, with checked integer arithmetic on epoch milliseconds; 0 when it is not in the future. Both instants come from `DirectiveContext::format_date` with an epoch format that the tests fix |
| `null` | an unsupported-TTL error |
| anything else (boolean, other string, list, map) | render error |

One bound applies to every source, the configured default included: a TTL over 100 years is an error. The
framework turns an expiry it cannot represent into `Duration::MAX`, which the `memory` store keeps without
expiry, so a larger TTL would silently become forever. The provider refuses a configured default over the
bound when the application boots.

Zero seconds goes to the framework's `put`, which removes the key and stores nothing, as PHP 13's `forget`
does.

### Laravel for Rust: reaching an async store from a synchronous render

`laravel::view::Engine::render` is synchronous and runs on the caller's thread; the cache repository's
methods are async and need the application's task-local context. The bridge keeps that context because it
never leaves the thread.

**Which thread may wait.** Two contexts are supported, and nothing is guessed beyond them:

- a worker of a multi-thread runtime (`Handle::runtime_flavor()` is `MultiThread`; that is the runtime
  `Application::run` starts, with any number of workers);
- a thread that entered through `render_blocking`, which runs the whole render with
  `laravel::task::spawn_blocking` and marks the thread. On a single-threaded runtime this works only while
  the runtime's own `block_on` keeps driving it, which is the case when the caller awaits
  `render_blocking` as a future.

A `LocalSet` task, a runtime without its time driver, or a plain thread is not a supported context.

**Each operation** (`get`, `put`) then goes through:

1. **Refuse before polling** when the thread cannot wait and the store is not known to answer at once.
   "Known" is the configured driver of the repository's store name: `memory` and `discard` answer at once.
   So an I/O store is never touched on a thread that could not finish the call.
2. **Poll once, without waiting.** For `memory` and `discard` this completes on every runtime, including
   the single-threaded one `#[laravel::test]` uses. For any other store the poll returns `Pending` and the
   same future moves on; it is never dropped and rebuilt.
3. **Wait, cooperatively, for at most 5 seconds:** `tokio::time::timeout` around the future, inside
   `Handle::block_on`; on a worker that is `tokio::task::block_in_place(|| …)`. The bound is cooperative: it
   cannot interrupt a poll that does not return, and it needs the runtime's time driver.
4. **Otherwise** the render fails with a message naming the store and the way out (`render_blocking`, or
   the `memory` store).

**What a failure leaves behind.** Step 1 refuses before anything is sent. Step 4 after a `Pending` poll, and
a step 3 timeout, can interrupt a call that was already submitted: the write may still complete, and the
repository's bookkeeping after it is skipped. The messages say so. The port never retries. The only way to
reach that path is a store replaced behind the name of an at-once driver (`CacheManager::add_store`).

Supported contexts, documented in the guide:

| Context | `memory`, `discard` | `database`, `redis` |
| --- | --- | --- |
| A request or command on the runtime `Application::run` starts | works | works; each read and each miss blocks the worker for the store round trip |
| The same, inside `render_blocking` | works | works |
| A single-threaded runtime (`#[laravel::test]`, `#[tokio::test]`), the worker thread, awaiting `render_blocking` | works | works |
| A single-threaded runtime, the worker thread, a plain render | works | refused before the store is touched |
| A plain thread with no runtime entered | works only with the application context | refused |

A render that happens inside a database transaction must not share the transaction's connection with the
cache store: the render's task is suspended while the thread waits (give the store its own
`DB_CACHE_CONNECTION`).

Rejected alternatives: a broker thread with its own runtime (the sockets of the `database` and `redis`
stores belong to the runtime whose worker is blocked, so it deadlocks on a single-threaded runtime; the
borrowed `Body` cannot cross threads); choosing by worker count (a one-worker multi-thread runtime can hand
off its core, and a multi-thread runtime does not make every thread safe to block); a package `store`
config key (PHP has none; `CACHE_STORE` chooses).

### Registration

`CacheServiceProvider::config` discovers `BladeCacheDirectiveConfig` from the environment and registers the
directive through `oxblade_laravel::try_register_blade_extensions`, so a name conflict stops the application
at boot with oxblade's message and nothing is replaced silently. `boot` checks the configured TTL against
the bound.

### Plain-text renders and control flow

A plain-text view cannot capture a lazy body in oxblade, and a chunk cached from an HTML render is escaped
for HTML. `@cache` therefore fails in a plain-text view, on a hit and on a miss alike, through
`DirectiveContext::plain_text()`. Markdown mail text is produced from an HTML render and is not affected;
the tests cover both. A body that `@break` or `@continue` left early is written and not stored, through
`Body::interrupted()`; the flow is applied after the callback, as now.

### Dependencies on oxblade 0.3.2

`try_register_blade_extensions`, `Body::interrupted` and `DirectiveContext::plain_text` are accepted as
oxblade issues #67, #68 and #69 for 0.3.2. The release requires 0.3.2 and names it in the manifest. On
0.3.1 only the private vertical slice runs, through the infallible hook; it is not evidence for a release.

## 4. Deliberate differences

| Difference | Reason |
| --- | --- |
| One `get` replaces `has` and `get`, so Laravel's `CacheHit` event is not emitted for the second read | Two reads of the same key are a race. |
| A write that fails is an error; PHP ignores a `false` from `put` and still echoes the chunk | The framework's `put` returns no `false`. |
| A store exception fails the render | Same as PHP. |
| `null` TTL is an error when a miss is written; PHP stores forever | The framework's cache has no entry without an expiry (`put` requires a TTL, zero removes). A silent default would mislead. |
| A TTL over 100 years is an error | The framework turns an unrepresentable expiry into an entry that never expires. |
| `DateInterval` TTLs are not accepted | Rust Blade has no interval value; a template uses seconds or a date. |
| Booleans and non-numeric strings as TTL are errors | A type error the engine can report; PHP's results (1 s, never) are accidents. |
| Zero or more than two arguments is an error | PHP's ignored extras and null key are always mistakes. |
| Keys other than strings and integers are errors, before the body renders | PHP warns, prints `Array`, or fails, after the body. |
| A stored entry that is not a string is an error; PHP casts it | Chunks share the cache with the application's other values; a cast would print a number or `Array` where markup belongs. |
| Nested blocks keep their own keys | PHP's shared variables make the outer write fail or store the outer chunk under the inner key. |
| `@endcache` takes no arguments | The checker and the compiler reject what PHP only ignores. |
| `@break` and `@continue` in the body: the partial body is written and not stored, and the loop goes on | PHP leaves its output buffer open: after `@break` the view loses its beginning, after `@continue` the next chunk contains what followed. |
| A plain-text view fails for `@cache`, on a hit and on a miss | oxblade cannot capture a lazy body there, and an HTML chunk is escaped for HTML. |
| Configuration is read when the application boots | Laravel for Rust's `Config` is built at boot; there is no `config()->set()` between renders. |
| Environment values are parsed by the framework | `BLADE_CACHE_DIRECTIVE_ENABLED` is false for `false`, `0`, `off`, `no` and `(false)`, where PHP's truthiness makes `off` and `no` true; `BLADE_CACHE_DIRECTIVE_TTL` must be a whole number of seconds, where PHP turns `1 hour` into 1 s. |
| The application adds the provider; no published config file, no facade alias | Laravel for Rust has no package discovery or `vendor:publish`; the alias names a class PHP does not ship. |

## 5. Fixtures

`conformance/php` pins `laravel/framework` 13.39.0 and the package v1.1.1 by lock file, as oxblade's oracle
does. One PHP process per case boots a Laravel application in its own temporary directory, sets the
package's config, the store, a fixed cache prefix, UTC and the C locale, freezes Carbon at
`2026-12-04 10:00:00 UTC`, writes the template to a view file and renders it through `View::file` at each
step's whole-second offset. Warnings are recorded and then handed to Laravel's handler, which turns them
into exceptions, as in an application. Each step records, separately: the rendered output or the exception
(class and message with the view's path replaced by a placeholder), the warning texts, the output-buffer
depth before and after (a leaked buffer is closed before the next step), and the case's `tick()` counter.
Dates keep their fraction; NaN and infinities are recorded as tags.

- `cases/render.json`: end to end on the `array`, `database` (SQLite in memory) and `file` stores. A case
  has `template` (PHP Blade), `rust` (the same template in Rust Blade), `store`, `config`, optional `seed`
  entries written before the first step, and `steps` of `{ at, data, config }`. A step that throws fails the
  generator unless the case says `expect: "error"`.
- `cases/calls.json`: the contract at the cache. A recording `Repository` subclass logs each call the
  package makes (`has`, `get`, `put`, with the key and TTL as passed, and whether a `get` came from `has`),
  and a recording store under it logs what the repository does with them (`get`, `put` with resolved
  seconds, `forever`, `forget`). TTL conversion is PHP's own; the oracle repeats none of it.
- `cases/directives.json`: spelling and balance: case, the word boundary (letter, digit, underscore),
  newlines after the tags (`\n`, `\r\n`), an escaped tag, `@verbatim`, a comment, closing-tag arguments,
  and the two unbalanced forms.

Rust tests replay `render` and `directives` through a Laravel application with oxblade-laravel: the
framework's `memory` store for PHP's `array`, its `database` store over a SQLite file for PHP's `database`
(the cache table created in the test), and `app.travel_to(base + offset)` for the clock inside the
application's context. oxblade trims the view's leading whitespace as Laravel does, so the outputs compare
as they are. `calls` is replayed twice: with a private recording store, and with a recording
implementation of the framework's `Store` trait under a real `Repository`, which shows the applied prefix,
the JSON encoding and the zero-TTL `forget`. A failure names the case id. Cases for `diverged` rows record
PHP's behaviour, and the Rust test asserts the port's documented behaviour next to it.

The `file` store has no Laravel for Rust counterpart. Its cases are PHP facts only, kept because the
upstream's own tests use that store, and `conformance/README.md` says so.

Beyond the fixtures, Rust tests cover what PHP cannot show, each under its own id: the `discard` store, a
foreign entry under the key, the bridge's refusal before polling on a single-threaded runtime,
`render_blocking` with the `database` store on a single-threaded runtime, the `database` store on the
multi-threaded runtime, and a Redis smoke test on the multi-threaded runtime with the framework's `redis`
feature (Redis expires on its own clock, so it is not used for frozen-clock assertions; CI starts Redis and
sets `OXBLADE_CACHE_TEST_REDIS_URL`; without it the test is skipped).

## 6. Sequencing and gates

1. The matrix with every row `planned`, each with the cases and tests that will prove it.
2. **First vertical slice:** one route in a Laravel for Rust application renders a view with `@cache`
   against the `database` store on the multi-threaded runtime; a second request is a hit. Nothing else is
   built before it passes.
3. The rest of the directive, the bridge's remaining branches, the config section, the provider.
4. The oracle in the pinned image, the replays, docs (prose by Opus), a quick start that is a compiled
   Laravel example, `scripts/kit ci`.
5. Move to oxblade 0.3.2 when it is released: the three APIs replace the slice's interim code; run
   `kit ci` again.
6. Release audit (Codex `gpt-6.2-sol`; the crate is not `security_sensitive`: it parses no untrusted input
   into code), release PR, `release.yml`.

## 7. Risks

- **oxblade 0.3.2 is not released.** The first release needs it. The slice runs on 0.3.1 meanwhile.
- **Blocking bridge.** A view with many `@cache` blocks on `database` or `redis` blocks a worker per read
  and per miss, for up to 5 seconds each. Documented; a hook for async directives in oxblade or the
  framework would remove it.
- **Refusal after a poll.** A store replaced behind the name of an at-once driver is polled once before it
  is refused; its write may still complete. The message says so.
- **Security.** Chunks share the application's cache namespace and are replayed as trusted HTML. A key
  must name everything the chunk depends on, because a hit skips the body's checks, and anything else that
  writes the same key must be trusted. The guide says so.
