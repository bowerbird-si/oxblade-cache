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
    pub(crate) fn register<L: Loader>(self, builder: EnvironmentBuilder<L>) -> Result<EnvironmentBuilder<L>> {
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

/// A date value's distance from the epoch in microseconds, read with PHP's `U` (seconds) and `u`
/// (microseconds) so every fraction of a second survives the rounding.
fn epoch<'a>(cx: &DirectiveContext<'_, 'a>, date: &Value<'a>) -> Result<i64> {
    let formatted = cx.format_date(date, "U.u")?;
    let unreadable = || {
        Error::new(
            ErrorKind::Render,
            format!("`@cache` cannot read the date {formatted} as a TTL"),
            None,
        )
    };
    let Some((seconds, micros)) = formatted.split_once('.') else {
        return Err(unreadable());
    };
    let Some(seconds) = seconds.trim_start_matches('+').parse::<i64>().ok() else {
        return Err(unreadable());
    };
    let Some(micros) = micros.parse::<i64>().ok() else {
        return Err(unreadable());
    };
    seconds
        .checked_mul(1_000_000)
        .and_then(|epoch| epoch.checked_add(micros))
        .ok_or_else(unreadable)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use laravel::time::Timestamp;
    use oxblade::{engine::Environment, error::Result, loader::MemoryLoader};
    use serde_json::json;

    use super::{CacheDirective, Store};

    /// A store that records what the directive does.
    #[derive(Debug, Default)]
    struct Memory {
        body_calls: AtomicUsize,
        reads: Mutex<Vec<String>>,
        writes: Mutex<Vec<(String, String, Duration)>>,
        entries: Mutex<HashMap<String, String>>,
    }

    impl Memory {
        fn reads(&self) -> Vec<String> {
            self.reads.lock().unwrap().clone()
        }

        fn writes(&self) -> Vec<(String, String, Duration)> {
            self.writes.lock().unwrap().clone()
        }
    }

    impl Store for Arc<Memory> {
        fn get(&self, key: &str) -> Result<Option<String>> {
            self.reads.lock().unwrap().push(key.to_owned());
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }

        fn put(&self, key: &str, html: &str, ttl: Duration) -> Result<()> {
            self.writes
                .lock()
                .unwrap()
                .push((key.to_owned(), html.to_owned(), ttl));
            self.entries
                .lock()
                .unwrap()
                .insert(key.to_owned(), html.to_owned());
            Ok(())
        }
    }

    fn clock() -> oxblade::eval::Clock {
        Arc::new(|| Timestamp::constant(1_796_378_400, 0).in_tz("UTC").unwrap())
    }

    /// An environment whose clock is frozen, the directive, and the store it talks to.
    fn environment(
        enabled: bool,
        plain_text: bool,
        views: &[(&str, &str)],
    ) -> (Environment<MemoryLoader>, Arc<Memory>) {
        let memory = Arc::new(Memory::default());
        let resolver = Arc::clone(&memory);
        let mut loader = MemoryLoader::new();
        for (name, source) in views {
            loader = loader.view(*name, *source);
        }
        let counter = Arc::clone(&memory);
        let builder = Environment::builder(loader)
            .plain_text(plain_text)
            .clock(clock())
            .helper(
                "body",
                Arc::new(move |values| {
                    counter.body_calls.fetch_add(1, Ordering::Relaxed);
                    Ok(values.first().cloned().unwrap_or(oxblade::value::Value::Null))
                }),
            );
        let builder = CacheDirective::new(
            enabled,
            Duration::from_secs(3600),
            Arc::new(move || Ok(Box::new(Arc::clone(&resolver)) as Box<dyn Store>)),
        )
        .register(builder)
        .unwrap();
        (builder.build(), memory)
    }

    fn render(env: &Environment<MemoryLoader>, data: serde_json::Value) -> Result<String> {
        env.render_json("page", &data)
    }

    #[test]
    fn a_hit_reads_once_and_never_renders_the_body() {
        let (env, memory) = environment(
            true,
            false,
            &[("page", "@cache('g', 60)x{{ body(n) }}\n@endcache")],
        );
        assert_eq!(render(&env, json!({"n": 1})).unwrap(), "x1\n");
        assert_eq!(memory.body_calls.load(Ordering::Relaxed), 1);
        assert_eq!(render(&env, json!({"n": 2})).unwrap(), "x1\n");
        assert_eq!(memory.body_calls.load(Ordering::Relaxed), 1);
        assert_eq!(memory.reads(), ["g", "g"]);
        assert_eq!(
            memory.writes(),
            [("g".to_owned(), "x1\n".to_owned(), Duration::from_secs(60))]
        );
    }

    #[test]
    fn a_plain_text_render_is_refused_before_the_store_is_used() {
        let (env, memory) = environment(true, true, &[("page", "@cache('g', 60)x\n@endcache")]);
        let error = render(&env, json!({})).unwrap_err().to_string();
        assert!(error.contains("plain-text view"), "{error}");
        assert!(memory.reads().is_empty() && memory.writes().is_empty());
    }

    #[test]
    fn the_store_receives_whole_seconds_like_php() {
        for (argument, seconds) in [
            ("60", 60),
            ("2.9", 2),
            ("'90'", 90),
            ("'90.7'", 90),
            ("0", 0),
            ("-5", 0),
            ("now().add_seconds(3)", 3),
            ("now().add_seconds(3).add_milliseconds(200)", 4),
            ("now().add_microseconds(100)", 1),
            ("now().sub_second()", 0),
            ("now().add_days(1)", 86400),
            ("now().add_hours(1)", 3600),
        ] {
            let (env, memory) = environment(
                true,
                false,
                &[("page", &format!("@cache('g', {argument})x\n@endcache"))],
            );
            render(&env, json!({})).unwrap();
            assert_eq!(memory.writes()[0].2, Duration::from_secs(seconds), "{argument}");
        }
        let (env, memory) = environment(true, false, &[("page", "@cache('g')x\n@endcache")]);
        render(&env, json!({})).unwrap();
        assert_eq!(memory.writes()[0].2, Duration::from_secs(3600), "the default TTL");
    }

    #[test]
    fn a_ttl_the_port_rejects_fails_the_render_and_stores_nothing() {
        for argument in ["null", "true", "'1 hour'", "4000000000"] {
            let (env, memory) = environment(
                true,
                false,
                &[("page", &format!("@cache('g', {argument})x\n@endcache"))],
            );
            assert!(render(&env, json!({})).is_err(), "{argument}");
            assert!(memory.writes().is_empty(), "{argument}");
        }
    }

    #[test]
    fn an_integer_key_is_its_decimal_string_and_other_keys_are_errors() {
        let (env, memory) = environment(true, false, &[("page", "@cache(123)x\n@endcache")]);
        render(&env, json!({})).unwrap();
        assert_eq!(memory.reads(), ["123"]);
        for argument in ["null", "true", "1.5"] {
            let (env, memory) = environment(
                true,
                false,
                &[("page", &format!("@cache({argument})x\n@endcache"))],
            );
            assert!(render(&env, json!({})).is_err(), "{argument}");
            assert!(memory.reads().is_empty(), "{argument}");
        }
    }

    #[test]
    fn a_disabled_directive_writes_without_reading() {
        let (env, memory) = environment(false, false, &[("page", "@cache('g', 60)x{{ n }}\n@endcache")]);
        assert_eq!(render(&env, json!({"n": 1})).unwrap(), "x1\n");
        assert_eq!(render(&env, json!({"n": 2})).unwrap(), "x2\n");
        assert!(memory.reads().is_empty());
        assert_eq!(memory.writes().len(), 2);
    }

    #[test]
    fn a_body_that_leaves_early_is_written_and_not_stored() {
        let (env, memory) = environment(
            true,
            false,
            &[(
                "page",
                "@foreach (i in [1, 2])\n@cache('g', 60)x{{ i }}\n@if(i == 1)@break @endif\n@endcache\n@endforeach",
            )],
        );
        assert_eq!(render(&env, json!({})).unwrap(), "x1\n");
        assert!(memory.writes().is_empty());
    }

    #[test]
    fn a_body_that_depends_on_parent_is_written_and_not_stored() {
        let (env, memory) = environment(
            true,
            false,
            &[
                ("layout", "<b>@yield('content')</b>"),
                (
                    "page",
                    "@extends('layout')\n@section('content')\n@cache('g', 60)@parent body\n@endcache\n@endsection",
                ),
            ],
        );
        let html = render(&env, json!({})).unwrap();
        assert!(html.contains(" body"), "{html}");
        assert!(memory.writes().is_empty(), "{html}");
    }
}
