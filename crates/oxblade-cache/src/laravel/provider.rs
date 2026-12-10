//! `CacheServiceProvider`: the configuration defaults and the `@cache` / `@endcache` registration.

use std::sync::Arc;

use laravel::{
    config::{Config, Env},
    container::Container,
    foundation::ServiceProvider,
};
use oxblade_laravel::try_register_blade_extensions;

use crate::{BladeCacheDirectiveConfig, directive::CacheDirective, laravel::store, ttl};

/// Registers `@cache` and `@endcache` in a Laravel for Rust application, with their configuration.
///
/// Add it after `oxblade_laravel::BladeServiceProvider`:
///
/// ```no_run
/// use laravel::Application;
/// use oxblade_cache::laravel::CacheServiceProvider;
/// use oxblade_laravel::{BladeEngine, BladeServiceProvider};
///
/// # fn app() -> Application {
/// Application::configure()
///     .with_providers(|providers| {
///         providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
///         providers.add(CacheServiceProvider);
///     })
///     .create()
/// # }
/// ```
///
/// Laravel discovers PHP packages from `composer.json`; a Laravel for Rust application lists every
/// provider itself. If another extension already uses `@cache` or `@endcache`, the application does not
/// boot and names the conflict.
#[derive(Clone, Copy, Debug, Default)]
pub struct CacheServiceProvider;

impl ServiceProvider for CacheServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        try_register_blade_extensions(config, |builder, config| {
            let section = config.section::<BladeCacheDirectiveConfig>();
            CacheDirective::new(section.enabled, section.ttl, Arc::new(store::resolve)).register(builder)
        });
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let ttl = app.config().section::<BladeCacheDirectiveConfig>().ttl;
        if ttl > ttl::MAX {
            return Err(std::io::Error::other(format!(
                "`BLADE_CACHE_DIRECTIVE_TTL` is over 100 years ({} seconds): the cache store cannot \
                 represent such an expiry",
                ttl.as_secs()
            ))
            .into());
        }
        Ok(())
    }
}

/// Renders where `@cache` may wait on its store: the whole render runs on a blocking thread.
///
/// On the runtime `Application::run` starts, every cache store answers a plain render. On a
/// single-threaded runtime, as `#[laravel::test]` uses, only the `memory` and `discard` stores do; the
/// the `database` and `redis` stores need this function. Await it as a future inside the application's
/// scope on the application's runtime, so the runtime keeps driving the store while the render waits
/// for it; anywhere else it is an error.
///
/// ```no_run
/// use laravel::{Application, view::{Html, view}};
///
/// # async fn page(app: &Application) -> laravel::Result<Html> {
/// let html = oxblade_cache::laravel::render_blocking(|| view("welcome", ()).render()).await?;
/// # Ok(html) }
/// ```
pub async fn render_blocking<T, F>(render: F) -> laravel::Result<T>
where
    F: FnOnce() -> laravel::Result<T> + Send + 'static,
    T: Send + 'static,
{
    if laravel::context::Context::current().is_none() {
        return Err(std::io::Error::other(
            "`oxblade_cache::laravel::render_blocking` needs a Laravel application on this thread: \
             await it inside `Application::scope`",
        )
        .into());
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return Err(std::io::Error::other(
            "`oxblade_cache::laravel::render_blocking` needs a Tokio runtime on this thread: await it \
             on the application's runtime",
        )
        .into());
    }
    laravel::task::spawn_blocking(move || super::bridge::off_runtime(render)).await?
}
