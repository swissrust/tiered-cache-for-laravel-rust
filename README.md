# Tiered Cache for Laravel Rust

[![crates.io](https://img.shields.io/crates/v/tiered-cache-for-laravel-rust.svg)](https://crates.io/crates/tiered-cache-for-laravel-rust)
[![docs.rs](https://img.shields.io/docsrs/tiered-cache-for-laravel-rust)](https://docs.rs/tiered-cache-for-laravel-rust)
[![tests](https://github.com/swissrust/tiered-cache-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/tiered-cache-for-laravel-rust/actions/workflows/tests.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE.md)

A cache store for [Laravel for Rust](https://github.com/laravel/rust-framework) that answers from the process's memory, and keeps every instance in step over Redis.

Every page of your shop reads the exchange rates, the navigation, and the feature settings from the cache. They change a few times a day, yet each read is a round trip to Redis, on every request, in every instance. A PHP process has no choice, because it forgets everything after each request. A Rust process lives for weeks and can keep what it read.

The `tiered` store puts the process's memory in front of the store all your instances share. Select it in `.env`, and your code stays as it is:

```ini
CACHE_STORE=tiered
TIERED_CACHE_SHARED=redis
```

```rust
let rates: Rates = cache::remember("exchange-rates", 1.hour(), async || Rates::fetch().await).await?;
```

The first request in a process finds nothing, fetches the rates, and stores them in Redis. The next two are answered from memory, and `tiered_cache::stats()` says so:

```json
{ "local_hits": 2, "shared_hits": 0, "misses": 1, "invalidations": 0, "entries": 1 }
```

When another instance stores new rates, it tells the others over Redis Pub/Sub, and they drop their copy. Their next read asks Redis again.

| | `redis` store | `tiered` store |
| --- | --- | --- |
| A read the process has seen before | A round trip to Redis, about 89 µs on one machine | From memory, about 0.3 µs |
| A read it hasn't seen | A round trip | A round trip, and a copy is kept |
| After a change in another instance | Seen at once | Seen about one Redis round trip later, and after 60 seconds at the latest if the message is lost |
| A restarted instance | Finds every value | Finds every value: the memory only holds copies |

The numbers are [one measurement](#speed). The price is the third row: a read can be stale for a moment. Don't use the store for values that must be current in every instance at once, such as a balance, a permission, or stock. It also isn't for counters, locks, and rate limiting, which need one answer for all instances. Take those from the shared store with `cache::store("redis")?`. See [how stale a read can be](#how-stale-a-read-can-be) and the [limits](#limits).

![How the tiered cache reads and writes](https://raw.githubusercontent.com/swissrust/tiered-cache-for-laravel-rust/main/art/flow.png)

- [Installation](#installation)
- [How it behaves](#how-it-behaves)
- [How stale a read can be](#how-stale-a-read-can-be)
- [Configuration](#configuration)
- [Seeing that it works](#seeing-that-it-works)
- [Speed](#speed)
- [Limits](#limits)
- [Development](#development)

## Installation

Add the crate:

```shell
cargo add tiered-cache-for-laravel-rust
```

Register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(tiered_cache::TieredCacheServiceProvider);
    })
```

Select the store in `.env`:

```ini
CACHE_STORE=tiered
TIERED_CACHE_SHARED=redis
```

Your code doesn't change. `cache::get`, `cache::put`, `cache::remember`, `cache::flexible`, and `cache::forget` work as before.

To keep the default store and use the tiered one for chosen keys, leave `CACHE_STORE` alone and ask for it by name:

```rust
use laravel::cache;
use laravel::prelude::*;

let settings: Settings = cache::store("tiered")?
    .remember("settings", 1.hour(), async || Settings::load().await)
    .await?;
```

## How it behaves

| Operation | Memory | Shared store | Other instances |
| --- | --- | --- | --- |
| `get`, seen before | answers | not asked | |
| `get`, not seen | keeps a copy | answers | |
| `put` | keeps a copy | stores | drop their copy |
| `forget` | drops its copy | deletes | drop their copy |
| `increment` | drops its copy | counts | drop their copy |
| `flush` | drops the store's copies | flushes | drop the store's copies |

Every value lives in the shared store, so a restarted or new instance finds it there. The memory holds only copies.

## How stale a read can be

An instance drops its copy as soon as it hears of a change, which takes about as long as a Redis round trip. Redis Pub/Sub doesn't redeliver, so an instance that was disconnected can miss a message. Two things bound the damage:

- A copy lives at most `TIERED_CACHE_LOCAL_SECONDS`, 60 by default, whatever the value's own lifetime.
- An instance that subscribes again drops every copy first.

An instance can also read the old value from the shared store in the instant before the news of a change arrives, and keep that copy. The local lifetime bounds this as well.

A copy made by a read doesn't know how long the value has left. A value that expires in the shared store can still be answered from memory until the copy's local lifetime is over.

Choose the local lifetime as the longest staleness you accept if Redis hiccups. Values that must never be stale, such as a balance, belong in the shared store directly: `cache::store("redis")?`.

The web server and queue workers listen for changes. Tests and one-off commands don't, because ticks don't run there. They still announce their own writes.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `TIERED_CACHE_SHARED` | `redis` | The store all instances share: `redis`, `database`, or one of your own. |
| `TIERED_CACHE_LOCAL_SECONDS` | `60` | The longest an instance keeps a copy. |
| `TIERED_CACHE_MAX_ENTRIES` | `10000` | How many copies an instance keeps. Past it, those not read lately go first. |
| `TIERED_CACHE_BROADCAST` | `true` | Whether instances tell each other about changes. |
| `TIERED_CACHE_REDIS_CONNECTION` | the default connection | The Redis connection the instances talk over. |

The shared store may be `database` while the instances still talk over Redis. Without Redis at all, disable the default feature and set the local lifetime to the staleness you accept:

```toml
tiered-cache-for-laravel-rust = { version = "2", default-features = false }
```

## Seeing that it works

```rust
let stats = tiered_cache::stats().await?;

stats.local_hits;     // Reads answered from memory.
stats.shared_hits;    // Reads the shared store answered.
stats.misses;         // Reads nothing had a value for.
stats.invalidations;  // Copies dropped because another instance changed their key.
stats.entries;        // Copies held right now.
```

The numbers are those of the process that answers, since it started. Each instance counts for itself. In a process that reads `exchange-rates` once from Redis and 99 times from memory, `local_hits` is 99 and `shared_hits` is 1. A high share of `shared_hits` and `misses` means that keys change more often than they are read, that copies expire too soon (`TIERED_CACHE_LOCAL_SECONDS`), or that there are more keys than `TIERED_CACHE_MAX_ENTRIES`.

## Speed

One measurement, on one laptop, with Redis on the same machine, in a release build, of 5,000 reads of one short string:

| Store | Per read |
| --- | --- |
| `redis` | about 89 µs |
| `tiered`, from memory | about 0.3 µs |

Over a real network, the Redis read takes longer and the memory read doesn't. Run it yourself:

```shell
TIERED_CACHE_TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test --release --test speed -- --ignored --nocapture
```

## Limits

- **Locks and rate limiting are not supported** on the tiered store, because they need one answer for all instances. Take them from the shared store: `cache::store("redis")?.lock(..)`.
- **A copy costs memory in every instance.** Keep large values out, or lower `TIERED_CACHE_MAX_ENTRIES`. The limit counts entries, not bytes.
- **A key without a value is asked for every time.** Only values are copied, so each read of a missing key goes to the shared store and counts as a miss.
- **Counters are not kept in memory.** Each increment goes to the shared store and tells the other instances, so a hot counter is cheaper on the shared store directly.
- **Keys are prefixed twice in the shared store**, once by each store: `exchange-rates` is stored in Redis as `laravel_cache_laravel_cache_exchange-rates` with the default prefix. A value written through `tiered` is not found under the same key through `redis`, and the other way round.
- The Redis tests ran against one local server. A Redis cluster and Valkey are untested.

## Development

```shell
cargo test
TIERED_CACHE_TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test
cargo clippy --all-targets -- -D warnings
```

Without `TIERED_CACHE_TEST_REDIS_URL`, the tests that need two instances pass without running.

## AI agents

With [MCP for Laravel Rust](https://github.com/swissrust/mcp-for-laravel-rust) in your application, Claude Code and other agents can use the package:

```sh
cargo add mcp-for-laravel-rust
laravel mcp:install
```

| Tool | |
| --- | --- |
| `tiered_cache_stats` | How many reads the process's memory answered |

The tool takes no arguments. It answers with the statistics, the number of reads, and the share that memory answered:

```json
{
  "stats": { "local_hits": 9412, "shared_hits": 310, "misses": 278, "invalidations": 42, "entries": 187 },
  "reads": 10000,
  "answered_from_memory_percent": 94.1
}
```

A caller with a token of its own (`MCP_TOKENS`) needs an ability for these tools: `tiered-cache.read` for `tiered_cache_stats`. The owner of `MCP_TOKEN` and `mcp:serve` at the terminal may call them all.

`mcp:install` also writes a [skill](skills/tiered-cache/SKILL.md) that tells coding agents how to use this package.

## License

Tiered Cache for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). It is a community package and is not affiliated with Laravel.
