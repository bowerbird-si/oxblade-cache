//! The recipes of `docs/cookbook.md`, run here so CI checks them: every view and every call the
//! cookbook shows is rendered or made below, and each result is asserted.
//!
//! The application is built as in the quick start. A handler would return the views instead of
//! calling `render()`; the calls below stand in for requests.

use std::time::Duration;

use laravel::{
    Application,
    crypt::Encrypter,
    view::{Html, view},
};
use oxblade_cache::laravel::{CacheServiceProvider, render_blocking};
use oxblade_laravel::{BladeEngine, BladeServiceProvider};
use serde_json::json;

const PROFILE: &str = "@cache('profile_' + user.id.to_string(), 600)\n    <section class=\"profile\">\n        <h2>{{ user.name }}</h2>\n        <p>{{ user.bio }}</p>\n    </section>\n@endcache";

const NAVIGATION: &str = "@cache('navigation_' + nav_version, 300)\n    <nav>\n        @foreach (item in menu)\n            <a href=\"{{ item.url }}\">{{ item.label }}</a>\n        @endforeach\n    </nav>\n@endcache";

fn application(base: &std::path::Path) -> Application {
    Application::configure()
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
        .create()
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> laravel::Result<()> {
    let base = std::env::temp_dir().join(format!("oxblade-cache-cookbook-{}", std::process::id()));
    let views = base.join("resources/views");
    std::fs::create_dir_all(&views)?;
    std::fs::write(views.join("profile.blade.html"), PROFILE)?;
    std::fs::write(views.join("navigation.blade.html"), NAVIGATION)?;
    let app = application(&base);

    let shown = app
        .scope(async || {
            let mut shown = String::new();

            // Recipe 1: an entry per user.
            let ada = json!({ "user": { "id": 7, "name": "Ada", "bio": "Engineer" } });
            let grace = json!({ "user": { "id": 8, "name": "Grace", "bio": "Pioneer" } });
            let first = view("profile", ada.clone()).render()?;
            let again = view("profile", ada).render()?;
            assert_eq!(
                first.as_str(),
                "<section class=\"profile\">\n        <h2>Ada</h2>\n        <p>Engineer</p>\n    </section>\n"
            );
            assert_eq!(again.as_str(), first.as_str(), "the second render is a hit");
            assert!(view("profile", grace).render()?.as_str().contains("Grace"));
            shown.push_str(first.as_str());

            // Recipe 2: one entry for everyone, replaced by raising the version.
            let menu = |version: &str, label: &str| {
                json!({ "nav_version": version, "menu": [{ "url": "/docs", "label": label }] })
            };
            let docs = view("navigation", menu("3", "Docs")).render()?;
            assert_eq!(
                view("navigation", menu("3", "ignored on a hit")).render()?.as_str(),
                docs.as_str()
            );
            let guides = view("navigation", menu("4", "Guides")).render()?;
            assert!(guides.as_str().contains("Guides"));
            shown.push_str(&docs.into_string());

            // Recipe 3: the clock ends a TTL; a store that waits needs `render_blocking` off the main runtime.
            app.travel(Duration::from_secs(301));
            let after = view("navigation", menu("4", "Manual")).render()?;
            assert!(after.as_str().contains("Manual"));
            let hit = menu("4", "ignored on a hit");
            let blocking: Html = render_blocking(move || view("navigation", hit).render()).await?;
            assert_eq!(blocking.as_str(), after.as_str());
            shown.push_str(&after.into_string());

            Ok::<_, laravel::Error>(shown)
        })
        .await?;
    let _ = std::fs::remove_dir_all(&base);

    print!("{shown}");
    Ok(())
}
