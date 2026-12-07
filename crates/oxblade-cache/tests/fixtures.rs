// Test code may unwrap.
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

//! Replays the PHP fixtures: every case's Rust template through a Laravel for Rust application.
//!
//! The fixtures in `conformance/fixtures/` are what the pinned PHP package produced for each step of each
//! case in `conformance/cases/`. A step is compared as the case's `port` field says: like PHP (`same`),
//! a failure (`error`), or a given output. A failure names the case.

mod common;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use common::{BASE, RecordingStore, Result, Setup, Store, render, write_view};
use laravel::Application;
use serde_json::{Map, Value, json};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(repo_root().join(path)).unwrap()).unwrap()
}

/// A case with the fixture's step results, in order.
struct Case {
    case: Value,
    results: Vec<Value>,
}

impl Case {
    fn id(&self) -> &str {
        self.case["id"].as_str().unwrap()
    }

    fn steps(&self) -> Vec<Value> {
        self.case["steps"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![json!({"at": 0})])
    }

    /// The directive's configuration of a step: the step's, else the case's, else PHP's defaults.
    fn directive_config(&self, step: &Value) -> (bool, u64) {
        let enabled = step["config"]["enabled"]
            .as_bool()
            .or_else(|| self.case["config"]["enabled"].as_bool())
            .unwrap_or(true);
        let ttl = step["config"]["ttl"]
            .as_u64()
            .or_else(|| self.case["config"]["ttl"].as_u64())
            .unwrap_or(3600);
        (enabled, ttl)
    }

    fn data(&self, step: &Value) -> Value {
        let mut data: Map<String, Value> = self.case["data"].as_object().cloned().unwrap_or_default();
        data.extend(step["data"].as_object().cloned().unwrap_or_default());
        Value::Object(data)
    }

    async fn seed(&self, app: &Application) -> Result<()> {
        let seed = self.case["seed"].as_object().cloned().unwrap_or_default();
        let seconds = self.case["seed_seconds"].as_u64().unwrap_or(3600);
        app.scope(async || {
            for (key, value) in seed {
                laravel::cache::put(&key, value, Duration::from_secs(seconds)).await?;
            }
            Ok::<_, laravel::Error>(())
        })
        .await?;
        Ok(())
    }

    fn write_views(&self, root: &Path) {
        write_view(root, "view", source(&self.case).unwrap());
        for (name, view) in self.case["rust_views"].as_object().into_iter().flatten() {
            write_view(root, name, view.as_str().unwrap());
        }
    }
}

fn load(group: &'static str) -> Vec<Case> {
    let cases = read(&format!("conformance/cases/{group}.json"))["cases"]
        .as_array()
        .unwrap()
        .clone();
    let results: HashMap<String, Vec<Value>> = read(&format!("conformance/fixtures/{group}.json"))["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["id"].as_str().unwrap().to_owned(),
                entry["steps"].as_array().unwrap().clone(),
            )
        })
        .collect();
    cases
        .into_iter()
        .map(|case| {
            let results = results[case["id"].as_str().unwrap()].clone();
            Case { case, results }
        })
        .collect()
}

/// What the port does at a step.
#[derive(Clone, PartialEq)]
enum Expect {
    /// The same output as PHP, or the same failure.
    Same,
    /// A failure.
    Error,
    /// This output.
    Out(String),
}

fn expect(port: Option<&Value>, index: usize) -> Expect {
    match port {
        None => Expect::Same,
        Some(Value::String(text)) => {
            assert_eq!(text, "error", "unknown port expectation {text}");
            Expect::Error
        }
        Some(Value::Array(steps)) => match &steps[index] {
            Value::String(text) if text == "same" => Expect::Same,
            Value::String(text) if text == "error" => Expect::Error,
            Value::Object(step) => Expect::Out(step["out"].as_str().unwrap().to_owned()),
            other => panic!("unknown port expectation {other}"),
        },
        Some(other) => panic!("unknown port expectation {other}"),
    }
}

