//! `@cache`'s two arguments as request data can supply them: every kind of Blade value as the key and as
//! the TTL, and a foreign entry under the key, each rendered through a real application.

#![no_main]

use std::{
    path::PathBuf,
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use laravel::{Application, crypt::Encrypter, view::view};
use libfuzzer_sys::fuzz_target;
use oxblade_cache::laravel::CacheServiceProvider;
use oxblade_laravel::{BladeEngine, BladeServiceProvider};
use serde_json::{Value as Json, json};
use tokio::runtime::Runtime;

/// The key and the TTL come from the data; the body shows the key, escaped.
const VIEW: &str = "@cache(k, t)\n[{{ k }}]\n@endcache";

/// The longest TTL the directive stores, in seconds.
const MAX_TTL: i64 = 100 * 365 * 24 * 60 * 60;

/// What the second byte of an input makes of the payload as the TTL.
const TTL_KINDS: [Kind; 8] = [
    Kind::Text,
    Kind::Int,
    Kind::Float,
    Kind::Bool,
    Kind::Null,
    Kind::Array,
    Kind::Object,
    Kind::Foreign,
];

/// What the first byte of an input makes of the payload as the key.
const KEY_KINDS: [Kind; 7] = [
    Kind::Text,
    Kind::Int,
    Kind::Float,
    Kind::Bool,
    Kind::Null,
    Kind::Array,
    Kind::Object,
];

/// A kind of Blade value; `Foreign` writes an entry that is not a chunk under the key.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Int,
    Float,
    Bool,
    Null,
    Array,
    Object,
    Foreign,
}

/// An application with the `memory` store, built once; every input uses a key of its own.
struct Running {
    _base: PathBuf,
    runtime: Runtime,
    app: Application,
}

static RUNNING: LazyLock<Running> = LazyLock::new(|| {
    let base = std::env::temp_dir().join(format!("oxblade-cache-fuzz-{}", std::process::id()));
    let views = base.join("resources/views");
    std::fs::create_dir_all(&views).expect("the views directory");
    std::fs::write(views.join("fuzz.blade.html"), VIEW).expect("the view");
    let app = Application::configure()
        .with_env("APP_BASE_PATH", base.display().to_string())
        .with_config(|config, _| {
            let cipher = config.app.cipher;
            config
                .app
                .key
                .get_or_insert_with(|| Encrypter::generate_key(cipher));
        })
        .with_providers(|providers| {
            providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
            providers.add(CacheServiceProvider);
        })
        .create();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("the runtime");
    Running {
        _base: base,
        runtime,
        app,
    }
});

static INPUTS: AtomicU64 = AtomicU64::new(0);

/// The key of one input: a value the directive accepts, or one of a kind it refuses.
fn key(kind: Kind, payload: &[u8], serial: u64) -> Result<Json, Json> {
    match kind {
        Kind::Text => Ok(json!(format!("{serial}\u{0}{}", text(payload)))),
        Kind::Int => Ok(json!(
            i64::try_from(serial * 2).unwrap_or(i64::MAX)
                + i64::from(payload.first().copied().unwrap_or(0) % 2)
        )),
        refused => Err(value(refused, payload)),
    }
}

/// The TTL of one input; `Kind::Foreign` carries none, because an entry is written instead.
fn ttl(kind: Kind, payload: &[u8]) -> Json {
    if kind == Kind::Foreign {
        Json::Null
    } else {
        value(kind, payload)
    }
}

