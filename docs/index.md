# oxblade-cache

Rust port of [`ryangjchandler/blade-cache-directive`](https://github.com/ryangjchandler/blade-cache-directive): cache chunks of a Blade template with @cache and @endcache in oxblade and Laravel for Rust's cache store.

The package gives oxblade, the Blade engine for Laravel for Rust, the `@cache` and `@endcache`
directives. The HTML a block renders is stored in the application's default cache store and echoed from
there until it expires. On a hit the body is not rendered, so a chunk skips every helper, query and loop
inside it. Community package, not affiliated with Laravel.

The package is in development and not released yet; install it from Git.

| If you want to… | Read |
| --- | --- |
| Install the package and render a first cached block | [Getting started](getting-started.md) |
| Write a key, choose a TTL or turn caching off | [The cache directive](cache-directive.md) |
| Know which cache store to use, and when a render waits for it | [Cache stores](cache-stores.md) |
| Cache a partial per user, a navigation for everyone, or test with a store that waits | [Cookbook](cookbook.md) |
| Register the provider, configure it or check templates | [Laravel for Rust](laravel.md) |
| Move a PHP template or configuration across | [Migrating from PHP](migrating-from-php.md) |
| Find the cause of an error or of stale output | [Troubleshooting](troubleshooting.md) |
| Know what a key must name and who may write a chunk | [Security](security.md) |