/// Compares one step with its fixture and returns what differs, if anything.
fn compare(
    case: &str,
    expected: &Expect,
    php: &Value,
    result: laravel::Result<String>,
    ticks: Option<(&AtomicUsize, u64)>,
) -> Option<String> {
    let php_error = php.get("error").is_some();
    let php_out = php["out"].as_str().unwrap_or("");
    let difference = match (expected, result) {
        (Expect::Same, Ok(html)) if php_error => Some(format!("PHP fails, the port rendered {html:?}")),
        (Expect::Same, Ok(html)) if html != php_out => Some(format!(
            "output differs\n    PHP:  {php_out:?}\n    port: {html:?}"
        )),
        (Expect::Same, Ok(_)) => None,
        (Expect::Same, Err(_)) if php_error => None,
        (Expect::Same, Err(error)) => Some(format!("PHP renders, the port failed: {error}")),
        (Expect::Error, Ok(html)) => Some(format!("the port rendered {html:?}")),
        (Expect::Error, Err(_)) => None,
        (Expect::Out(want), Ok(html)) if html != *want => {
            Some(format!("output differs\n    want: {want:?}\n    port: {html:?}"))
        }
        (Expect::Out(_), Ok(_)) => None,
        (Expect::Out(want), Err(error)) => {
            Some(format!("the port failed where {want:?} was expected: {error}"))
        }
    };
    difference
        .or_else(|| {
            let (ticks, php_ticks) = ticks?;
            (ticks.load(Ordering::SeqCst) as u64 != php_ticks).then(|| {
                format!(
                    "tick() ran {} times, PHP {php_ticks}",
                    ticks.load(Ordering::SeqCst)
                )
            })
        })
        .map(|what| format!("{case}: {what}"))
}

/// The ticks to check for a step: when the template calls `tick()` and the step is like PHP.
fn ticks_to_check<'a>(
    source: &str,
    expected: &Expect,
    ticks: &'a Arc<AtomicUsize>,
    php: &Value,
) -> Option<(&'a AtomicUsize, u64)> {
    (source.contains("tick()") && *expected == Expect::Same)
        .then(|| (ticks.as_ref(), php["ticks"].as_u64().unwrap_or(0)))
}

/// The store of a case, or `None` when PHP's store has no Laravel for Rust counterpart.
fn store(case: &Value) -> Option<Store> {
    match case["store"].as_str().unwrap_or("array") {
        "array" => Some(Store::Memory),
        "database" => Some(Store::Database),
        _ => None,
    }
}

fn source(case: &Value) -> Option<&str> {
    case.get("rust").and_then(Value::as_str)
}

fn port_is_php_only(case: &Value) -> bool {
    case.get("port").and_then(Value::as_str) == Some("php-only")
}

fn at(step: &Value) -> laravel::time::Timestamp {
    laravel::time::Timestamp::constant(BASE.as_second() + step["at"].as_i64().unwrap_or(0), 0)
}

