//! Quick start: the README shows this program, and CI builds and runs it.
//!
//! It registers `@cache` in a Laravel for Rust application and renders one view twice. The second
//! render is served from the cache, so it prints the first render's name again.

use laravel::{Application, crypt::Encrypter, view::view};
use oxblade_cache::laravel::CacheServiceProvider;
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> laravel::Result<()> {
    // A base path with one Blade view.
    let base = std::env::temp_dir().join(format!("oxblade-cache-quickstart-{}", std::process::id()));
    let views = base.join("resources/views");
    std::fs::create_dir_all(&views)?;
    std::fs::write(
        views.join("greeting.blade.html"),
        "@cache('greeting', 60)\nHello {{ name }}!\n@endcache\n",
    )?;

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
    let rendered = app
        .scope(async || {
            let mut rendered = String::new();
            for name in ["Ada", "Grace"] {
                let html = view("greeting", serde_json::json!({ "name": name })).render()?;
                rendered.push_str(html.as_str());
            }
            Ok::<_, laravel::Error>(rendered)
        })
        .await?;
    let _ = std::fs::remove_dir_all(&base);

    print!("{rendered}");
    assert_eq!(rendered, "Hello Ada!\nHello Ada!\n");
    Ok(())
}
