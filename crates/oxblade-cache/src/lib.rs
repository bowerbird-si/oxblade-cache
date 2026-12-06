//! Rust port of [`ryangjchandler/blade-cache-directive`]: `@cache` and `@endcache` for oxblade.
//!
//! `@cache('key', 60)` … `@endcache` stores the rendered chunk of a Blade template in the cache store of a
//! Laravel for Rust application and echoes the stored chunk until it expires. On a hit the body is not
//! rendered. The second argument is a TTL in seconds or a date; without it the configured default of one
//! hour is used.
//!
//! Register [`laravel::CacheServiceProvider`] next to `oxblade_laravel::BladeServiceProvider`; the
//! configuration is [`laravel::BladeCacheDirectiveConfig`]. The [guide](https://oss.bowerbird.si/oxblade-cache/)
//! covers the TTL forms, the store drivers and the differences from PHP.
//!
//! [`ryangjchandler/blade-cache-directive`]: https://github.com/ryangjchandler/blade-cache-directive

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod directive;
mod key;
mod ttl;

pub mod laravel;

pub use laravel::{BladeCacheDirectiveConfig, CacheServiceProvider, render_blocking};

/// The version of this crate.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
