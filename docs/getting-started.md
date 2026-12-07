# Getting started

Add the crate to a Laravel for Rust application, register two service providers, and wrap any part of a Blade view in `@cache` and `@endcache` to store its rendered HTML in the application's cache.

## Install

Add the crate and [oxblade](https://github.com/bowerbird-si/oxblade) to `Cargo.toml`:

```toml
[dependencies]
oxblade-cache = { git = "https://github.com/bowerbird-si/oxblade-cache" }
oxblade-laravel = "0.3"
```

The crate is not released yet; the Git dependency goes away with the first release.

## Register the providers

Register oxblade's view engine first, then `CacheServiceProvider`, where the application is built:

```rust
use oxblade_cache::laravel::CacheServiceProvider;
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

Application::configure()
    .with_providers(|providers| {
        providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
        providers.add(CacheServiceProvider);
    })
```

The order matters: the cache provider adds `@cache` and `@endcache` to the Blade engine. If another
extension already uses one of these names, the application does not start and names the conflict.

## Cache a block

Wrap the slow part of a view. `resources/views/sidebar.blade.html`:

```blade
@cache('sidebar', 300)
    <nav>
        @foreach (item in menu)
            <a href="{{ item.url }}">{{ item.label }}</a>
        @endforeach
    </nav>
@endcache
```

The first request renders the block and stores the result for 300 seconds. Requests inside those 300
seconds echo the stored HTML; `menu` is not read and the loop does not run. After 300 seconds the block
is rendered again.

The block's whitespace is stored as rendered: the body is everything between the two tags, including
the line breaks around it.

## Name the key after the data

A chunk is stored under its key alone. The key has to name everything the body depends on, because a
hit skips the body and every check inside it:

```blade
@cache('user_profile_' + user.id.to_string(), 600)
    <p>{{ user.name }}</p>
@endcache
```

Each user gets an entry of their own. With a fixed key, every user would see the profile of the first
one rendered.

## Turn caching off

Set `BLADE_CACHE_DIRECTIVE_ENABLED=false` to render every block on every request. As in PHP, the blocks
are still written to the store; only the reads are skipped.

## Where to go next

[The cache directive](cache-directive.md) lists the TTL forms and what a body may contain.
[Cache stores](cache-stores.md) says which store works on which runtime.
