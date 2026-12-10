# `@cache` threat model

`@cache` stores the HTML a block rendered and writes that stored string to later pages without rendering
the block again. That is what makes the directive security-relevant: it decides what markup a page
contains and skips everything that would run on the way there.

The package parses no byte input of its own. The key and the TTL arrive as values Blade has already
evaluated, and a stored entry is a string the framework's cache store returns. The rules below are
enforced by the code in `crates/oxblade-cache/src/directive.rs`, `key.rs`, `ttl.rs` and
`laravel/store.rs`, and the PHP fixtures in `conformance/fixtures/` record where PHP behaves
differently. The user-facing rules are in `docs/security.md`.

## Trust boundaries

- **Template source is trusted.** The arguments of `@cache` are expressions the template author wrote.
  Only the values they evaluate to can carry request data.
- **Request data is untrusted.** It reaches the directive as the evaluated key, as the evaluated TTL,
  and as whatever the body reads while it renders on a miss. On the miss Blade's escaping applies as in
  any render. On a hit nothing of the request is read.
- **The cache store is shared infrastructure.** A chunk lives under its plain key in the application's
  default store, next to the application's other entries, with the store's own prefix in front. The
  package adds no namespace, as PHP's package adds none. Every writer to that store can put a string
  under a chunk's key.
- **The engine and the framework are trusted.** oxblade evaluates and escapes; Laravel for Rust's cache
  repository serialises, prefixes and stores.

## Threats and controls

**One visitor is shown another visitor's chunk.** The key decides who shares a chunk. A key that does
not name every input the body reads serves the first render's content to everyone else, and the hit
skips the checks that would have told them apart. The package closes the ways a key can collapse by
accident: `null`, a boolean, a float, an array and an object all fail the render before the body runs,
where PHP coerces `null` and `false` to the same empty key with a warning. The key the application
writes is its own decision; `docs/security.md` says to name every input in it and to keep
authorization outside the block or key by user.

**A hit skips authorization and escaping.** By design: the body does not run. `@can`, `@auth` and every
other check inside a cached block guard the first render only. Same control as above.

**Markup is injected through the store.** Any writer with access to the store and the key can replace a
chunk with arbitrary markup, which `@cache` writes to the page without escaping it. The package refuses
an entry that is not a string and names the key, where PHP casts it. A string is served as it is: that
is what a stored chunk is. So the store is trusted infrastructure and keys must not be writable from
elsewhere with request data.

**A chunk crosses output contexts.** A chunk is escaped for HTML. A plain-text render refuses the
directive, so a chunk is never written into plain text and a plain-text render never stores one that an
HTML render would serve.

**A partial render becomes the cached version.** A body that `@break` or `@continue` left early, or
that still depends on `@parent`, is written but not stored. Nested blocks keep their own keys; PHP's
inner `@endcache` drops the outer block's key, so there an outer chunk can end up under the inner key.

**Stale content outlives a change.** Nothing invalidates a chunk before its TTL passes except a write
to the same key or a `forget`. The TTL is the application's only bound, so one is required: `null`,
which stores forever in PHP, is an error, and so is a TTL over 100 years, which the framework would
store without an expiry. A TTL of zero or less removes the entry instead of storing one, as in PHP. A
configured default that long stops the application when it boots.

**The store is flooded.** Every distinct key is an entry until it expires, and the package limits
neither the length nor the number of keys. A key built from free request input, such as a search term,
grows the store with the traffic; `docs/security.md` says to keep such keyspaces bounded.

**A store fails or does not answer.** A read or write that fails fails the render with the store's
error. Nothing is served or stored on a guess. On a thread that cannot wait for I/O (a single-threaded
runtime) and a store that needs to, the operation is refused: before it is sent when the store's driver
is known to wait, otherwise after one poll, in which case it may still complete. Two more places
cannot wait: a runtime without a timer refuses a store that waits for I/O before it is asked, and a
render inside a `LocalSet` is refused after one poll. Both are errors, not the panics Tokio would
raise. A `put` that completes late writes the chunk the failed render had produced.

## What the package does not protect

- **The content of a chunk.** It is what the template produced on the miss, including anything the
  template echoed without escaping.
- **What the application caches.** A chunk is shown to every request its key matches, so anything in
  it that belongs to one request or one user has to be kept out of the block or named in the key.
- **The store itself.** Its confidentiality and integrity are the store's.

## Fuzzing

One `libFuzzer` target lives under `fuzz/fuzz_targets/`, with 19 seed files committed under
`fuzz/corpus/arguments/`. It runs against the `memory` store; the `database`, `redis` and `discard`
stores and the thread refusals are covered by `crates/oxblade-cache/tests/laravel.rs`.

- `arguments`: renders `@cache(k, t)` through a real application with every kind of Blade value as the
  key (string, integer, float, boolean, `null`, array, object) and as the TTL (the same, plus an entry
  that is not a chunk written under the key first). An input is three bytes and a payload: the kind of
  the key, the kind of the TTL, then the value. Asserts that a refused key fails before the body
  renders, that an accepted key and TTL store exactly the escaped body and no more, that a refused TTL
  stores nothing, that a foreign entry is refused and named, and that a hit answers exactly as its miss
  did.

Recorded run on 2026-12-10 against candidate commit `6c71cc496191` (`crates/oxblade-cache` tree
`ae724563bc8e`, oxblade 0.5.2 as `fuzz/Cargo.lock` pins it, `rustc 1.102.0-nightly (5f4effd57
2026-11-13)`, `cargo-fuzz 0.13.2`, AddressSanitizer, `-max_total_time=60`):

| Target | Seeds | Duration | Executions | Coverage / features | Crashes |
| --- | --- | --- | --- | --- | --- |
| `arguments` | 19 | 61 s | 2,501 | 5,757 / 14,356 | 0 |
