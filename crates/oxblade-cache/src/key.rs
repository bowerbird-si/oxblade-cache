//! The cache key of a `@cache` block: its first argument, as `Cache::has()` receives it in PHP.

use oxblade::{
    error::{Error, ErrorKind, Result},
    value::Value,
};

/// Reads the key from the first argument of `@cache`.
///
/// PHP passes any value to the cache, which coerces it with warnings for `null`, booleans and floats,
/// prints `Array` for an array, and fails for an object. A string is used as it is and an integer becomes
/// its decimal string, as every PHP store treats it; anything else is an error here.
pub(crate) fn key(value: &Value<'_>) -> Result<String> {
    match value.scalar() {
        Value::Str(text) => Ok(text.into_owned()),
        Value::Int(number) => Ok(number.to_string()),
        other => Err(invalid_key(other.type_name())),
    }
}

/// The error for a key of a type the cache cannot use.
pub(crate) fn invalid_key(type_name: &str) -> Error {
    Error::new(
        ErrorKind::Render,
        format!(
            "`@cache` needs a string or integer cache key, not {type_name}: \
             PHP coerces other values with warnings"
        ),
        None,
    )
}
