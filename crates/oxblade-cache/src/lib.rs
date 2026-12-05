//! Rust port of ryangjchandler/blade-cache-directive: cache chunks of a Blade template with @cache and @endcache in oxblade and Laravel for Rust's cache store.
//!
//! Upstream: <https://github.com/ryangjchandler/blade-cache-directive>
//!
//! ```
//! assert_eq!(oxblade_cache::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!oxblade_cache::version().is_empty());
/// ```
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
