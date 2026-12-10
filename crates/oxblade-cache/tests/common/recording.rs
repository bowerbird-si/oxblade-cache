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

/// An in-memory store that logs `get`, `put` and `forget` with the TTL the repository resolved.
///
/// Clones share the values and the log.
#[derive(Clone, Debug, Default)]
pub struct RecordingStore {
    entries: Arc<Mutex<Entries>>,
    log: Arc<Mutex<Vec<Value>>>,
    failing: bool,
    /// Yields once before each answer, as a store that waits for I/O does.
    yielding: bool,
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

    /// A store that answers after one yield, as a store that waits for I/O does.
    pub fn yielding() -> Self {
        Self {
            yielding: true,
            ..Self::default()
        }
    }

    /// The operations since the last read, in the fixtures' shape: `{ fn, key, seconds? }`.
    pub fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    /// Waits as a store that reads from I/O does.
    async fn wait(&self) {
        if self.yielding {
            tokio::task::yield_now().await;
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
