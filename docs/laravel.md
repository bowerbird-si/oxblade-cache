# Laravel for Rust

`CacheServiceProvider` adds the `@cache` and `@endcache` directives to oxblade in a Laravel for Rust application and reads their two settings from the environment.

Community package, not affiliated with Laravel.

## Register the provider

Laravel for Rust has no package discovery, so the application lists the provider itself, after
oxblade's view provider:

```rust
use laravel::Application;
use oxblade_cache::laravel::CacheServiceProvider;
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

Application::configure()
    .with_providers(|providers| {
        providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
        providers.add(CacheServiceProvider);
    })
```

The directive is registered while the application boots. If another extension has made `@cache` or
`@endcache` unusable, the application does not start and the error names the directive.

## Configuration

The settings are one configuration section, `BladeCacheDirectiveConfig`, with the two keys of PHP's
`config/blade-cache-directive.php`:

| Field | Environment variable | Default |
| --- | --- | --- |
| `enabled` | `BLADE_CACHE_DIRECTIVE_ENABLED` | `true` |
| `ttl` | `BLADE_CACHE_DIRECTIVE_TTL` | `3600` seconds |

The framework parses the environment: `enabled` is `false` for `false`, `0`, `off`, `no` and `(false)`,
and `ttl` is a whole number of seconds. A default TTL over 100 years stops the application when it
boots, because the cache store cannot represent such an expiry.

To set them in code, change the section where the application configures its settings:

```rust
use oxblade_cache::BladeCacheDirectiveConfig;
use std::time::Duration;

Application::configure().with_config(|config, _| {
    let directive = config.section_mut::<BladeCacheDirectiveConfig>();
    directive.enabled = false;
    directive.ttl = Duration::from_secs(30);
})
```

Configuration is read once, when the application boots. PHP's `config()->set()` between two renders has
no equivalent.

## Render where the store can be reached

Every cache store answers a plain render on the runtime `Application::run` starts. On a single-threaded
runtime only the `memory` and `discard` stores do; [Cache stores](cache-stores.md) lists the others and
`render_blocking`.

## Mail

A Markdown mail renders its text part from the same HTML chunk as its HTML part, so a `@cache` block in
a Markdown mail view costs one render. A view rendered directly as plain text refuses `@cache`, because
a chunk is HTML.

## What follows the framework

- **Store.** The directive uses the application's default cache store and its key prefix, whatever
  `CACHE_STORE` selects.
- **Clock.** Expiry counts on the application's clock, so `app.travel(std::time::Duration::from_secs(60))`
  in a test expires a chunk stored for 60 seconds.
- **Dates.** A date given as TTL is compared with `now()`, which reads the application's clock.
