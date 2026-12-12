# Security

`@cache` stores and replays rendered HTML without re-escaping, so cache key design controls isolation and access.

## Trust boundaries

- **A stored chunk is trusted HTML.** It is the output the template produced, with the same escaping
  as any other render, and it is written to the page without escaping again. Nothing else must be able
  to write a chunk's key: chunks share the application's cache namespace with its other values, so give
  keys a prefix of their own and do not cache request data under those keys elsewhere.
- **A key may contain request data.** A key expression can read anything the view receives. The key
  is passed to the store as it is, with the application's cache prefix in front, and the package does
  not limit its length or contents. Keys can appear in diagnostics. Keep secrets out of keys.
- **A hit skips the body.** Authorization checks, escaping and every other expression inside a cached
  block run when the block is rendered, not when it is served.

## What the package enforces

- A key is a string or an integer; other values fail the render before the body runs.
- The TTL is checked on a write. A hit can return a cached chunk even if the supplied TTL would fail
  validation. Request-controlled strings are parsed as numbers, including fractions and exponents.
  Keep the TTL under application control or parse and bound it before rendering.
- A plain-text render refuses the directive, so a chunk escaped for HTML is never written to plain
  text.
- A stored `null` counts as a miss. Other non-string entries fail the render.

## What the application must do

- **Name every input in the key.** A block that reads the user, the locale, the tenant or a setting
  needs each of them in its key:

  ```blade
  @cache('profile_' + user.id.to_string(), 600)
      <p>{{ user.name }}</p>
  @endcache
  ```

  A block cached under a fixed key is shown to everyone, whatever data the later requests carry.
- **Keep authorization outside the block**, or key the block by the user. `@can` and `@auth` inside a
  cached block only guard the first render. A user-keyed chunk can still serve that user after access
  is revoked until the entry expires or is invalidated.
- **Choose the TTL knowing when the data changes.** A chunk lives for its TTL; nothing invalidates it
  earlier except writing the same key or removing it from the store.
- **Check the database key collation.** A case-insensitive collation can make keys that differ only
  in letter case match the same row. Use a case-sensitive collation if case distinguishes users or tenants.
- **Limit keys built from free input.** A key per distinct request value, such as a search term, makes
  the store grow with the traffic.
- **Keep what belongs to one request out of the block.** A chunk is shown to every request its key
  matches, so a one-time token or another per-request value inside a cached block is reused by each of
  them. Leave it out, or name it in the key.

To report a vulnerability, see the repository's [security policy](../SECURITY.md).
