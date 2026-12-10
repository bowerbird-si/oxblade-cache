# Migrating from PHP

This page lists each `ryangjchandler/blade-cache-directive` construct and its equivalent in oxblade-cache, for templates and configuration moving from PHP.

## Templates

Side by side, a PHP Blade cached block translates directly to oxblade with explicit string concatenation and helper methods:

```blade
{{-- PHP Blade (ryangjchandler/blade-cache-directive) --}}
@cache("user_profile_{$user->id}", now()->addMinutes(10))
    <p>{{ $user->name }}</p>
@endcache
```

```blade
{{-- oxblade (oxblade-cache) --}}
@cache('user_profile_' + user.id.to_string(), now().add_minutes(10))
    <p>{{ user.name }}</p>
@endcache
```

| PHP | Rust Blade |
| --- | --- |
| `@cache('sidebar', 300)` … `@endcache` | `@cache('sidebar', 300)` … `@endcache` |
| `@cache('sidebar')` … `@endcache` (the configured TTL) | the same |
| `@cache("user_profile_{$user->id}", 600)` | `@cache('user_profile_' + user.id.to_string(), 600)` |
| `@cache('a' . ucfirst($k))` | `@cache('a' + str::ucfirst(k))` |
| `@cache('g', now()->addSeconds(90))` | `@cache('g', now().add_seconds(90))` |
| `@cache('g', now()->addDay())` | `@cache('g', now().add_days(1))` |
| `@cache('g', 2.9)` | `@cache('g', 2.9)` |
| `@cache('g', null)` (forever) | no equivalent: an error; give a TTL |
| `@cache('g', DateInterval::createFromDateString('3 seconds'))` | `@cache('g', 3)` |
| `@cache('g', now()->diff(...))` | seconds or a date |
| `config()->set('blade-cache-directive.enabled', false)` | `BLADE_CACHE_DIRECTIVE_ENABLED=false`, or `BladeCacheDirectiveConfig` in the application's configuration |

The rest of a template moves as any Blade template does: variables lose their `$`, PHP's function
calls become the engine's helpers, and `foreach` becomes `@foreach (item in items)`.

## Configuration

| PHP | Rust |
| --- | --- |
| `'enabled' => env('BLADE_CACHE_DIRECTIVE_ENABLED', true)` | `BladeCacheDirectiveConfig::enabled`, read from `BLADE_CACHE_DIRECTIVE_ENABLED`, default `true` |
| `'ttl' => env('BLADE_CACHE_DIRECTIVE_TTL', 3600)` | `BladeCacheDirectiveConfig::ttl`, read from `BLADE_CACHE_DIRECTIVE_TTL`, default `3600` seconds |
| `php artisan vendor:publish --tag=blade-cache-directive-config` | nothing to publish: the section has the defaults; override fields in the application's configuration |
| auto-discovery of `BladeCacheDirectiveServiceProvider` | `providers.add(CacheServiceProvider)` after oxblade's `BladeServiceProvider` |
| the `BladeCacheDirective` alias | none; the alias names a class the PHP package does not ship |

## Behaviour that differs

The README's [Differences from PHP](https://github.com/bowerbird-si/oxblade-cache#differences-from-php)
lists every difference with its reason. The ones a template meets first:

- A key is a string or an integer. Other values are errors, before the body renders.
- Zero arguments, or more than two, is an error.
- `@endcache` takes no arguments.
- Nested `@cache` blocks work and each keeps its own key.
- `@break` and `@continue` inside a block write their partial output and store nothing.
- A `@cache` block in a view that is rendered as plain text fails.
