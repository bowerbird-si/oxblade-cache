//! The application's default cache store behind the directive's synchronous `Store`.

use laravel::cache::Repository;
use laravel::config::cache::StoreConfig;
use oxblade::error::{Error, ErrorKind, Result};
use serde_json::Value;

use crate::{
    directive::Store,
    laravel::bridge::{self, Refusal},
};

/// The store of one `@cache` block: the application's default cache store, resolved at the block's first
/// operation.
pub(crate) fn resolve() -> Result<Box<dyn Store>> {
    // `laravel::cache::manager()` panics outside an application, so the context is checked first.
    if laravel::context::Context::current().is_none() {
        return Err(Error::new(
            ErrorKind::Render,
            "`@cache` needs a Laravel application on this thread; none is running",
            None,
        ));
    }
    let repository = laravel::cache::manager().default_store().map_err(backend)?;
    Ok(Box::new(RepositoryStore { repository }))
}

struct RepositoryStore {
    repository: Repository,
}

impl RepositoryStore {
    /// Whether the store's configured driver answers without waiting.
    fn at_once(&self) -> bool {
        at_once(
            laravel::config::config().cache.stores.get(self.repository.name()),
            &mut Vec::new(),
        )
    }
}

/// Whether a configured store answers without waiting: `memory` and `discard` do, and so does a
/// failover that starts with one, however long the chain of failovers, because the first member that
/// answers is the one used. `seen` holds the failovers passed on the way, so a loop has no answer.
fn at_once(config: Option<&StoreConfig>, seen: &mut Vec<String>) -> bool {
    match config {
        Some(StoreConfig::Memory | StoreConfig::Discard) => true,
        Some(StoreConfig::Failover(failover)) => {
            let Some(first) = failover.stores.first() else {
                return false;
            };
            if seen.iter().any(|name| name == first) {
                return false;
            }
            seen.push(first.clone());
            at_once(laravel::config::config().cache.stores.get(first), seen)
        }
        _ => false,
    }
}

impl Store for RepositoryStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        let name = self.repository.name();
        let repository = self.repository.clone();
        let owned_key = key.to_owned();
        let operation = async move { repository.get(&owned_key).await };
        let found: Option<Value> = bridge::run(operation, self.at_once(), name)
            .map_err(refused)?
            .map_err(backend)?;
        match found {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(html)) => Ok(Some(html)),
            Some(_) => Err(Error::new(
                ErrorKind::Render,
                format!(
                    "`@cache` found an entry for key `{key}` in cache store `{name}` that is not a cached chunk"
                ),
                None,
            )),
        }
    }

    fn put(&self, key: &str, html: &str, ttl: std::time::Duration) -> Result<()> {
        let repository = self.repository.clone();
        let key = key.to_owned();
        let html = html.to_owned();
        let operation = async move { repository.put(&key, html, ttl).await };
        bridge::run(operation, self.at_once(), self.repository.name())
            .map_err(refused)?
            .map_err(backend)
    }
}

/// An error of the framework's cache, which fails the render as an exception does in PHP.
fn backend(error: laravel::Error) -> Error {
    Error::new(
        ErrorKind::Render,
        format!("`@cache` could not use the cache store: {error}"),
        None,
    )
}

/// The way out of the refusals that come from a single-threaded runtime.
const RENDER_BLOCKING: &str =
    "Render the view through `oxblade_cache::laravel::render_blocking`, or use the `memory` store.";

fn refused(refusal: Refusal<'_>) -> Error {
    let (store, what, way_out) = match refusal {
        Refusal::BeforePoll(store) => (
            store,
            "waits on I/O, and this view renders on a thread that cannot wait (a single-threaded \
             runtime); nothing was sent to the store",
            RENDER_BLOCKING,
        ),
        Refusal::AfterPoll(store) => (
            store,
            "did not answer at once on a thread that cannot wait (a single-threaded runtime); the \
             operation was started and may still complete",
            RENDER_BLOCKING,
        ),
        Refusal::TimedOut(store) => (
            store,
            "did not answer within 5 seconds; an operation already sent to the store may still complete",
            RENDER_BLOCKING,
        ),
        Refusal::Stopped(store) => (store, "stopped before answering", RENDER_BLOCKING),
        Refusal::Start(store, error) => {
            return Error::new(
                ErrorKind::Render,
                format!("`@cache` could not start the runtime for cache store `{store}`: {error}"),
                None,
            );
        }
    };
    Error::new(
        ErrorKind::Render,
        format!("`@cache` cannot use cache store `{store}`: it {what}. {way_out}"),
        None,
    )
}
