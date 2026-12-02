//! A cache store for [Laravel for Rust](https://github.com/laravel/rust-framework) that answers
//! from the process's memory.
//!
//! A Rust process lives for weeks, so it can keep what it read. The `tiered` store puts the
//! process's memory in front of a store all instances share, such as `redis`: a read that the
//! process has seen before costs no network round trip. When one instance changes a key, it tells
//! the others over Redis Pub/Sub, and they drop their copy.
//!
//! # Getting started
//!
//! Register [`TieredCacheServiceProvider`] in `src/app.rs`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(tiered_cache::TieredCacheServiceProvider);
//! });
//! ```
//!
//! Then select the store, and the shared store behind it:
//!
//! ```ini
//! CACHE_STORE=tiered
//! TIERED_CACHE_SHARED=redis
//! ```
//!
//! Your code doesn't change: `cache::get`, `cache::remember`, and the rest work as before.
//! [`TieredCacheConfig`] lists the `TIERED_CACHE_*` variables, and [`stats`] tells how many reads
//! the process answered from its memory.
//!
//! # How stale a read can be
//!
//! An instance drops its copy of a key as soon as it hears that another instance changed it. A
//! message can be lost, such as while Redis restarts, so a copy also expires after
//! `TIERED_CACHE_LOCAL_SECONDS`, which bounds how long an instance can serve a stale value.

#![warn(missing_docs)]

mod config;
mod local;
mod provider;
mod store;
#[cfg(feature = "redis")]
mod sync;
mod tools;

pub use config::TieredCacheConfig;
pub use local::Stats;
pub use provider::TieredCacheServiceProvider;
pub use store::TieredStore;

/// How the process's memory has served the cache since the process started.
///
/// # Errors
///
/// Fails when [`TieredCacheServiceProvider`] isn't registered.
pub async fn stats() -> laravel::Result<Stats> {
    Ok(laravel::container::resolve::<local::Local>().await?.stats())
}