/// Replays `render` and `directives` on the framework's stores that match PHP's.
async fn replay(group: &'static str) -> Result<()> {
    let mut failures = Vec::new();
    for case in load(group) {
        if port_is_php_only(&case.case) {
            continue;
        }
        let name = format!("{group}#{}", case.id());
        let Some(store) = store(&case.case).filter(|_| source(&case.case).is_some()) else {
            failures.push(format!("{name}: no Rust template or store"));
            continue;
        };
        let root = Arc::new(tempfile::tempdir().unwrap());
        case.write_views(root.path());
        let ticks = Arc::new(AtomicUsize::new(0));
        let mut built: Option<((bool, u64), Application)> = None;
        for (index, step) in case.steps().iter().enumerate() {
            let config = case.directive_config(step);
            if built.as_ref().map(|(was, _)| *was) != Some(config) {
                let setup = Setup::with_root(Arc::clone(&root))
                    .store(store)
                    .directive(config.0, config.1)
                    .with_ticks(Arc::clone(&ticks));
                built = Some((config, setup.build().await.1));
                if index == 0 {
                    case.seed(&built.as_ref().unwrap().1).await?;
                }
            }
            let app = &built.as_ref().unwrap().1;
            app.travel_to(at(step));
            let result = render(app, "view", case.data(step)).await;
            let expected = expect(case.case.get("port"), index);
            let php = &case.results[index];
            let step_name = format!("{name} at {}", step["at"]);
            if let Some(failure) = compare(
                &step_name,
                &expected,
                php,
                result,
                ticks_to_check(source(&case.case).unwrap(), &expected, &ticks, php),
            ) {
                failures.push(failure);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

/// PHP reads twice for a hit (`has`, then `get`); the port reads once. One `get` stands for both.
fn php_operations(php: &Value) -> Vec<Value> {
    let mut single: Vec<Value> = Vec::new();
    for operation in php["store"].as_array().into_iter().flatten() {
        let repeated = single.last().is_some_and(|last| {
            last["fn"] == "get" && operation["fn"] == "get" && last["key"] == operation["key"]
        });
        if repeated {
            continue;
        }
        single.push(match operation["key"].as_i64() {
            Some(key) if operation["fn"] == "put" => json!({
                "fn": operation["fn"],
                "key": key.to_string(),
                "seconds": operation["seconds"],
            }),
            Some(key) => json!({"fn": operation["fn"], "key": key.to_string()}),
            None => operation.clone(),
        });
    }
    single
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn render_cases_match_php() -> Result<()> {
    replay("render").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn directive_spelling_matches_php() -> Result<()> {
    replay("directives").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cache_calls_match_php() -> Result<()> {
    let mut failures = Vec::new();
    for case in load("calls") {
        if port_is_php_only(&case.case) {
            continue;
        }
        let name = format!("calls#{}", case.id());
        let Some(source) = source(&case.case) else {
            failures.push(format!("{name}: no Rust template"));
            continue;
        };
        let recording = RecordingStore::new();
        let ticks = Arc::new(AtomicUsize::new(0));
        let (enabled, ttl) = case.directive_config(&case.steps()[0]);
        let (_root, app) = Setup::new()
            .recording(recording.clone())
            .directive(enabled, ttl)
            .with_ticks(Arc::clone(&ticks))
            .view("view", source)
            .build()
            .await;
        // Chunks live in the application's cache namespace: every key the store receives is prefixed.
        let prefix = app.config().cache.prefix.clone();
        case.seed(&app).await?;
        let _ = recording.take();
        for (index, step) in case.steps().iter().enumerate() {
            app.travel_to(at(step));
            let result = render(&app, "view", case.data(step)).await;
            let operations = recording
                .take()
                .into_iter()
                .map(|mut operation| {
                    let key = operation["key"].as_str().unwrap();
                    assert!(
                        !prefix.is_empty() && key.starts_with(&prefix),
                        "{name}: key {key:?} is not prefixed with {prefix:?}"
                    );
                    operation["key"] = Value::String(key[prefix.len()..].to_owned());
                    operation
                })
                .collect::<Vec<_>>();
            let expected = expect(case.case.get("port"), index);
            let php = &case.results[index];
            let step_name = format!("{name} at {}", step["at"]);
            if let Some(failure) = compare(
                &step_name,
                &expected,
                php,
                result,
                ticks_to_check(source, &expected, &ticks, php),
            ) {
                failures.push(failure);
            }
            match (expected, php.get("error").is_some()) {
                (Expect::Same, false) => {
                    let want = php_operations(php);
                    if operations != want {
                        failures.push(format!(
                            "{step_name}: cache operations differ\n    PHP:  {want:?}\n    port: {operations:?}"
                        ));
                    }
                }
                (Expect::Error, _) if operations.iter().any(|operation| operation["fn"] != "get") => {
                    failures.push(format!(
                        "{step_name}: a write reached the store before the failure: {operations:?}"
                    ));
                }
                _ => {}
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
