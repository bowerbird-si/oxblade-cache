// Test code may unwrap.
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

//! `@cache` in a Laravel for Rust application: the framework's cache stores and runtimes.

mod common;

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use common::{Failed, RecordingStore, Result, Setup, Store, render};
use laravel::{
    config::{Config, Env, cache::StoreConfig},
    foundation::ServiceProvider,
    testing::{MakesConsoleRequests, MakesHttpRequests},
};
use oxblade_cache::{BladeCacheDirectiveConfig, laravel::render_blocking};
use oxblade_laravel::try_register_blade_extensions;

const PAGE: &str = "@cache('g', 60)\nHello, tick {{ tick() }}\n@endcache\n";

async fn page(setup: Setup) -> (Arc<tempfile::TempDir>, laravel::Application) {
    setup.view("page", PAGE).build().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_route_caches_its_chunk_in_the_database_store() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = setup
        .store(Store::Database)
        .page_route()
        .view(
            "page",
            "@cache('greeting', 60)\nHello {{ name }}, tick {{ tick() }}.\n@endcache\n",
        )
        .build()
        .await;

    let first = app.get("/page").await;
    first.assert_ok();
    assert_eq!(first.text(), "Hello Ada, tick 1.\n");
    let second = app.get("/page").await;
    second.assert_ok();
    assert_eq!(second.text(), "Hello Ada, tick 1.\n");
    assert_eq!(ticks.load(Ordering::SeqCst), 1, "the second request is a hit");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_database_store_answers_a_plain_render_on_a_multithread_runtime() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup.store(Store::Database)).await;
    let first = render(&app, "page", serde_json::json!({})).await?;
    app.travel(Duration::from_secs(1));
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, first, "a hit inside the TTL");
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    app.travel(Duration::from_secs(60));
    let third = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(third, "Hello, tick 2\n", "a miss at the TTL's end");
    assert_eq!(ticks.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn the_database_store_needs_render_blocking_on_a_singlethread_runtime() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup.store(Store::Database)).await;
    let refused = render(&app, "page", serde_json::json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("thread that cannot wait") && refused.contains("render_blocking"),
        "{refused}"
    );
    assert_eq!(ticks.load(Ordering::SeqCst), 0, "the body did not run");
    let renders = app
        .scope(async || {
            let mut renders = Vec::new();
            for _ in 0..2 {
                renders.push(
                    render_blocking(|| {
                        laravel::view::view("page", serde_json::json!({}))
                            .render()
                            .map(|html| html.into_string())
                    })
                    .await?,
                );
            }
            Ok::<_, Failed>(renders)
        })
        .await?;
    assert_eq!(renders, ["Hello, tick 1\n", "Hello, tick 1\n"]);
    assert_eq!(ticks.load(Ordering::SeqCst), 1, "the second render is a hit");
    Ok(())
}

