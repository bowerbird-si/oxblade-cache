#![allow(dead_code)]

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
        Config, Env,
        cache::{DatabaseStore, StoreConfig},
        database::ConnectionConfig,
    },
    db::{self, DatabaseManager},
    time::Timestamp,
    view::view,
};
use oxblade::value::Value;
use oxblade_laravel::{BladeEngine, BladeServiceProvider};
use oxblade_cache::laravel::CacheServiceProvider;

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
    app.scope(async || view(name, data).render().map(|html| html.into_string()))
        .await
}

type Configure = Box<dyn FnOnce(&mut Config)>;
type Engine = Box<dyn Fn() -> BladeEngine + Send + Sync>;

/// Builds the application.
pub struct Setup {
    root: tempfile::TempDir,
    store: Store,
    env: Vec<(&'static str, &'static str)>,
    configure: Option<Configure>,
    engine: Option<Engine>,
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}

impl Setup {
    /// An application with the `memory` store and a route `/page` that renders the view `page`.
    pub fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            store: Store::Memory,
            env: Vec::new(),
            configure: None,
            engine: None,
        }
    }

    /// Uses another cache store as the application's default store.
    pub fn store(mut self, store: Store) -> Self {
        self.store = store;
        self
    }

    /// Sets an environment variable of the application.
    pub fn env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
        self
    }

    /// Changes the application's configuration.
    pub fn config(mut self, apply: impl FnOnce(&mut Config) + 'static) -> Self {
        self.configure = Some(Box::new(apply));
        self
    }

    /// Registers a `tick()` helper that counts its calls in `counter`, so a test can see whether a
    /// cached body ran.
    pub fn ticks(self, counter: Arc<AtomicUsize>) -> Self {
        self.engine(move || {
            let counter = Arc::clone(&counter);
            BladeEngine::new().helper(
                "tick",
                Arc::new(move |_| {
                    let count = 1 + counter.fetch_add(1, Ordering::SeqCst);
                    Ok(Value::Int(i64::try_from(count).unwrap_or(i64::MAX)))
                }),
            )
        })
    }

    /// Builds the Blade engine with `make` instead of `BladeEngine::new`.
    pub fn engine(mut self, make: impl Fn() -> BladeEngine + Send + Sync + 'static) -> Self {
        self.engine = Some(Box::new(make));
        self
    }

    /// Writes a Blade view under `resources/views`.
    pub fn view(self, name: &str, source: &str) -> Self {
        self.file(
            Path::new("resources/views").join(format!("{name}.blade.html")),
            source,
        );
        self
    }

    /// Writes a file under the application's base path.
    pub fn file(&self, path: impl AsRef<Path>, contents: &str) {
        let path = self.root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    /// The application's base path.
    pub fn root(&self) -> &Path {
        self.root.path()
    }

    /// Creates and boots the application, with its clock frozen at [`BASE`]. Keep the directory alive
    /// while the application renders views.
    pub async fn build(self) -> (tempfile::TempDir, Application) {
        let (root, app) = self.build_unfrozen().await;
        app.travel_to(BASE);
        (root, app)
    }

    /// Creates and boots the application without touching its clock.
    pub async fn build_unfrozen(self) -> (tempfile::TempDir, Application) {
        let Self {
            root,
            store,
            env,
            configure,
            engine,
        } = self;
        let sqlite: PathBuf = root.path().join("cache.sqlite");
        let mut builder = Application::configure().for_testing(root.path());
        if !env.is_empty() {
            builder = builder.replace_env(Env::from_iter(env));
        }
        let app = builder
            .with_config(move |config, _| {
                match store {
                    Store::Memory => {}
                    Store::Discard => {
                        config.cache.add_store("under-test", StoreConfig::Discard);
                        config.cache.default = "under-test".into();
                    }
                    Store::Database => {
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
            .with_providers(|providers| {
                let engine = engine.unwrap_or_else(|| Box::new(BladeEngine::new));
                providers.add(BladeServiceProvider::new(move |_| engine()));
                providers.add(CacheServiceProvider);
            })
            .with_routing(|routing, _| {
                routing.routes(|routes| {
                    routes.get("/page", || async { view("page", serde_json::json!({"name": "Ada"})) });
                });
            })
            .create();
        if store == Store::Database {
            create_cache_table(&app).await.unwrap();
        }
        app.boot().await.unwrap();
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
