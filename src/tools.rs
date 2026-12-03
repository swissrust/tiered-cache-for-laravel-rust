//! What AI agents can do with the cache, through the application's MCP server.

use mcp::Tool;
use serde_json::json;

pub(crate) fn register() {
    mcp::register(
        Tool::new(
            "tiered_cache_stats",
            "How the tiered cache has worked in the process that answers, since it started: reads answered from \
             its memory, reads the shared store answered, misses, copies dropped because another instance changed \
             them, and how many values it holds.",
        )
        .requires("tiered-cache.read")
        .handle(|_| async move {
            let stats = crate::stats().await.map_err(|error| error.to_string())?;
            let reads = stats.local_hits + stats.shared_hits + stats.misses;
            let from_memory = match reads {
                0 => 0.0,
                reads => stats.local_hits as f64 * 100.0 / reads as f64,
            };

            Ok(json!({ "stats": stats, "reads": reads, "answered_from_memory_percent": (from_memory * 10.0).round() / 10.0 }))
        }),
    );
}
