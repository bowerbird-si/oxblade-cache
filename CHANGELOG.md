# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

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
