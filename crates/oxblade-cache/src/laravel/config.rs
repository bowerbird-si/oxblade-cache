//! The package's configuration: the two keys of PHP's `config/blade-cache-directive.php`.

use std::time::Duration;

use laravel::config::Section;

/// Settings of the `@cache` directive.
///
/// The provider reads the section from the environment. An application overrides fields in
/// `with_config(|config, _| config.section_mut::<BladeCacheDirectiveConfig>().enabled = false)`.
///
/// ```rust
/// use std::time::Duration;
/// use laravel::config::Env;
/// use oxblade_cache::BladeCacheDirectiveConfig;
///
/// let defaults = BladeCacheDirectiveConfig::from_env(&Env::from_iter([("APP_ENV", "testing")]));
/// assert!(defaults.enabled);
/// assert_eq!(defaults.ttl, Duration::from_secs(3600));
///
/// let custom = BladeCacheDirectiveConfig::from_env(&Env::from_iter([
///     ("BLADE_CACHE_DIRECTIVE_ENABLED", "false"),
///     ("BLADE_CACHE_DIRECTIVE_TTL", "30"),
/// ]));
/// assert!(!custom.enabled);
/// assert_eq!(custom.ttl, Duration::from_secs(30));
/// ```
#[derive(Clone, Section)]
pub struct BladeCacheDirectiveConfig {
    /// Whether `@cache` reads stored chunks. `BLADE_CACHE_DIRECTIVE_ENABLED`, `true` by default.
    ///
    /// PHP's `env()` returns most strings as they are and PHP treats every string but `"0"` as true, so
    /// `off` and `no` keep caching on there. Here `false`, `0`, `off`, `no` and `(false)` turn it off.
    #[env("BLADE_CACHE_DIRECTIVE_ENABLED", default = true)]
    pub enabled: bool,
    /// How long a chunk is stored when `@cache` gets no second argument.
    /// `BLADE_CACHE_DIRECTIVE_TTL`, a whole number of seconds, `3600` (one hour) by default.
    ///
    /// A value over 100 years stops the application when it boots: the cache store cannot represent
    /// such an expiry and would keep the chunk forever.
    #[env("BLADE_CACHE_DIRECTIVE_TTL", seconds, default = 3600)]
    pub ttl: Duration,
}
