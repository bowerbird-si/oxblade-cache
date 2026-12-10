# The cache directive

`@cache(key, ttl)` caches the rendered HTML between `@cache` and `@endcache` under `key` until the TTL expires.

The directive follows the PHP package's order on every render:

1. The key and the TTL arguments are evaluated.
2. Unless caching is disabled, the key is read once. A hit writes the stored chunk; the body is not
   rendered.
3. A miss renders the body once, resolves the TTL, stores the body under the key, and writes it.

## Keys

The key is any expression that gives a string or an integer. PHP's interpolated strings become
concatenation or `format`:

| PHP | Rust Blade |
| --- | --- |
| `@cache('sidebar', 300)` | `@cache('sidebar', 300)` |
| `@cache("user_profile_{$user->id}")` | `@cache('user_profile_' + user.id.to_string())` |
| `@cache('a' . ucfirst($k))` | `@cache('a' + str::ucfirst(k))` |
| `@cache(123)` and `@cache('123')` | the same entry, as in PHP |

`null`, booleans, floats, lists and maps are render errors. They are evaluated and rejected before the
body renders.

```blade
@cache('user_profile_' + user.id.to_string(), 600)
    <section>
        <h2>{{ user.name }}</h2>
    </section>
@endcache
```

A key must name everything its chunk depends on: the user, the locale, the tenant, any value the body
reads. A hit skips the body, so an `@can` or `@auth` inside it does not run again. Chunks live in the
application's cache under the key with the application's cache prefix, in the same namespace as the
rest of its cached values, so give keys a prefix of their own and write nothing else under them.

## TTL forms

The second argument is resolved only when a miss is written, after the body rendered, exactly as PHP
resolves it:

| Value | Stored for |
| --- | --- |
| integer `n` | `n` seconds; `0` or less stores nothing and removes the entry under the key |
| float, such as `2.9` | 2 seconds, truncated |
| numeric string, such as `'90'` or `'90.7'` | 90 seconds |
| a date, such as `now().add_seconds(90)` | until that instant, rounded up to whole seconds; a past date stores nothing |
| omitted | the configured default, 3600 seconds |

A `DateInterval`, `null`, a boolean and a non-numeric string are errors: Rust Blade has no interval
value, Laravel for Rust's cache has no entry without an expiry, and the other results in PHP are
accidents. A TTL over 100 years is an error too, because the framework turns an expiry it cannot
represent into an entry that never expires.

```blade
{{-- Cache until 90 seconds from the application's clock --}}
@cache('announcements_' + locale, now().add_seconds(90))
    <p>{{ headline }}</p>
@endcache

{{-- TTL <= 0 renders the body, stores nothing and removes any cached entry for the key --}}
@cache('preview_' + draft.id.to_string(), 0)
    <article>{{ draft.title }}</article>
@endcache
```

## When caching is disabled

With `BLADE_CACHE_DIRECTIVE_ENABLED=false` a block is rendered on every request and the stored result
is still written, as in PHP. Once enabled again, the chunks written while disabled are served.

## What the body may contain

The body is ordinary Blade: escaped echoes stay escaped, loops and includes render, `@if` and the other
conditionals work, and `@push` runs when the block renders and not when it is served from the cache.

- **A body that fails stores nothing.** The next render runs it again.
- **`@break` and `@continue` inside the body** leave it early. The partial HTML is written and not
  stored, and the loop continues with the break or continue applied. PHP leaves its output buffer open
  here and loses the start of the view.
- **`@parent` inside the body** means the block depends on its layout. Its HTML is written and not
  stored.
- **Nested `@cache` blocks** each keep their own key and TTL. PHP's nesting is broken: an inner
  `@endcache` clears the outer block's key.

  ```blade
  @cache('layout_shell_' + version, 3600)
      <aside>
          @cache('user_badge_' + user.id.to_string(), 300)
              <span>{{ user.name }}</span>
          @endcache
      </aside>
  @endcache
  ```
- **Plain-text renders refuse `@cache`.** A Markdown mail renders its text part from the same HTML
  chunk as its HTML part; a view rendered directly as plain text fails with a message that names the
  directive.

## Spelling

The directives follow Blade's rules: `@cache` and `@endcache` are case-sensitive, they must not directly
follow a letter, a digit or an underscore (`x@cache` is text), `@@cache` escapes the tag, and neither
tag is compiled inside `@verbatim` or a Blade comment. The newline directly after a tag is swallowed, as
after any Blade directive. `@endcache` takes no arguments.
