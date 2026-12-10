//! How long a miss is stored: PHP's `Cache::put($key, $value, $ttl)` with the second argument of `@cache`.
//!
//! PHP resolves the TTL when it writes: `Repository::getSeconds()` truncates a number or numeric string to
//! whole seconds, rounds a date up to whole seconds from now, turns 0 or a past date into a `forget()`, and
//! stores forever for `null`. The same happens here, at the same moment.

use std::time::Duration;

use laravel_rust_format_core::PhpNumber;
use oxblade::{
    error::{Error, ErrorKind, Result},
    value::Value,
};

/// The longest TTL `@cache` stores: 100 years.
///
/// The framework turns an expiry it cannot represent into `Duration::MAX`, which the `memory` store keeps
/// without expiry, so a larger TTL would silently mean forever.
pub(crate) const MAX: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

const MICROSECOND: i64 = 1_000_000;

/// Resolves the seconds a miss is stored for.
///
/// `value` is the second argument of `@cache`, if any; without it `default` is used. `now` is the
/// application clock's epoch in microseconds, and `micros` gives a date value's epoch in microseconds:
/// PHP's `ceil()` of the milliseconds between the two keeps every fraction of a second.
pub(crate) fn resolve<'a>(
    value: Option<&Value<'a>>,
    default: Duration,
    now: i64,
    mut micros: impl FnMut(&Value<'a>) -> Result<i64>,
) -> Result<Duration> {
    let duration = match value {
        None => default,
        Some(value) => match value.scalar() {
            Value::Int(count) => seconds(count),
            Value::Float(number) => float(number)?,
            Value::Str(text) => match PhpNumber::from_numeric_str(&text) {
                Some(PhpNumber::Int(count)) => seconds(count),
                Some(PhpNumber::Float(number)) => float(number)?,
                None => return Err(invalid("a string that is not a number")),
            },
            Value::Null => return Err(null()),
            value if value.type_name() == "date" => {
                let delta = micros(&value)?.checked_sub(now).ok_or_else(too_large)?;
                seconds(if delta <= 0 {
                    0
                } else {
                    delta.checked_add(MICROSECOND - 1).ok_or_else(too_large)? / MICROSECOND
                })
            }
            other => return Err(invalid(other.type_name())),
        },
    };
    if duration > MAX {
        return Err(too_large());
    }
    Ok(duration)
}

/// A PHP int of seconds: 0 or less removes the entry instead of storing one.
pub(crate) fn seconds(seconds: i64) -> Duration {
    Duration::from_secs(seconds.max(0) as u64)
}

/// A PHP float of seconds, truncated toward zero as `(int)` does. NaN, infinities and magnitudes beyond a
/// 64-bit integer are errors: PHP's cast is undefined there.
fn float(number: f64) -> Result<Duration> {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    if !number.is_finite() {
        return Err(invalid("NaN or infinity"));
    }
    let truncated = number.trunc();
    if truncated >= LIMIT || truncated < -LIMIT {
        return Err(invalid("a number beyond 64 bits"));
    }
    Ok(seconds(truncated as i64))
}

/// The error for `null`, which PHP stores forever.
fn null() -> Error {
    Error::new(
        ErrorKind::Render,
        "`@cache` cannot store a chunk without an expiry: `null` stores forever in PHP, \
         but the cache store needs a TTL. Give a number of seconds or a date.",
        None,
    )
}

fn invalid(what: &str) -> Error {
    Error::new(
        ErrorKind::Render,
        format!("`@cache` needs a TTL in seconds or a date, not {what}"),
        None,
    )
}

fn too_large() -> Error {
    Error::new(
        ErrorKind::Render,
        "`@cache` TTL is over 100 years, which the cache store cannot represent as an expiry",
        None,
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use oxblade::value::{Object, Value};

    use super::{MAX, resolve, seconds};

    #[derive(Debug)]
    struct Date;

    impl Object<'_> for Date {
        fn type_name(&self) -> &'static str {
            "date"
        }
    }

    fn resolve_value(value: Option<Value<'_>>) -> oxblade::error::Result<Duration> {
        resolve(value.as_ref(), seconds(3600), 1_000_000, |_| Ok(0))
    }

    #[test]
    fn integers_are_seconds_and_zero_or_less_is_nothing() {
        assert_eq!(resolve_value(None).unwrap(), seconds(3600));
        assert_eq!(resolve_value(Some(Value::Int(60))).unwrap(), seconds(60));
        assert_eq!(resolve_value(Some(Value::Int(0))).unwrap(), Duration::ZERO);
        assert_eq!(resolve_value(Some(Value::Int(-5))).unwrap(), Duration::ZERO);
        let largest = i64::try_from(MAX.as_secs()).unwrap_or(0);
        assert_eq!(resolve_value(Some(Value::Int(largest))).unwrap(), MAX);
        assert!(resolve_value(Some(Value::Int(i64::MAX))).is_err());
    }

    #[test]
    fn floats_and_numeric_strings_are_truncated_like_php() {
        for number in [2.9, 90.7, 3600.0] {
            assert_eq!(
                resolve_value(Some(Value::Float(number))).unwrap(),
                seconds(number.trunc() as i64)
            );
        }
        for (text, expected) in [("90", 90), ("90.7", 90), (" 3600 ", 3600), ("+5", 5), ("6e1", 60)] {
            assert_eq!(
                resolve_value(Some(Value::string(text))).unwrap(),
                seconds(expected),
                "{text}"
            );
        }
        assert_eq!(resolve_value(Some(Value::string("-5"))).unwrap(), Duration::ZERO);
    }

    #[test]
    fn other_values_are_errors() {
        for value in [
            Value::string("1 hour"),
            Value::string(""),
            Value::Bool(true),
            Value::List(Vec::new()),
            Value::Float(f64::NAN),
            Value::Float(f64::INFINITY),
            Value::Float(1.0e30),
            Value::string("1e30"),
        ] {
            assert!(
                resolve_value(Some(value.clone())).is_err(),
                "{}",
                value.type_name()
            );
        }
        let null = resolve_value(Some(Value::Null)).unwrap_err().to_string();
        assert!(null.contains("without an expiry"), "{null}");
        let large = resolve_value(Some(Value::string("99999999999999999999"))).unwrap_err();
        assert!(large.to_string().contains("64 bits"), "{large}");
    }

    #[test]
    fn a_date_rounds_up_to_whole_seconds_from_now() {
        let date = Value::object(Date);
        let mut now = 10_500_000;
        let at = |micros: i64| resolve(Some(&date), seconds(1), now, |_| Ok(micros)).unwrap();
        assert_eq!(at(10_500_000), Duration::ZERO, "the date is now");
        assert_eq!(at(9_000_000), Duration::ZERO, "the date is past");
        assert_eq!(at(10_500_001), seconds(1), "a microsecond away");
        assert_eq!(at(11_500_000), seconds(1), "exactly one second away");
        assert_eq!(at(11_500_001), seconds(2));
        assert_eq!(at(20_999_999), seconds(11));
        now = i64::MAX;
        assert!(resolve(Some(&date), seconds(1), now, |_| Ok(i64::MIN)).is_err());
    }
}