/// The payload as a value of the kind: a string, a number from its first eight bytes, or a container.
fn value(kind: Kind, payload: &[u8]) -> Json {
    match kind {
        Kind::Text => json!(text(payload)),
        Kind::Int | Kind::Float | Kind::Bool => {
            let mut bytes = [0; 8];
            let length = payload.len().min(bytes.len());
            bytes[..length].copy_from_slice(&payload[..length]);
            let number = i64::from_le_bytes(bytes);
            match kind {
                Kind::Int => json!(text(payload).parse::<i64>().unwrap_or(number)),
                Kind::Float => {
                    let fraction = f64::from(u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes")));
                    json!(f64::from(number as i32) + fraction / 1000.0)
                }
                _ => json!(bytes[0] % 2 == 0),
            }
        }
        Kind::Null => Json::Null,
        Kind::Array => json!([text(payload), 1]),
        Kind::Object => json!({ "key": text(payload) }),
        Kind::Foreign => Json::Null,
    }
}

fn text(payload: &[u8]) -> String {
    String::from_utf8_lossy(payload).into_owned()
}

/// The kind a byte selects: by its letter (`s` string, `i` integer, `f` float, `b` boolean, `n` null,
/// `a` array, `o` object, `x` foreign entry) so that seeds read, else by its value.
fn kind(byte: u8, kinds: &[Kind]) -> Kind {
    let named = match byte {
        b's' => Some(Kind::Text),
        b'i' => Some(Kind::Int),
        b'f' => Some(Kind::Float),
        b'b' => Some(Kind::Bool),
        b'n' => Some(Kind::Null),
        b'a' => Some(Kind::Array),
        b'o' => Some(Kind::Object),
        b'x' => Some(Kind::Foreign),
        _ => None,
    };
    named
        .filter(|kind| kinds.contains(kind))
        .unwrap_or_else(|| kinds[usize::from(byte) % kinds.len()])
}

/// Whether the directive stores a chunk for this TTL, as the README states the rule: seconds as a whole
/// or truncated number or a numeric string, within 100 years.
fn stores(ttl: &Json) -> bool {
    let within = |seconds: f64| {
        const I64: f64 = 9_223_372_036_854_775_808.0;
        seconds.is_finite() && seconds >= -I64 && seconds <= MAX_TTL as f64
    };
    match ttl {
        Json::Number(number) => match number.as_i64() {
            Some(seconds) => seconds <= MAX_TTL,
            None => number.as_f64().is_some_and(within),
        },
        Json::String(text) => numeric(text).is_some_and(within),
        _ => false,
    }
}

/// The seconds a PHP numeric string names: optional sign and surrounding whitespace, then digits with
/// an optional fraction and exponent.
fn numeric(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(|c: char| c.is_ascii() && c.is_whitespace());
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let whole = unsigned(trimmed);
    let (mantissa, exponent) = whole.split_once(['e', 'E']).unwrap_or((whole, "0"));
    let mantissa = match mantissa.split_once('.') {
        None => digits(mantissa),
        Some(("", fraction)) => digits(fraction),
        Some((whole, fraction)) => digits(whole) && (fraction.is_empty() || digits(fraction)),
    };
    if !mantissa || !digits(unsigned(exponent)) {
        return None;
    }
    if trimmed.contains(['.', 'e', 'E']) {
        trimmed.parse().ok()
    } else {
        match trimmed.parse::<i64>() {
            Ok(seconds) => Some(seconds as f64),
            Err(_) => trimmed.parse().ok(),
        }
    }
}

/// A numeric string without its sign.
fn unsigned(part: &str) -> &str {
    part.strip_prefix(['+', '-']).unwrap_or(part)
}

/// Renders the view once with this key and TTL, inside the application; `foreign` puts an entry that is
/// not a chunk under the key first.
fn render(key: &Json, ttl: &Json, foreign: bool) -> Result<String, String> {
    RUNNING.runtime.block_on(RUNNING.app.scope(async || {
        if foreign {
            let key = key.as_str().map_or_else(|| key.to_string(), str::to_owned);
            laravel::cache::put(&key, json!({ "not": "a chunk" }), Duration::from_secs(60))
                .await
                .map_err(|error| error.to_string())?;
        }
        view("fuzz", json!({ "k": key, "t": ttl }))
            .render()
            .map(|html| html.into_string())
            .map_err(|error| error.to_string())
    }))
}

fuzz_target!(|data: &[u8]| {
    let mut bytes = data.iter().copied();
    let key_kind = kind(bytes.next().unwrap_or(0), &KEY_KINDS);
    let ttl_kind = kind(bytes.next().unwrap_or(0), &TTL_KINDS);
    let payload: Vec<u8> = bytes.collect();
    let serial = INPUTS.fetch_add(1, Ordering::Relaxed);
    let ttl = ttl(ttl_kind, &payload);
    let foreign = ttl_kind == Kind::Foreign;

    let key = match key(key_kind, &payload, serial) {
        Ok(key) => key,
        Err(refused) => {
            // A key the directive refuses fails before the body renders, whatever the TTL.
            assert!(render(&refused, &ttl, foreign).is_err());
            return;
        }
    };
    // The body shows the key escaped: at most six bytes per byte of the key, twenty for an integer's.
    let width = key.as_str().map_or(20, str::len);
    let shape = |html: &str| html.starts_with('[') && html.ends_with("]\n") && html.len() <= 3 + 6 * width;

    // A miss that stores the chunk is answered the same way on the hit that follows.
    let first = render(&key, &ttl, foreign);
    assert_eq!(first, render(&key, &ttl, foreign));

    if foreign {
        // An entry that is not a chunk is refused and named.
        let error = first.expect_err("a foreign entry is not a chunk");
        assert!(error.contains("is not a cached chunk"), "{error}");
    } else if stores(&ttl) {
        // The body, escaped, and nothing else.
        let html = first.unwrap_or_else(|error| panic!("a key and TTL the README accepts: {error}"));
        assert!(shape(&html), "{html:?}");
    } else {
        // Nothing was stored under the key: the next render with a valid TTL renders the body.
        assert!(first.is_err(), "{first:?}");
        let healed = render(&key, &json!(60), false).expect("the key holds no chunk");
        assert!(shape(&healed), "{healed:?}");
    }
});
