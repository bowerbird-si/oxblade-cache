# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
ryangjchandler/blade-cache-directive 1.1.1 on Laravel 13.39.0 and writes the results to `fixtures/`.
The Rust tests in `crates/oxblade-cache/tests/fixtures.rs` replay each case's Rust template and compare
every step with those fixtures.

```text
conformance/
├── cases/       inputs, one case per scenario, each with a stable id
├── php/         the Composer project that pins the PHP package and Laravel by lock file
├── fixtures/    PHP's output, generated and committed, with provenance
└── generate.sh  the regeneration command named in parity.toml
```

## Cases

Each case has an `id`, the PHP Blade `template`, the same template in Rust Blade (`rust`), and its
`steps`. A step is one render: `at` is a whole number of seconds after the frozen start, `data` is
merged over the case's `data`, and `config` sets the directive's `enabled` and `ttl` for that render.
The case's `port` field says what the Rust replay expects where the port differs from PHP: `error`,
`php-only` (no Rust counterpart), or one entry per step (`same`, `error`, or an object with `out`).

- `cases/render.json`: whole blocks on real stores. `array` and `database` are replayed on the
  framework's `memory` and `database` stores. `store` picks the PHP store; `seed` writes entries before
  the first step; `views` and `rust_views` hold views the template includes.
- `cases/calls.json`: the contract at the cache. A recording repository logs every call the package
  makes and a recording store under it logs the operation the backend receives, with the TTL PHP
  resolved. The replay uses a recording store behind a real repository.
- `cases/directives.json`: how Blade spells the directives: case, the word boundary, escapes,
  `@verbatim`, comments, the newline after a tag and the unbalanced forms.

`fixtures/<group>.json` holds one entry per case with each step's `out`, or its `error` (class and
message with the application's path replaced by `{work}`), the PHP warnings, the output-buffer depth
and the `tick()` counter of the template.

## The clock and the stores

One PHP process per case boots a Laravel application in its own temporary directory, with the UTC time
zone, the C locale, a fixed cache prefix and Carbon frozen at `2026-12-04 10:00:00 UTC`. The Rust replay
moves the application's clock to the same instants. The PHP `file` store has no Laravel for Rust
counterpart: its two cases are PHP facts only, kept because the upstream's own tests use that store.

87 cases: 40 `render`, 29 `calls`, 18 `directives`.

## Regenerate in the pinned image, then compare

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

`scripts/kit parity` runs the `[regenerate]` steps of `parity.toml` in the image pinned there. On a host
whose Docker bridge has no DNS, run the same image, setup and command by hand with `--network host`:

```shellscript
docker run --rm --network host -v "$PWD:/work" -w /work -e COMPOSER_ALLOW_SUPERUSER=1 \
  --entrypoint sh dunglas/frankenphp:1.13.1-php8.4-bookworm@sha256:433c1d21d37e256069cd65fbb475cc0d2f75240e49a20584712bbe155b033814 \
  -c '(install-php-extensions @composer >/dev/null) && conformance/generate.sh; chown -R "$(id -u):$(id -g)" /work'
```

Never edit a fixture by hand. The php-parity skill describes cases, diffs and differences from PHP.
