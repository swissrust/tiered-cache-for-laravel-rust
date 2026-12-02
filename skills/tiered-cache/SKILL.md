---
name: tiered-cache
description: Sets up and reasons about the two-level cache of a Laravel for Rust application, the tiered-cache-for-laravel-rust package: values are kept in the process's memory in front of a shared store such as Redis. Use when making cache reads faster, configuring the `tiered` cache driver, or explaining a stale cache read.
---

# Tiered cache

A `tiered` cache store answers reads from the process's own memory and falls back to a shared store. The application keeps using `laravel::cache` as before; only the store's configuration changes.

- Reads that hit memory cost no network round trip. Writes and deletes go to the shared store and drop the local copy.
- Other instances learn of a change through the shared store's broadcast (Redis) and drop their copy. Until then, and for at most the local lifetime, they can read the old value. Read the README's "How stale a read can be" before using it for anything that must be current, such as permissions or balances.
- Don't put values there that every instance must see change at the same instant. Use the shared store directly for those: `cache::store("redis")`.
- `tiered_cache::stats().await?` tells how many reads memory answered. A low share means the keys change too often, or `max_entries` is too small.

## Checking

```rust
let stats = tiered_cache::stats().await?;
// stats.local_hits, stats.shared_hits, stats.misses, stats.invalidations, stats.entries
```

## Agents

With `mcp-for-laravel-rust` registered, agents get `tiered_cache_stats`.
