//! The application's default cache store behind the directive's synchronous `Store`.

use laravel::cache::Repository;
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
    let repository = laravel::cache::manager()
        .default_store()
        .map_err(backend)?;
    Ok(Box::new(RepositoryStore { repository }))
}

struct RepositoryStore {
    repository: Repository,
}

impl RepositoryStore {
    /// Whether the store's configured driver answers without waiting.
    fn at_once(&self) -> bool {
        use laravel::config::cache::StoreConfig;

        matches!(
            laravel::config::config().cache.stores.get(self.repository.name()),
            Some(StoreConfig::Memory | StoreConfig::Discard)
        )
    }
}

impl Store for RepositoryStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        let name = self.repository.name();
        let found: Option<Value> = bridge::run(self.repository.get(key), self.at_once(), name)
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
        bridge::run(
            self.repository.put(key, html, ttl),
            self.at_once(),
            self.repository.name(),
        )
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

fn refused(refusal: Refusal<'_>) -> Error {
    let (store, what) = match refusal {
        Refusal::BeforePoll(store) => (
            store,
            "waits on I/O, and this view renders on a thread that cannot wait (a single-threaded \
             runtime); nothing was sent to the store",
        ),
        Refusal::AfterPoll(store) => (
            store,
            "did not answer at once on a thread that cannot wait (a single-threaded runtime); the \
             operation was started and may still complete",
        ),
        Refusal::TimedOut(store) => (
            store,
            "did not answer within 5 seconds; the operation was started and may still complete",
        ),
    };
    Error::new(
        ErrorKind::Render,
        format!(
            "`@cache` cannot use cache store `{store}`: it {what}. Render the view through \
             `oxblade_cache::laravel::render_blocking`, or use the `memory` store."
        ),
        None,
    )
}
