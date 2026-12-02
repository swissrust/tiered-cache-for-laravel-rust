use std::sync::Arc;
use std::time::Duration;

use laravel::cache::{Repository, Store};

use crate::config::TieredCacheConfig;
use crate::local::Local;

/// The `tiered` cache driver: the process's memory in front of a store all instances share.
///
/// Every value lives in the shared store, and a read keeps a copy in memory. A write goes to the
/// shared store first, then tells the other instances to drop their copy.
///
/// Atomic locks and rate limiting need one answer for all instances, so take them from the shared
/// store, such as `cache::store("redis")?.lock(..)`.
pub struct TieredStore {
    name: String,
    local: Arc<Local>,
    shared: String,
    local_lifetime: Duration,
    #[cfg(feature = "redis")]
    broadcast: Option<crate::sync::Channel>,
}

impl TieredStore {
    pub(crate) fn new(
        name: &str,
        local: Arc<Local>,
        config: &TieredCacheConfig,
    ) -> laravel::Result<Self> {
        if config.shared == name {
            return Err(laravel::Error::msg(format!(
                "the cache store `{name}` can't be its own shared store: set TIERED_CACHE_SHARED to the store all instances share, such as `redis`"
            )));
        }

        Ok(Self {
            name: name.to_owned(),
            local,
            shared: config.shared.clone(),
            local_lifetime: Duration::from_secs(config.local_seconds),
            #[cfg(feature = "redis")]
            broadcast: config
                .broadcast
                .then(|| crate::sync::Channel::new(config.redis_connection.clone())),
        })
    }

    // Looked up on each operation rather than kept, because a store's factory can't resolve the
    // cache that is creating it.
    fn shared(&self) -> laravel::Result<Repository> {
        laravel::cache::store(&self.shared)
    }

    /// Drops this instance's copy, and tells the others to drop theirs.
    async fn changed(&self, key: &str) {
        self.local.forget(&self.name, key);

        #[cfg(feature = "redis")]
        if let Some(channel) = &self.broadcast {
            channel
                .announce(&self.local.origin, &self.name, Some(key))
                .await;
        }
    }
}

impl Store for TieredStore {
    async fn get(&self, key: &str) -> laravel::Result<Option<String>> {
        if let Some(value) = self.local.get(&self.name, key) {
            return Ok(Some(value));
        }

        let value = self.shared()?.get::<String>(key).await?;
        self.local.count_shared(value.is_some());

        if let Some(value) = &value {
            self.local
                .put(&self.name, key, value.clone(), self.local_lifetime);
        }

        Ok(value)
    }

    async fn put(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<()> {
        self.shared()?.put(key, &value, ttl).await?;
        self.changed(key).await;
        self.local
            .put(&self.name, key, value, ttl.min(self.local_lifetime));

        Ok(())
    }

    async fn add(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<bool> {
        let added = self.shared()?.add(key, &value, ttl).await?;

        if added {
            self.local
                .put(&self.name, key, value, ttl.min(self.local_lifetime));
        }

        Ok(added)
    }

    async fn increment(&self, key: &str, by: i64) -> laravel::Result<Option<i64>> {
        let value = self.shared()?.increment(key, by).await?;
        self.changed(key).await;

        Ok(value)
    }

    async fn forget(&self, key: &str) -> laravel::Result<bool> {
        let existed = self.shared()?.forget(key).await?;
        self.changed(key).await;

        Ok(existed)
    }

    async fn flush(&self) -> laravel::Result<()> {
        self.shared()?.flush().await?;
        self.local.flush(&self.name);

        #[cfg(feature = "redis")]
        if let Some(channel) = &self.broadcast {
            channel.announce(&self.local.origin, &self.name, None).await;
        }

        Ok(())
    }

    async fn increment_or_add(&self, key: &str, by: i64, ttl: Duration) -> laravel::Result<i64> {
        let value = self.shared()?.increment_or_add(key, by, ttl).await?;
        self.changed(key).await;

        Ok(value)
    }

    async fn touch(&self, key: &str, ttl: Duration) -> laravel::Result<bool> {
        let touched = self.shared()?.touch(key, ttl).await?;
        self.local.forget(&self.name, key);

        Ok(touched)
    }
}
