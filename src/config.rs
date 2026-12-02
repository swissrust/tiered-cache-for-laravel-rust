use laravel::config::Section;

/// The store's configuration, read from the `TIERED_CACHE_*` environment variables.
#[derive(Debug, Clone, Section)]
pub struct TieredCacheConfig {
    /// The store all instances share, which holds every value: `redis`, `database`, or a store of
    /// your own.
    #[env("TIERED_CACHE_SHARED", default = "redis")]
    pub shared: String,
    /// The longest an instance keeps its copy of a value, in seconds. It bounds how stale a read
    /// can be when an instance misses the news of a change.
    #[env("TIERED_CACHE_LOCAL_SECONDS", default = 60)]
    pub local_seconds: u64,
    /// How many values an instance keeps in memory. Past it, the ones not read lately go first.
    #[env("TIERED_CACHE_MAX_ENTRIES", default = 10000)]
    pub max_entries: usize,
    /// Whether an instance tells the others over Redis Pub/Sub when it changes a key.
    #[env("TIERED_CACHE_BROADCAST", default = true)]
    pub broadcast: bool,
    /// The Redis connection the instances talk over. The `default` connection when unset.
    #[env("TIERED_CACHE_REDIS_CONNECTION")]
    pub redis_connection: Option<String>,
}
