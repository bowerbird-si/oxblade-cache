# Security

`@cache` stores HTML and replays it as trusted markup. The package parses no untrusted input, but what an application puts in a key and in a cached block decides who sees what.

## Trust boundaries

- **A stored chunk is trusted HTML.** It is the output the template produced, with the same escaping
  as any other render, and it is written to the page without escaping again. Nothing else must be able
  to write a chunk's key: chunks share the application's cache namespace with its other values, so give
  keys a prefix of their own and do not cache request data under those keys elsewhere.
- **A key may contain request data.** A key expression can read anything the view receives. The key
  is passed to the store as it is, with the application's cache prefix in front, and the package does
  not limit its length or contents.
- **A hit skips the body.** Authorization checks, escaping and every other expression inside a cached
  block run when the block is rendered, not when it is served.

## What the package enforces

- A key is a string or an integer; other values fail the render before the body runs.
- A TTL is seconds or a date; `null`, booleans and non-numeric strings fail the render.
- A plain-text render refuses the directive, so a chunk escaped for HTML is never written to plain
  text.
- An entry under a key that is not a chunk fails the render instead of being cast and printed.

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
  cached block only guard the first render.
- **Choose the TTL knowing when the data changes.** A chunk lives for its TTL; nothing invalidates it
  earlier except writing the same key or removing it from the store.
- **Limit keys built from free input.** A key per distinct request value, such as a search term, makes
  the store grow with the traffic.
- **Keep what belongs to one request out of the block.** A chunk is shown to every request its key
  matches, so a one-time token or another per-request value inside a cached block is reused by each of
  them. Leave it out, or name it in the key.

To report a vulnerability, see the repository's [security policy](../SECURITY.md).
