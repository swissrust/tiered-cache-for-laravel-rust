use laravel::config::cache::{Cache, StoreConfig};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::TieredCacheConfig;
use crate::local::Local;
use crate::store::TieredStore;

/// Registers the `tiered` cache driver and a store of the same name.
///
/// ```no_run
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(tiered_cache::TieredCacheServiceProvider);
/// });
/// ```
pub struct TieredCacheServiceProvider;

impl ServiceProvider for TieredCacheServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        config
            .section_mut::<Cache>()
            .add_store("tiered", StoreConfig::custom("tiered"));
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<TieredCacheConfig>().clone();
        crate::tools::register();
        mcp::skill(
            "tiered-cache",
            include_str!("../skills/tiered-cache/SKILL.md"),
        );

        app.instance(Local::new(config.max_entries));

        #[cfg(feature = "redis")]
        if config.broadcast {
            app.ticks()
                .every(std::time::Duration::from_secs(5), crate::sync::listen)
                .name(crate::sync::TICK)
                .immediately();
        }

        app.cache().extend("tiered", move |app, definition| {
            let config = config.clone();

            async move { TieredStore::new(definition.name(), app.resolve::<Local>().await?, &config) }
        });
    }
}
