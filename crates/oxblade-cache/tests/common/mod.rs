// Test helpers may unwrap.
#![allow(dead_code, missing_docs, clippy::unwrap_used, clippy::expect_used)]

//! An application under test: oxblade, the `@cache` provider, one cache store and a view directory.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use laravel::{
    Application,
    config::{
        Config,
        cache::{DatabaseStore, StoreConfig},
        database::ConnectionConfig,
    },
    db::{self, DatabaseManager},
    foundation::Providers,
    time::Timestamp,
};
use oxblade::value::Value;
use oxblade_cache::laravel::{BladeCacheDirectiveConfig, CacheServiceProvider};
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

mod recording;

pub use recording::RecordingStore;

/// The error of a test: any failure's message.
#[derive(Debug)]
pub struct Failed(String);

impl std::fmt::Display for Failed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}

impl std::error::Error for Failed {}

impl From<laravel::Error> for Failed {
    fn from(error: laravel::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<oxblade::error::Error> for Failed {
    fn from(error: oxblade::error::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<std::io::Error> for Failed {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

/// The result of a test.
pub type Result<T, E = Failed> = std::result::Result<T, E>;

/// Writes a Blade view under a base path's `resources/views`.
pub fn write_view(root: &Path, name: &str, source: &str) {
    let path = root.join("resources/views").join(format!("{name}.blade.html"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
}

/// The cache store an application under test uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// Laravel for Rust's `memory` store, the counterpart of PHP's `array`.
    Memory,
    /// Laravel for Rust's `discard` store: every read misses.
    Discard,
    /// Laravel for Rust's `database` store over a SQLite file, the counterpart of PHP's `database`.
    Database,
}

/// The moment the fixtures freeze the clock at: `2026-12-04 10:00:00 UTC`, as oxblade's oracle does.
pub const BASE: Timestamp = Timestamp::constant(1796378400, 0);

/// Renders one view of an application to a string, inside the application's context.
pub async fn render(app: &Application, name: &str, data: serde_json::Value) -> laravel::Result<String> {
    app.scope(async || {
        laravel::view::view(name, data)
            .render()
            .map(|html| html.into_string())
    })
    .await
}

type Configure = Box<dyn FnOnce(&mut Config)>;
type Engine = Box<dyn Fn() -> BladeEngine + Send + Sync>;
type ExtraProviders = Box<dyn FnOnce(&mut Providers)>;

/// Builds the application.
pub struct Setup {
    root: Arc<tempfile::TempDir>,
    store: Store,
    recording: Option<RecordingStore>,
    env: Vec<(String, String)>,
    configure: Option<Configure>,
    engine: Option<Engine>,
    extra: Option<ExtraProviders>,
    page_route: bool,
    ticks: Arc<AtomicUsize>,
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}

impl Setup {
    /// An application with the `memory` store.
    pub fn new() -> Self {
        Self::with_root(Arc::new(tempfile::tempdir().unwrap()))
    }

    /// The same, with a base path that outlives the builder, so several applications can share it.
    pub fn with_root(root: Arc<tempfile::TempDir>) -> Self {
        Self {
            root,
            store: Store::Memory,
            recording: None,
            env: Vec::new(),
            configure: None,
            engine: None,
            extra: None,
            page_route: false,
            ticks: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Uses another cache store as the application's default store.
    pub fn store(mut self, store: Store) -> Self {
        self.store = store;
        self
    }

    /// Uses the recording store, registered as the `recording` driver, as the application's default store.
    pub fn recording(mut self, store: RecordingStore) -> Self {
        self.recording = Some(store);
        self
    }

    /// Sets an environment variable of the application.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Changes the application's configuration.
    pub fn config(mut self, apply: impl FnOnce(&mut Config) + 'static) -> Self {
        self.configure = Some(Box::new(apply));
        self
    }

    /// Sets the directive's configuration section.
    pub fn directive(self, enabled: bool, ttl_seconds: u64) -> Self {
        self.config(move |config| {
            let section = config.section_mut::<BladeCacheDirectiveConfig>();
            section.enabled = enabled;
            section.ttl = std::time::Duration::from_secs(ttl_seconds);
        })
    }

    /// Builds the Blade engine with `make` instead of `BladeEngine::new`.
    pub fn engine(mut self, make: impl Fn() -> BladeEngine + Send + Sync + 'static) -> Self {
        self.engine = Some(Box::new(make));
        self
    }

    /// Adds service providers before oxblade's and the `@cache` provider.
    pub fn providers(mut self, add: impl FnOnce(&mut Providers) + 'static) -> Self {
        self.extra = Some(Box::new(add));
        self
    }

    /// Adds a route `/page` that renders the view `page` with `name` set to `Ada`.
    pub fn page_route(mut self) -> Self {
        self.page_route = true;
        self
    }

    /// The counter behind the `tick()` helper.
    pub fn ticks(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.ticks)
    }

    /// Uses `counter` for the `tick()` helper, so applications built from different setups share it.
    pub fn with_ticks(mut self, counter: Arc<AtomicUsize>) -> Self {
        self.ticks = counter;
        self
    }

    /// Writes a Blade view under `resources/views`.
    pub fn view(self, name: &str, source: &str) -> Self {
        write_view(self.root(), name, source);
        self
    }

    /// The application's base path.
    pub fn root(&self) -> &Path {
        self.root.path()
    }

    /// Creates and boots the application, with its clock frozen at [`BASE`]. Keep the directory alive
    /// while the application renders views.
    pub async fn build(self) -> (Arc<tempfile::TempDir>, Application) {
        let (root, app) = self.create().await;
        app.boot().await.unwrap();
        app.travel_to(BASE);
        (root, app)
    }

    /// Creates the application without booting it.
    pub async fn create(self) -> (Arc<tempfile::TempDir>, Application) {
        let Self {
            root,
            store,
            recording,
            env,
            configure,
            engine,
            extra,
            page_route,
            ticks,
        } = self;
        let sqlite: PathBuf = root.path().join("cache.sqlite");
        let mut builder = Application::configure().for_testing(root.path());
        if !env.is_empty() {
            builder = builder.with_envs(env);
        }
        let recorded = recording.is_some();
        let app = builder
            .with_config(move |config, _| {
                match (recorded, store) {
                    (true, _) => {
                        config
                            .cache
                            .add_store("under-test", StoreConfig::custom("recording"));
                        config.cache.default = "under-test".into();
                    }
                    (false, Store::Memory) => {}
                    (false, Store::Discard) => {
                        config.cache.add_store("under-test", StoreConfig::Discard);
                        config.cache.default = "under-test".into();
                    }
                    (false, Store::Database) => {
                        config.database.default = "cache".into();
                        config.database.add_connection(
                            "cache",
                            ConnectionConfig::new(format!("sqlite://{}?mode=rwc", sqlite.display())),
                        );
                        config.cache.add_store(
                            "database",
                            DatabaseStore::new()
                                .table("laravel_cache")
                                .lock_table("laravel_cache_locks"),
                        );
                        config.cache.default = "database".into();
                    }
                }
                if let Some(apply) = configure {
                    apply(config);
                }
            })
            .with_services(|services| {
                if let Some(recording) = recording {
                    services.cache().extend("recording", move |_, _| {
                        let recording = recording.clone();
                        async move { Ok(recording) }
                    });
                }
            })
            .with_providers(|providers| {
                if let Some(add) = extra {
                    add(providers);
                }
                let ticks = Arc::clone(&ticks);
                let engine = engine.unwrap_or_else(|| {
                    Box::new(move || {
                        let ticks = Arc::clone(&ticks);
                        BladeEngine::new()
                            .helper(
                                "tick",
                                Arc::new(move |_| {
                                    let count = 1 + ticks.fetch_add(1, Ordering::SeqCst);
                                    Ok(Value::Int(i64::try_from(count).unwrap_or(i64::MAX)))
                                }),
                            )
                            .helper(
                                "fail_render",
                                Arc::new(|_| {
                                    Err(oxblade::error::Error::new(
                                        oxblade::error::ErrorKind::Render,
                                        "boom",
                                        None,
                                    ))
                                }),
                            )
                    })
                });
                providers.add(BladeServiceProvider::new(move |_| engine()));
                providers.add(CacheServiceProvider);
            })
            .with_routing(move |routing, _| {
                if page_route {
                    routing.routes(|routes| {
                        routes.get("/page", || async {
                            laravel::view::view("page", serde_json::json!({"name": "Ada"}))
                        });
                    });
                }
            })
            .create();
        if store == Store::Database && !recorded {
            create_cache_table(&app).await.unwrap();
        }
        (root, app)
    }
}

/// Creates the table the `database` store reads and writes.
async fn create_cache_table(app: &Application) -> laravel::Result<()> {
    app.resolve::<DatabaseManager>()
        .await
        .default_connection()?
        .query(db::sqlx::AssertSqlSafe(
            "CREATE TABLE IF NOT EXISTS laravel_cache (\
             \"key\" VARCHAR(255) NOT NULL PRIMARY KEY, \"value\" TEXT NOT NULL, \
             expiration TIMESTAMP(6) NOT NULL)",
        ))
        .statement()
        .await?;
    Ok(())
}
