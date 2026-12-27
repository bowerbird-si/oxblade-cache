# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.5.0] - 2026-12-27

Requires `oxblade` 0.9 (was 0.8), `laravel-rust` 0.7 (was 0.5) and `laravel-rust-format-core` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `oxblade` 0.9 (was 0.8), `laravel-rust` 0.7 (was 0.5) and `laravel-rust-format-core` 0.5 (was 0.4), the release that `oxblade`'s `format` feature uses. The core's source is the same in both releases.

### Migration from 0.4
Update your dependencies in `Cargo.toml`.
Before:

```toml
[dependencies]
oxblade = "0.8"
laravel-rust = "0.5"
oxblade-cache = "0.4"
```

After:

```toml
[dependencies]
oxblade = "0.9"
laravel-rust = "0.7"
oxblade-cache = "0.5"
```

## [0.4.0] - 2026-12-23

Requires `oxblade` 0.8 (was 0.7), `laravel-rust` 0.5 (was 0.4) and `laravel-rust-format-core` 0.4 (was 0.2).

### Changed

- **Breaking:** requires `oxblade` 0.8 (was 0.7), `laravel-rust` 0.5 (was 0.4) and `laravel-rust-format-core` 0.4 (was 0.2), the release that `oxblade`'s `format` feature uses. The core's source is the same in 0.2, 0.3 and 0.4: the two releases in between changed its version number and the README's install commands only.

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The install commands and requirement lines in the README and the guides name the current versions.

### Migration from 0.3

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
oxblade = "0.7"
laravel-rust = "0.4"
oxblade-cache = "0.3"
```

After:

```toml
[dependencies]
oxblade = "0.8"
laravel-rust = "0.5"
oxblade-cache = "0.4"
```

## [0.3.0] - 2026-12-17

Requires `oxblade` 0.7 (was 0.6) and `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `oxblade` 0.7 (was 0.6) and `laravel-rust` 0.4 (was 0.3).

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
oxblade = "0.6"
laravel-rust = "0.3"
oxblade-cache = "0.2"
```

After:

```toml
[dependencies]
oxblade = "0.7"
laravel-rust = "0.4"
oxblade-cache = "0.3"
```


## [0.2.1] - 2026-12-12

### Fixed

- Run waiting cache operations on a dedicated runtime with a five-second deadline. Multi-threaded renders inside a `LocalSet` or without a caller-side timer can use waiting stores.
- Verify cache hits, backend errors, and PHP date rounding below one millisecond.
- Document cache store and key behavior, and upgrade the package kit to 0.3.20.

## [0.2.0] - 2026-12-11

Requires `oxblade` 0.6, `oxblade-laravel` 0.6 and `laravel-rust` 0.3.

### Changed

- **Breaking:** requires `oxblade` 0.6 (was 0.5), `oxblade-laravel` 0.6 (was 0.5) and `laravel-rust` 0.3 (was 0.2).

### Migration from 0.1

Update `laravel-rust`, `oxblade-laravel` and `oxblade-cache` together. No changes are needed to
provider registration, templates or configuration.

Before:

```toml
[dependencies]
laravel-rust = "0.2"
oxblade-laravel = "0.5"
oxblade-cache = "0.1"
```

After:

```toml
[dependencies]
laravel-rust = "0.3"
oxblade-laravel = "0.6"
oxblade-cache = "0.2"
```

## [0.1.0] - 2026-12-10

### Added

- `@cache(key, ttl)` and `@endcache` for oxblade, the port of
  ryangjchandler/blade-cache-directive 1.1.1: a block's rendered HTML is stored in the
  application's default cache store and echoed from there until its TTL passes; on a hit the body is
  not rendered.
- `laravel::CacheServiceProvider`, which registers the directives and reads the two settings from
  the environment, and `BladeCacheDirectiveConfig`, the configuration section with PHP's two keys
  and defaults.
- `laravel::render_blocking`, which renders a view where `@cache` may wait for the `database` and
  `redis` stores on a single-threaded runtime.
- A PHP oracle with 87 cases, generated in the pinned image and replayed by the Rust tests.