#[tokio::test]
async fn the_memory_store_answers_a_plain_render_on_a_singlethread_runtime() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup).await;
    let first = render(&app, "page", serde_json::json!({})).await?;
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, first);
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn the_discard_store_never_hits() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup.store(Store::Discard)).await;
    let first = render(&app, "page", serde_json::json!({})).await?;
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, "Hello, tick 2\n");
    assert_eq!(ticks.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn an_entry_that_is_not_a_chunk_is_an_error() -> Result<()> {
    let (_root, app) = page(Setup::new()).await;
    app.scope(async || laravel::cache::put("g", 42, Duration::from_secs(60)).await)
        .await?;
    let error = render(&app, "page", serde_json::json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("not a cached chunk"), "{error}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_error_fails_the_render() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup.recording(RecordingStore::failing())).await;
    let error = render(&app, "page", serde_json::json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("backend down"), "{error}");
    assert_eq!(ticks.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_write_error_fails_the_render_after_the_body_runs() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let store = RecordingStore::failing_put();
    let (_root, app) = page(setup.recording(store.clone())).await;
    let error = render(&app, "page", serde_json::json!({})).await.unwrap_err();
    assert!(error.to_string().contains("write failed"), "{error}");
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    assert_eq!(
        store.take(),
        [
            serde_json::json!({"fn": "get", "key": "laravel_cache_g"}),
            serde_json::json!({"fn": "put", "key": "laravel_cache_g", "seconds": 60}),
        ]
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_throwing_body_writes_nothing_to_the_store() -> Result<()> {
    let store = RecordingStore::new();
    let (_root, app) = Setup::new()
        .recording(store.clone())
        .view("page", "@cache('g', 60)partial {{ fail_render() }}\n@endcache")
        .build()
        .await;
    let error = render(&app, "page", serde_json::json!({})).await.unwrap_err();
    assert!(error.to_string().contains("boom"), "{error}");
    assert_eq!(
        store.take(),
        [serde_json::json!({"fn": "get", "key": "laravel_cache_g"})]
    );
    Ok(())
}

#[tokio::test]
async fn the_provider_reads_its_configuration_from_the_environment() -> Result<()> {
    let setup = Setup::new()
        .env("BLADE_CACHE_DIRECTIVE_ENABLED", "false")
        .env("BLADE_CACHE_DIRECTIVE_TTL", "30");
    let ticks = setup.ticks();
    let (_root, app) = page(setup).await;
    let section = app.config().section::<BladeCacheDirectiveConfig>();
    assert!(!section.enabled);
    assert_eq!(section.ttl, Duration::from_secs(30));
    let first = render(&app, "page", serde_json::json!({})).await?;
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, "Hello, tick 2\n", "a disabled directive never reads");
    assert_eq!(ticks.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn the_defaults_match_php() -> Result<()> {
    let (_root, app) = Setup::new().build().await;
    let section = app.config().section::<BladeCacheDirectiveConfig>();
    assert!(section.enabled);
    assert_eq!(section.ttl, Duration::from_secs(3600));
    Ok(())
}

#[tokio::test]
async fn a_configured_ttl_over_100_years_stops_the_boot() -> Result<()> {
    let setup = Setup::new().directive(true, 100 * 365 * 24 * 3600 + 1);
    let error = setup.create().await.1.boot().await.unwrap_err();
    assert!(error.to_string().contains("over 100 years"), "{error}");
    Ok(())
}

/// Registers `@endcache` as an inline directive, which `@cache` needs as its closing tag.
struct EndcacheTaken;

impl ServiceProvider for EndcacheTaken {
    fn config(&self, config: &mut Config, _: &Env) {
        try_register_blade_extensions(config, |builder, _| builder.directive("endcache", "taken"));
    }
}

#[tokio::test]
async fn a_name_conflict_stops_the_boot_with_its_message() -> Result<()> {
    let setup = Setup::new().providers(|providers| {
        providers.add(EndcacheTaken);
    });
    let error = setup.create().await.1.boot().await.unwrap_err();
    let message = error.to_string();
    assert!(message.contains("@endcache"), "{message}");
    Ok(())
}

#[tokio::test]
async fn the_environment_is_parsed_by_the_framework() -> Result<()> {
    // PHP's `env()` returns `off` as a string, and PHP treats every string but "0" as true.
    let setup = Setup::new().env("BLADE_CACHE_DIRECTIVE_ENABLED", "off");
    let ticks = setup.ticks();
    let (_root, app) = page(setup).await;
    assert!(!app.config().section::<BladeCacheDirectiveConfig>().enabled);
    render(&app, "page", serde_json::json!({})).await?;
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(second, "Hello, tick 2\n");
    assert_eq!(ticks.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn a_markdown_mail_renders_both_parts() -> Result<()> {
    let setup = Setup::new();
    let ticks = setup.ticks();
    let (_root, app) = page(setup).await;
    let message = app
        .scope(async || {
            let html = laravel::view::view("page", ());
            let text = html
                .clone()
                .with_html("__oxblade_mail_text", laravel::view::Html::raw(""));
            laravel::mail::render(laravel::mail::Message::new().html(html).text(text))
        })
        .await?;
    assert_eq!(message.html().map(AsRef::as_ref), Some("Hello, tick 1\n"));
    assert!(message.text().is_some_and(|text| text.contains("Hello, tick 1")));
    assert_eq!(
        ticks.load(Ordering::SeqCst),
        1,
        "the text part reuses the HTML part's chunk"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_redis_store_answers_a_plain_render() -> Result<()> {
    let Ok(url) = std::env::var("OXBLADE_CACHE_TEST_REDIS_URL") else {
        eprintln!("skipped: OXBLADE_CACHE_TEST_REDIS_URL is not set, so no Redis server is known");
        return Ok(());
    };
    let setup = Setup::new().env("REDIS_URL", url).env("CACHE_STORE", "redis");
    let ticks = setup.ticks();
    let (_root, app) = page(setup).await;
    let first = render(&app, "page", serde_json::json!({})).await?;
    let second = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, first);
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    Ok(())
}

/// Laravel rounds a date up to whole seconds: `ceil()` of the milliseconds between now and the date.
/// So a date a fraction of a second ahead stores the chunk for one second, down to the microsecond.
#[tokio::test]
async fn a_date_a_fraction_of_a_second_ahead_stores_the_chunk_for_one_second() -> Result<()> {
    let setup = Setup::new().view(
        "page",
        "@cache('g', now().add_microseconds(100))\nHello, tick {{ tick() }}\n@endcache\n",
    );
    let ticks = setup.ticks();
    let (_root, app) = setup.build().await;
    let first = render(&app, "page", serde_json::json!({})).await?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(
        render(&app, "page", serde_json::json!({})).await?,
        first,
        "the second render is a hit"
    );
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    app.travel(Duration::from_secs(1));
    assert_eq!(
        render(&app, "page", serde_json::json!({})).await?,
        "Hello, tick 2\n",
        "one second later the entry has expired"
    );
    Ok(())
}

#[test]
fn a_waiting_store_can_use_a_timer_when_the_render_runtime_has_none() -> Result<()> {
    let without_timer = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    let store = RecordingStore::timed();
    let setup = Setup::new().recording(store.clone()).view("page", PAGE);
    let (_root, app) = without_timer.block_on(setup.build());
    let first = without_timer.block_on(render(&app, "page", serde_json::json!({})))?;
    let second = without_timer.block_on(render(&app, "page", serde_json::json!({})))?;
    assert_eq!(first, "Hello, tick 1\n");
    assert_eq!(second, first);
    assert_eq!(store.take().len(), 3);
    Ok(())
}

#[test]
fn a_local_set_can_render_with_a_waiting_store() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let setup = Setup::new()
        .recording(RecordingStore::yielding())
        .view("page", PAGE);
    let (_root, app) = runtime.block_on(setup.build());
    let html =
        tokio::task::LocalSet::new().block_on(&runtime, render(&app, "page", serde_json::json!({})))?;
    assert_eq!(html, "Hello, tick 1\n");
    Ok(())
}

/// A waiting render spawned on a single-worker multi-thread runtime must hand off its worker core so
/// an application-runtime task driving the cache connection (such as a shared Redis driver) can run.
#[test]
fn a_worker_spawned_render_does_not_starve_a_store_driven_by_the_application_runtime() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async move {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<tokio::sync::oneshot::Sender<()>>();
        let driver = tokio::spawn(async move {
            while let Some(reply) = rx.recv().await {
                let _ = reply.send(());
            }
        });

        let store = RecordingStore::gated(tx);
        let setup = Setup::new().recording(store.clone()).view("page", PAGE);
        let ticks = setup.ticks();
        let (_root, app) = setup.build().await;

        let first = tokio::spawn({
            let app = app.clone();
            async move { render(&app, "page", serde_json::json!({})).await }
        })
        .await
        .unwrap()?;
        let second = tokio::spawn({
            let app = app.clone();
            async move { render(&app, "page", serde_json::json!({})).await }
        })
        .await
        .unwrap()?;
        assert_eq!(first, "Hello, tick 1\n");
        assert_eq!(second, first);
        assert_eq!(ticks.load(Ordering::SeqCst), 1);
        assert_eq!(store.take().len(), 3);

        driver.abort();
        Ok::<(), laravel::Error>(())
    })?;
    Ok(())
}

/// The first member of a failover store that answers is the one used, so a failover that leads to
/// `memory` answers a plain render on a single-threaded runtime too, however many failovers it takes.
#[tokio::test]
async fn a_failover_that_starts_with_memory_answers_a_plain_render() -> Result<()> {
    for hops in [1, 12] {
        let setup = Setup::new().config(move |config| {
            config.cache.add_store("spare", StoreConfig::Memory);
            config.cache.default = "main".into();
            config.cache.add_store("main", StoreConfig::failover(["hop-1"]));
            for hop in 1..hops {
                config.cache.add_store(
                    format!("hop-{hop}"),
                    StoreConfig::failover([format!("hop-{}", hop + 1)]),
                );
            }
            config
                .cache
                .add_store(format!("hop-{hops}"), StoreConfig::failover(["spare"]));
        });
        let ticks = setup.ticks();
        let (_root, app) = page(setup).await;
        let first = render(&app, "page", serde_json::json!({})).await?;
        assert_eq!(first, "Hello, tick 1\n", "{hops} failovers");
        assert_eq!(render(&app, "page", serde_json::json!({})).await?, first);
        assert_eq!(ticks.load(Ordering::SeqCst), 1);
    }
    Ok(())
}

/// Outside an application's scope there is nothing to render with, so the call is an error.
#[tokio::test]
async fn render_blocking_outside_an_application_is_an_error() {
    let error = render_blocking(|| Ok::<_, laravel::Error>(()))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("needs a Laravel application"), "{error}");
}

/// Without a Tokio runtime there is no thread to render on, so the call is an error there too.
#[test]
fn render_blocking_without_a_tokio_runtime_is_an_error() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (_root, app) = runtime.block_on(Setup::new().view("page", PAGE).build());
    drop(runtime);

    let mut call =
        std::pin::pin!(app.scope(async || { render_blocking(|| Ok::<_, laravel::Error>(())).await }));
    let std::task::Poll::Ready(result) = call
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    else {
        panic!("the call stayed pending");
    };
    let error = result.unwrap_err().to_string();
    assert!(error.contains("needs a Tokio runtime"), "{error}");
    Ok(())
}

#[tokio::test]
async fn blade_check_rejects_a_block_with_too_many_arguments_or_no_key() -> Result<()> {
    for template in [
        "@cache('g', 60, 'extra')\nHello\n@endcache\n",
        "@cache()\nHello\n@endcache\n",
    ] {
        let setup = Setup::new().view("page", template);
        let (_root, app) = setup.create().await;
        app.boot().await.unwrap();
        app.command("blade:check").await.assert_failed();
    }
    Ok(())
}

/// The guide shows these templates; this test renders them, so they cannot drift from the engine.
#[tokio::test]
async fn the_templates_shown_in_the_guide_render() -> Result<()> {
    let setup = Setup::new()
        .view(
            "sidebar",
            "@cache('sidebar', 300)\n    <nav>\n        @foreach (item in menu)\n            <a href=\"{{ item.url }}\">{{ item.label }}</a>\n        @endforeach\n    </nav>\n@endcache",
        )
        .view(
            "profile",
            "@cache('user_profile_' + user.id.to_string(), 600)\n    <p>{{ user.name }}</p>\n@endcache",
        )
        .view(
            "migrated",
            concat!(
                "@cache('a' + str::ucfirst(k))\n",
                "@cache('g', now().add_seconds(90))\n",
                "@cache('g', now().add_days(1))\n",
                "@cache('g', 2.9)\n",
                "@cache('g', 3)\n",
                "x\n",
                "@endcache\n@endcache\n@endcache\n@endcache\n@endcache\n",
            ),
        );
    let (_root, app) = setup.build().await;

    let menu = serde_json::json!({ "menu": [{ "url": "/docs", "label": "Docs" }] });
    let first = render(&app, "sidebar", menu.clone()).await?;
    // As in PHP's Blade, a directive swallows the newline after it, so the indentation before
    // `@foreach` and `@endforeach` stays in the output.
    assert_eq!(
        first,
        "<nav>\n                    <a href=\"/docs\">Docs</a>\n            </nav>\n"
    );
    assert_eq!(
        render(&app, "sidebar", menu).await?,
        first,
        "served from the cache"
    );

    let user = |id: i64, name: &str| serde_json::json!({ "user": { "id": id, "name": name } });
    let ada = render(&app, "profile", user(7, "Ada")).await?;
    // The view's leading whitespace is trimmed, as Laravel's view engine trims it.
    assert_eq!(ada, "<p>Ada</p>\n");
    assert_eq!(render(&app, "profile", user(7, "Changed")).await?, ada);
    assert_eq!(
        render(&app, "profile", user(8, "Grace")).await?,
        "<p>Grace</p>\n",
        "another user is another entry"
    );

    let migrated = render(&app, "migrated", serde_json::json!({ "k": "x" })).await?;
    assert_eq!(migrated, "x\n");
    Ok(())
}
