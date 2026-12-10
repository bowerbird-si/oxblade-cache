# Cookbook

Tested Blade and Rust recipes for per-user fragments, versioned navigation, TTL testing, blocking stores, nested blocks and eviction.

The first three recipes below are rendered by `crates/oxblade-cache/examples/cookbook.rs`, which CI
builds and runs.

## Cache a partial per user

**Goal.** A view that is expensive to build and differs per user, such as a profile block that reads
a dozen relations. Cache one entry per user, so each user pays for the first render only.

**Setup.** Nothing beyond the provider. Use the default `memory` store in development and a shared
store such as `database` or `redis` in production, so the entries outlive a process.

**Template.** `resources/views/profile.blade.html`:

```blade
@cache('profile_' + user.id.to_string(), 600)
    <section class="profile">
        <h2>{{ user.name }}</h2>
        <p>{{ user.bio }}</p>
    </section>
@endcache
```

**Call.** A handler passes the user and returns the view:

```rust
let user = serde_json::json!({ "id": 7, "name": "Ada", "bio": "Engineer" });
let html = view("profile", serde_json::json!({ "user": user })).render()?;
assert_eq!(
    html.as_str(),
    "<section class=\"profile\">\n        <h2>Ada</h2>\n        <p>Engineer</p>\n    </section>\n"
);
```

A handler returns `view("profile", json!({ "user": user }))` instead of calling `render()`.

**How it works.** The key contains the user's id, so the second render for Ada is served from the cache
even when the data differs, and Grace gets an entry of her own. The entry lives for 600 seconds; the
next render after that builds the block again.

**Pitfall.** The key decides what a chunk contains. A hit does not read `user`, so any value the body
uses that the key does not name is stale by design: add it to the key.

## Cache a navigation for everyone and replace it by version

**Goal.** A navigation bar that is the same for every visitor. Cache one entry for all of them, and
replace it when the menu changes.

**Template.** `resources/views/navigation.blade.html`:

```blade
@cache('navigation_' + nav_version, 300)
    <nav>
        @foreach (item in menu)
            <a href="{{ item.url }}">{{ item.label }}</a>
        @endforeach
    </nav>
@endcache
```

**Call.** Pass the menu with a version. The version is a value you change when the menu changes:

```rust
let menu = |version: &str, label: &str| {
    serde_json::json!({ "nav_version": version, "menu": [{ "url": "/docs", "label": label }] })
};
let docs = view("navigation", menu("3", "Docs")).render()?;
// The menu passed now is ignored: version 3 is served from the cache.
assert_eq!(
    view("navigation", menu("3", "ignored on a hit")).render()?.as_str(),
    docs.as_str()
);
// A new version is a new key, so the menu renders again.
let guides = view("navigation", menu("4", "Guides")).render()?;
assert!(guides.as_str().contains("Guides"));
```

**How it works.** The key names the version instead of the data. Every render with the same version
shares one entry; raising the version starts a new entry, and the old one expires on its own.

**Pitfall.** A version that never changes is a menu that never updates. Keep it in the data the
application already keeps with the menu, as a constant or a setting.

## Let a TTL end, and reach a store that waits

**Goal.** Rely on the TTL, and keep tests on a single-threaded runtime working with a store that waits
for I/O.

**Call.** The TTL counts on the application's clock, so a test moves the clock instead of sleeping.
This continues the previous recipe, with its `menu` and the application as `app`:

```rust
app.travel(std::time::Duration::from_secs(301));
let after = view("navigation", menu("4", "Manual")).render()?;
assert!(after.as_str().contains("Manual"));
```

The stores `database` and `redis` answer a plain render on the runtime `Application::run` starts. On a
single-threaded runtime, as `#[laravel::test]` and a plain `#[tokio::test]` use, wrap the render:

```rust
let hit = menu("4", "ignored on a hit");
let blocking = oxblade_cache::laravel::render_blocking(move || {
    view("navigation", hit).render()
})
.await?;
assert_eq!(blocking.as_str(), after.as_str());
```

**How it works.** `render_blocking` runs the whole render on a blocking thread, so the runtime keeps
driving the store while the render waits for it. Await it as a future.

**Pitfall.** On the main runtime `render_blocking` is not needed, and there it only moves the render
to a blocking thread. The `memory` and `discard` stores answer every runtime without it.

## Nest blocks and evict with a zero TTL

**Goal.** Compose nested `@cache` fragments with independent keys and TTLs, or force an entry to be evicted and skipped during preview renders by passing a TTL of `0`.

**Template.** `resources/views/dashboard.blade.html`:

```blade
@cache('dashboard_frame_' + tenant.id.to_string(), now().add_hours(1))
    <section class="frame">
        @cache('sidebar_links_' + locale, 600)
            <nav>{{ sidebar_title }}</nav>
        @endcache
    </section>
@endcache
```

To evict a stale entry and render fresh output without changing the template structure, pass `0` as the TTL when preview mode is active:

```blade
@cache('article_' + article.id.to_string(), if is_preview { 0 } else { 1800 })
    <article>{{ article.body }}</article>
@endcache
```

**How it works.** Each nested block tracks its own key and TTL on an internal stack (unlike the PHP package, where closing an inner block clears the outer key). When a block's TTL resolves to `0` or less, the body renders, nothing is written, and any existing entry under that key is removed from the store.

**Pitfall.** If the outer block hits the cache, the inner block is not evaluated at all—its shorter TTL only takes effect when the outer block misses. Put the shorter-TTL fragment outside the longer-TTL block if the inner block must refresh independently.
