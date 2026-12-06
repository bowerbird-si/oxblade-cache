//! `@cache` in a Laravel for Rust application, against the framework's cache stores.

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use common::{Setup, Store};
use laravel::testing::MakesHttpRequests;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_route_caches_its_chunk_in_the_database_store() -> Result<(), Box<dyn std::error::Error>> {
    let ticks = Arc::new(AtomicUsize::new(0));
    let (_root, app) = Setup::new()
        .store(Store::Database)
        .ticks(Arc::clone(&ticks))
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
