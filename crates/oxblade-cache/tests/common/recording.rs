// Test code may unwrap.
#![allow(dead_code, missing_docs, clippy::unwrap_used, clippy::expect_used)]

//! The framework's cache `Store` trait over memory, recording every operation the backend receives.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use laravel::cache::Store;
use serde_json::{Value, json};

/// A cached value and when it expires.
type Entries = HashMap<String, (String, Option<Instant>)>;

/// How a store waits before it answers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pace {
    /// Not at all.
    #[default]
    AtOnce,
    /// One yield, as a store whose answer needs another poll.
    Yield,
    /// The runtime's timer, as the framework's I/O drivers need it.
    Timer,
}

/// An in-memory store that logs `get`, `put` and `forget` with the TTL the repository resolved.
///
/// Clones share the values and the log.
#[derive(Clone, Debug, Default)]
pub struct RecordingStore {
    entries: Arc<Mutex<Entries>>,
    log: Arc<Mutex<Vec<Value>>>,
    failing: bool,
    fail_put: bool,
    pace: Pace,
    gate: Option<tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<()>>>,
}

impl RecordingStore {
    /// A store that logs and keeps values.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store whose every operation fails with `backend down`.
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    pub fn failing_put() -> Self {
        Self {
            fail_put: true,
            ..Self::default()
        }
    }

    /// A store that answers after one yield, as a store that waits for I/O does.
    pub fn yielding() -> Self {
        Self {
            pace: Pace::Yield,
            ..Self::default()
        }
    }

    /// A store that needs the runtime's timer before each answer, as the framework's I/O drivers do.
    pub fn timed() -> Self {
        Self {
            pace: Pace::Timer,
            ..Self::default()
        }
    }

    /// A store that waits for a task on the caller's runtime to acknowledge each operation.
    pub fn gated(gate: tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<()>>) -> Self {
        Self {
            gate: Some(gate),
            ..Self::default()
        }
    }

    /// The operations since the last read, in the fixtures' shape: `{ fn, key, seconds? }`.
    pub fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    /// Waits before answering, as this store's pace says.
    async fn wait(&self) {
        if let Some(gate) = &self.gate {
            let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
            gate.send(reply_tx).unwrap();
            reply_rx.await.unwrap();
        }
        match self.pace {
            Pace::AtOnce => {}
            Pace::Yield => tokio::task::yield_now().await,
            Pace::Timer => tokio::time::sleep(Duration::ZERO).await,
        }
    }

    fn check(&self) -> laravel::Result<()> {
        if self.failing {
            return Err(std::io::Error::other("backend down").into());
        }
        Ok(())
    }
}

impl Store for RecordingStore {
    async fn get(&self, key: &str) -> laravel::Result<Option<String>> {
        self.wait().await;
        self.check()?;
        self.log.lock().unwrap().push(json!({"fn": "get", "key": key}));
        let found = self
            .entries
            .lock()
            .unwrap()
            .get(key)
            .filter(|(_, until)| until.is_none_or(|until| until > Instant::now()))
            .map(|(value, _)| value.clone());
        Ok(found)
    }

    async fn put(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<()> {
        self.wait().await;
        self.check()?;
        self.log
            .lock()
            .unwrap()
            .push(json!({"fn": "put", "key": key, "seconds": ttl.as_secs()}));
        if self.fail_put {
            return Err(std::io::Error::other("write failed").into());
        }
        self.entries
            .lock()
            .unwrap()
            .insert(key.to_owned(), (value, Some(Instant::now() + ttl)));
        Ok(())
    }

    async fn add(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<bool> {
        if self.get(key).await?.is_some() {
            return Ok(false);
        }
        self.put(key, value, ttl).await?;
        Ok(true)
    }

    async fn increment(&self, key: &str, by: i64) -> laravel::Result<Option<i64>> {
        self.check()?;
        let mut entries = self.entries.lock().unwrap();
        let Some((value, _)) = entries.get_mut(key) else {
            return Ok(None);
        };
        let count: i64 = value.parse().unwrap_or(0) + by;
        *value = count.to_string();
        Ok(Some(count))
    }

    async fn forget(&self, key: &str) -> laravel::Result<bool> {
        self.wait().await;
        self.check()?;
        self.log.lock().unwrap().push(json!({"fn": "forget", "key": key}));
        Ok(self.entries.lock().unwrap().remove(key).is_some())
    }

    async fn flush(&self) -> laravel::Result<()> {
        self.check()?;
        self.entries.lock().unwrap().clear();
        Ok(())
    }
}
