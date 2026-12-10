# oxblade-cache

Rust port of `ryangjchandler/blade-cache-directive`: cache Blade template fragments with `@cache` and `@endcache` in oxblade.

The package gives oxblade, the Blade engine for Laravel for Rust, the `@cache` and `@endcache`
directives. The HTML a block renders is stored in the application's default cache store and echoed from
there until it expires. On a hit the body is not rendered, so a chunk skips every helper, query and loop
inside it. Community package, not affiliated with Laravel.

## Start

| If you want to… | Read |
| --- | --- |
| Install the package and render a first cached block | [Getting started](getting-started.md) |
| Register `CacheServiceProvider`, configure TTLs and check templates | [Laravel for Rust](laravel.md) |

## Guides

| If you want to… | Read |
| --- | --- |
| Write dynamic keys, choose TTL forms and nest `@cache` blocks | [The cache directive](cache-directive.md) |
| Choose a cache store and use `render_blocking` on single-threaded runtimes | [Cache stores](cache-stores.md) |
| Keep authorization and per-request secrets safe around cached HTML | [Security](security.md) |

## Cookbook

| If you want to… | Read |
| --- | --- |
| Copy tested recipes for per-user blocks, versioned menus, TTL tests and eviction | [Cookbook](cookbook.md) |

## Reference

| If you want to… | Read |
| --- | --- |
| Diagnose store wait errors, invalid keys/TTLs and stale chunks | [Troubleshooting](troubleshooting.md) |

## Migrating

| If you want to… | Read |
| --- | --- |
| Move PHP Blade templates and config from `ryangjchandler/blade-cache-directive` | [Migrating from PHP](migrating-from-php.md) |
