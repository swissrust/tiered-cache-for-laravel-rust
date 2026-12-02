//! Not a benchmark, only an order of magnitude: `cargo test --release --test speed -- --ignored --nocapture`
//! with `TIERED_CACHE_TEST_REDIS_URL` set.

use std::time::{Duration, Instant};

use laravel::cache;
use laravel::http::Json;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use tiered_cache::TieredCacheServiceProvider;

const READS: u32 = 5000;

async fn time(Params(store): Params<String>) -> laravel::Result<Json<f64>> {
    let store = cache::store(&store)?;
    store
        .put("speed", "a value of ordinary size", Duration::from_secs(60))
        .await?;

    let started = Instant::now();
    for _ in 0..READS {
        store.get::<String>("speed").await?;
    }

    Ok(Json(
        started.elapsed().as_secs_f64() * 1_000_000.0 / f64::from(READS),
    ))
}

#[tokio::test]
#[ignore = "needs a Redis server"]
async fn reads_from_memory_and_from_redis() {
    let Ok(url) = std::env::var("TIERED_CACHE_TEST_REDIS_URL") else {
        return;
    };
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("REDIS_URL", url.as_str()),
            ("TIERED_CACHE_SHARED", "redis"),
        ])
        .with_providers(|providers| {
            providers.add(TieredCacheServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/time/{store}", time);
            });
        })
        .create();

    for store in ["redis", "tiered"] {
        let micros = app
            .get(format!("/api/time/{store}"))
            .await
            .assert_ok()
            .json()
            .as_f64()
            .unwrap_or_default();
        println!("{store}: {micros:.2} µs per read");
    }
}
