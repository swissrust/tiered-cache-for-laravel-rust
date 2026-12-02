use std::sync::atomic::Ordering;

use laravel::config::Section;
use laravel::container::Inject;
use laravel::redis::{self, Connection};
use laravel::stream::StreamExt;
use serde::{Deserialize, Serialize};

use crate::config::TieredCacheConfig;
use crate::local::Local;

/// The name of the tick that keeps the instance listening, for tests that run it with `app.tick`.
pub(crate) const TICK: &str = "tiered-cache:listen";

const CHANNEL: &str = "tiered-cache";

/// What one instance tells the others: a key changed, or with no key, the store was flushed.
#[derive(Debug, Serialize, Deserialize)]
struct Changed {
    origin: String,
    store: String,
    key: Option<String>,
}

/// Where an instance tells the others what it changed.
pub(crate) struct Channel {
    connection: Option<String>,
}

impl Channel {
    pub(crate) fn new(connection: Option<String>) -> Self {
        Self { connection }
    }

    /// A lost message is not an error for the write that caused it: the value is stored, and the
    /// other instances' copies expire on their own.
    pub(crate) async fn announce(&self, origin: &str, store: &str, key: Option<&str>) {
        let changed = Changed {
            origin: origin.to_owned(),
            store: store.to_owned(),
            key: key.map(ToOwned::to_owned),
        };
        let sent = async {
            connection(self.connection.as_deref())?
                .publish(CHANNEL, &changed)
                .await
        }
        .await;

        if let Err(error) = sent {
            tracing::warn!(target: "tiered_cache", %error, store, "The other instances weren't told about a changed key");
        }
    }
}

/// Starts listening for what the other instances change, unless the instance already listens.
pub(crate) async fn listen(
    local: Inject<Local>,
    config: Section<TieredCacheConfig>,
) -> laravel::Result<()> {
    if !config.broadcast || local.listening.swap(true, Ordering::AcqRel) {
        return Ok(());
    }

    let mut changes = match connection(config.redis_connection.as_deref())?
        .subscribe(CHANNEL)
        .await
    {
        Ok(changes) => changes,
        Err(error) => {
            local.listening.store(false, Ordering::Release);
            return Err(error);
        }
    };

    // The instance heard nothing until now, so any copy it holds may be stale.
    local.flush_everything();

    laravel::task::spawn(async move {
        while let Some(message) = changes.next().await {
            match message.json::<Changed>() {
                Ok(changed) if changed.origin != local.origin => apply(&local, &changed),
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(target: "tiered_cache", %error, "An unreadable message arrived")
                }
            }
        }

        // The subscription ended, such as after Redis was gone too long. The next tick subscribes again.
        local.listening.store(false, Ordering::Release);
    });

    Ok(())
}

fn apply(local: &Local, changed: &Changed) {
    match &changed.key {
        Some(key) => {
            if local.forget(&changed.store, key) {
                local.count_invalidation();
            }
        }
        None => local.flush(&changed.store),
    }
}

fn connection(name: Option<&str>) -> laravel::Result<Connection> {
    match name {
        Some(name) => redis::connection(name),
        None => redis::default_connection(),
    }
}
