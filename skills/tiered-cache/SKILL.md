---
name: tiered-cache
description: Sets up and reasons about the two-level cache of a Laravel for Rust application, the tiered-cache-for-laravel-rust package (the `tiered_cache` crate). Values are kept in the process's memory in front of a shared store such as Redis, and instances tell each other over Redis Pub/Sub when a key changes. Use when the user asks to "make the cache faster", "stop hitting Redis on every request", "cache in memory", or "add a local or two-level cache"; when configuring `CACHE_STORE=tiered` or a `TIERED_CACHE_*` variable; when explaining a stale cache read or a value that differs between instances; or when the code mentions `cache::store("tiered")` or `tiered_cache::stats`.
---

# Tiered cache

The `tiered` cache store answers a read from the process's own memory when the process has seen the key, and from a shared store otherwise. Every value lives in the shared store; the memory holds copies. The application keeps calling `laravel::cache`.

Use it for values that are read often and change seldom: settings, exchange rates, navigation, feature configuration. Don't use it for:

| Need | Use instead |
| --- | --- |
| A value that must be current in every instance at once (a balance, a permission, stock) | The shared store: `cache::store("redis")?` |
| Locks and rate limiting | `cache::store("redis")?.lock(..)`. The tiered store doesn't support them |
| A hot counter | The shared store. Each increment on `tiered` goes there anyway, and tells every instance |
| A value that must not be lost | The database. This is a cache |

## Setting it up

`src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(tiered_cache::TieredCacheServiceProvider);
    })
```

`.env`, to make it the default store:

```ini
CACHE_STORE=tiered
TIERED_CACHE_SHARED=redis
```

Existing `cache::get`, `cache::put`, `cache::remember`, `cache::flexible`, and `cache::forget` calls then go through it unchanged.

To use it for chosen keys only, leave `CACHE_STORE` alone and name the store:

```rust
use laravel::cache;
use laravel::prelude::*;

let rates: Rates = cache::store("tiered")?
    .remember("exchange-rates", 1.hour(), async || Rates::fetch().await)
    .await?;
```

## How it behaves

- `get`: memory answers if it has a copy; otherwise the shared store answers and a copy is kept. A missing key is never copied, so it is asked for each time.
- `put`, `forget`, `increment`, `flush`: go to the shared store, drop the local copy, and tell the other instances to drop theirs.
- A copy lives at most `TIERED_CACHE_LOCAL_SECONDS`, whatever the value's own lifetime. That is the longest a read can be stale when an instance misses the news, such as while Redis restarts.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `TIERED_CACHE_SHARED` | `redis` | The store that holds every value: `redis`, `database`, or one of your own. Never `tiered` itself |
| `TIERED_CACHE_LOCAL_SECONDS` | `60` | The longest an instance keeps a copy |
| `TIERED_CACHE_MAX_ENTRIES` | `10000` | How many copies an instance keeps. Entries, not bytes |
| `TIERED_CACHE_BROADCAST` | `true` | Whether instances tell each other about changes over Redis Pub/Sub |
| `TIERED_CACHE_REDIS_CONNECTION` | the default connection | The Redis connection the instances talk over |

## Mistakes to avoid

| Mistake | Instead |
| --- | --- |
| `TIERED_CACHE_SHARED=tiered` | Every read fails: the store can't be its own shared store. Name `redis` or `database` |
| Writing through `tiered` and reading the same key through `cache::store("redis")` | Keys are prefixed once by each store, so the key isn't found. Read and write a key through one store |
| Changing a value in Redis directly, with `redis-cli` or another program | No instance is told. Change it through the tiered store |
| Caching large values | A copy costs memory in every instance. Keep them out, or lower `TIERED_CACHE_MAX_ENTRIES` |
| Raising `TIERED_CACHE_LOCAL_SECONDS` to get more hits | It is also the longest staleness. Choose it by what the user accepts |
| Expecting two test applications to invalidate each other | Tests and one-off commands don't listen for changes. They still announce their own writes |
| Building without Redis and expecting invalidation | With `default-features = false` there is no broadcast: other instances notice after the local lifetime |

## Checking that it works

```rust
let stats = tiered_cache::stats().await?;
// stats.local_hits, stats.shared_hits, stats.misses, stats.invalidations, stats.entries
```

The numbers are those of the process that answers, since it started. `local_hits` should far outweigh `shared_hits`. If it doesn't, the keys change more often than they are read, the copies expire too soon, or there are more keys than `TIERED_CACHE_MAX_ENTRIES`.

In a test, set `CACHE_STORE=tiered`, `TIERED_CACHE_SHARED=memory`, and `TIERED_CACHE_BROADCAST=false` with `.with_envs(..)`, then assert on `tiered_cache::stats()`. The package has no test helpers and registers no commands.

## Agents

With `mcp-for-laravel-rust` registered, agents get one MCP tool, `tiered_cache_stats`. It takes no arguments and answers with `stats`, `reads`, and `answered_from_memory_percent`. A caller with a token of its own needs the ability `tiered-cache.read`.

The README has more: "How stale a read can be", "Limits", and "Speed".
