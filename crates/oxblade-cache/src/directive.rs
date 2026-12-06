//! The `@cache` / `@endcache` block directive: PHP's two directives as one lazy block.

use std::{sync::Arc, time::Duration};

use oxblade::{
    check::Signature,
    engine::EnvironmentBuilder,
    error::{Error, ErrorKind, Result},
    extend::{Body, DirectiveArgs, DirectiveContext, DirectiveOutput},
    loader::Loader,
    shape::TypeDesc,
    value::Value,
};

use crate::{key, ttl};

/// A cache store as the directive uses it: the two synchronous operations of PHP's `Cache` calls.
pub(crate) trait Store: Send + Sync {
    /// `Cache::get($key)`: the stored chunk, or `None` when the key has no value or has expired.
    fn get(&self, key: &str) -> Result<Option<String>>;
    /// `Cache::put($key, $html, $ttl)`.
    fn put(&self, key: &str, html: &str, ttl: Duration) -> Result<()>;
}

/// Resolves the store for one block when its first operation happens.
pub(crate) type Resolve = Arc<dyn Fn() -> Result<Box<dyn Store>> + Send + Sync>;

/// `@cache($key, $ttl = null)` … `@endcache`: the port of `BladeCacheDirectiveServiceProvider`.
pub(crate) struct CacheDirective {
    /// `blade-cache-directive.enabled`: false skips every read and keeps every write.
    pub(crate) enabled: bool,
    /// `blade-cache-directive.ttl`: the TTL of a block without a second argument.
    pub(crate) default_ttl: Duration,
    /// The store resolver.
    pub(crate) resolve: Resolve,
}

impl CacheDirective {
    /// Creates the directive with its configuration and its store resolver.
    pub(crate) fn new(enabled: bool, default_ttl: Duration, resolve: Resolve) -> Self {
        Self {
            enabled,
            default_ttl,
            resolve,
        }
    }

    /// Registers `@cache` and `@endcache`.
    pub(crate) fn register<L: Loader>(
        self,
        builder: EnvironmentBuilder<L>,
    ) -> Result<EnvironmentBuilder<L>> {
        builder.block_directive_fn_lazy_with_signature(
            "cache",
            "endcache",
            move |args, body, out, cx| self.block(&args, &body, out, cx),
            Signature::new(
                vec![TypeDesc::Any, TypeDesc::Option(Box::new(TypeDesc::Any))],
                TypeDesc::Null,
            ),
        )
    }

    /// One evaluation of the block, in PHP's order.
    fn block<'r, 'a>(
        &self,
        args: &DirectiveArgs<'r, 'a>,
        body: &Body<'_>,
        out: &mut DirectiveOutput<'_>,
        cx: &DirectiveContext<'r, 'a>,
    ) -> Result<()> {
        if cx.plain_text() {
            return Err(plain_text());
        }
        let values = args.values();
        if values.is_empty() || values.len() > 2 {
            return Err(arity(values.len()));
        }
        let key = key::key(&values[0])?;
        let argument = values.get(1);
        if !self.enabled {
            let html = body.render()?;
            if incomplete(body) {
                return out.raw(html.as_str());
            }
            let ttl = self.ttl(argument, cx)?;
            let store = (self.resolve)()?;
            return write(store, &key, html.as_str(), ttl, out);
        }
        let store = (self.resolve)()?;
        if let Some(hit) = store.get(&key)? {
            return out.raw(&hit);
        }
        let html = body.render()?;
        if incomplete(body) {
            return out.raw(html.as_str());
        }
        let ttl = self.ttl(argument, cx)?;
        write(store, &key, html.as_str(), ttl, out)
    }

    /// `Cache::put()`'s TTL, resolved when the miss is written: the second argument, else the default.
    fn ttl<'a>(&self, argument: Option<&Value<'a>>, cx: &DirectiveContext<'_, 'a>) -> Result<Duration> {
        let now = epoch(cx, &cx.call("now", Vec::new())?)?;
        ttl::resolve(argument, self.default_ttl, now, |date| epoch(cx, date))
    }
}

/// A body PHP's `@endcache` never sees: `@break` or `@continue` left it early, or it still depends on
/// `@parent`. It is written and not stored.
fn incomplete(body: &Body<'_>) -> bool {
    body.interrupted() || body.has_deferred_parent()
}

/// Stores a rendered body, then writes it: `Cache::put()` followed by `echo` in PHP.
fn write(
    store: Box<dyn Store>,
    key: &str,
    html: &str,
    ttl: Duration,
    out: &mut DirectiveOutput<'_>,
) -> Result<()> {
    store.put(key, html, ttl)?;
    out.raw(html)
}

fn arity(count: usize) -> Error {
    Error::new(
        ErrorKind::Render,
        format!("`@cache` takes a cache key and an optional TTL: {count} arguments given"),
        None,
    )
}

fn plain_text() -> Error {
    Error::new(
        ErrorKind::Render,
        "`@cache` is not supported in a plain-text view: a stored chunk is HTML",
        None,
    )
}

/// A date value's distance from the epoch in milliseconds, read with PHP's `U` (seconds) and `v`
/// (milliseconds) so the fraction survives.
fn epoch<'a>(cx: &DirectiveContext<'_, 'a>, date: &Value<'a>) -> Result<i64> {
    let formatted = cx.format_date(date, "U.v")?;
    let unreadable = || {
        Error::new(
            ErrorKind::Render,
            format!("`@cache` cannot read the date {formatted} as a TTL"),
            None,
        )
    };
    let Some((seconds, millis)) = formatted.split_once('.') else {
        return Err(unreadable());
    };
    let Some(seconds) = seconds.trim_start_matches('+').parse::<i64>().ok() else {
        return Err(unreadable());
    };
    let Some(millis) = millis.parse::<i64>().ok() else {
        return Err(unreadable());
    };
    seconds
        .checked_mul(1000)
        .and_then(|epoch| epoch.checked_add(millis))
        .ok_or_else(unreadable)
}
