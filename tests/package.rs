use std::time::Duration;

use laravel::cache;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Json;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tiered_cache::{Stats, TieredCacheServiceProvider};

fn configure(envs: &[(&'static str, String)]) -> ApplicationBuilder {
    let mut all = vec![
        ("CACHE_STORE", "tiered".to_owned()),
        ("TIERED_CACHE_SHARED", "memory".to_owned()),
        ("TIERED_CACHE_BROADCAST", "false".to_owned()),
    ];
    all.extend_from_slice(envs);

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_providers(|providers| {
            providers.add(TieredCacheServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/read/{key}", read);
                route.get("/write/{key}/{value}", write);
                route.get("/forget/{key}", forget);
                route.get("/flush", flush);
                route.get("/count/{key}", count);
                route.get("/remember/{key}", remember);
                route.get("/stats", stats);
            });
        })
}

fn create() -> Application {
    configure(&[]).create()
}

fn short_lived() -> Application {
    configure(&[("TIERED_CACHE_LOCAL_SECONDS", "1".to_owned())]).create()
}

fn its_own_shared_store() -> Application {
    configure(&[("TIERED_CACHE_SHARED", "tiered".to_owned())]).create()
}

async fn read(Params(key): Params<String>) -> laravel::Result<Json<Option<String>>> {
    Ok(Json(cache::get(&key).await?))
}

async fn write(Params((key, value)): Params<(String, String)>) -> laravel::Result<&'static str> {
    cache::put(&key, value, Duration::from_secs(600)).await?;

    Ok("stored")
}

async fn forget(Params(key): Params<String>) -> laravel::Result<Json<bool>> {
    Ok(Json(cache::forget(&key).await?))
}

async fn flush() -> laravel::Result<&'static str> {
    cache::flush().await?;

    Ok("flushed")
}

async fn count(Params(key): Params<String>) -> laravel::Result<Json<i64>> {
    Ok(Json(
        cache::increment_or_add(&key, 1, Duration::from_secs(600)).await?,
    ))
}

async fn remember(Params(key): Params<String>) -> laravel::Result<Json<u64>> {
    let computed = cache::remember(&key, Duration::from_secs(600), async || Ok(42_u64)).await?;

    Ok(Json(computed))
}

async fn stats() -> laravel::Result<Json<Stats>> {
    Ok(Json(tiered_cache::stats().await?))
}

async fn value_of(app: &Application, key: &str) -> Value {
    app.get(format!("/api/read/{key}")).await.assert_ok().json()
}

async fn stats_of(app: &Application) -> Value {
    app.get("/api/stats").await.assert_ok().json()
}

#[laravel::test(app = create)]
async fn a_value_the_process_has_seen_is_read_from_memory(app: Application) {
    assert_eq!(value_of(&app, "color").await, Value::Null);

    app.get("/api/write/color/green").await.assert_ok();

    assert_eq!(value_of(&app, "color").await, "green");
    assert_eq!(value_of(&app, "color").await, "green");
    assert_eq!(
        stats_of(&app).await,
        json!({ "local_hits": 2, "shared_hits": 0, "misses": 1, "invalidations": 0, "entries": 1 })
    );
}

#[laravel::test(app = create)]
async fn a_forgotten_value_is_gone_from_memory_too(app: Application) {
    app.get("/api/write/color/green").await.assert_ok();

    assert_eq!(app.get("/api/forget/color").await.assert_ok().json(), true);
    assert_eq!(value_of(&app, "color").await, Value::Null);
    assert_eq!(stats_of(&app).await["entries"], 0);
}

#[laravel::test(app = create)]
async fn flushing_empties_the_memory_and_the_shared_store(app: Application) {
    app.get("/api/write/color/green").await.assert_ok();
    app.get("/api/flush").await.assert_ok();

    assert_eq!(value_of(&app, "color").await, Value::Null);
    assert_eq!(stats_of(&app).await["misses"], 1);
}

#[laravel::test(app = create)]
async fn a_counter_is_counted_in_the_shared_store(app: Application) {
    assert_eq!(app.get("/api/count/visits").await.assert_ok().json(), 1);
    assert_eq!(app.get("/api/count/visits").await.assert_ok().json(), 2);
    assert_eq!(
        stats_of(&app).await["entries"],
        0,
        "a counter changes too often to keep a copy"
    );
}

#[laravel::test(app = create)]
async fn a_remembered_value_is_computed_once(app: Application) {
    assert_eq!(app.get("/api/remember/answer").await.assert_ok().json(), 42);
    assert_eq!(app.get("/api/remember/answer").await.assert_ok().json(), 42);

    let stats = stats_of(&app).await;
    assert_eq!(
        (&stats["misses"], &stats["local_hits"]),
        (&json!(1), &json!(1))
    );
}

#[laravel::test(app = short_lived)]
async fn a_copy_expires_and_the_shared_store_answers_again(app: Application) {
    app.get("/api/write/color/green").await.assert_ok();
    laravel::task::sleep(Duration::from_millis(1100)).await;

    assert_eq!(value_of(&app, "color").await, "green");
    assert_eq!(stats_of(&app).await["shared_hits"], 1);
}

#[laravel::test(app = its_own_shared_store)]
async fn the_store_refuses_to_be_its_own_shared_store(app: Application) {
    app.get("/api/read/color").await.assert_server_error();
}

/// These need a Redis server, which `TIERED_CACHE_TEST_REDIS_URL` names.
mod across_instances {
    use super::*;

    fn instance(broadcast: bool) -> Option<Application> {
        let url = std::env::var("TIERED_CACHE_TEST_REDIS_URL").ok()?;

        Some(
            configure(&[
                ("REDIS_URL", url),
                ("TIERED_CACHE_SHARED", "redis".to_owned()),
                ("TIERED_CACHE_BROADCAST", broadcast.to_string()),
            ])
            .create(),
        )
    }

    async fn eventually(app: &Application, key: &str, expected: &str) -> bool {
        for _ in 0..40 {
            if value_of(app, key).await == expected {
                return true;
            }
            laravel::task::sleep(Duration::from_millis(50)).await;
        }

        false
    }

    #[tokio::test]
    async fn an_instance_drops_its_copy_when_another_instance_changes_the_key()
    -> laravel::Result<()> {
        let (Some(first), Some(second)) = (instance(true), instance(true)) else {
            return Ok(());
        };
        first.tick("tiered-cache:listen").await?;
        second.tick("tiered-cache:listen").await?;
        let key = format!("color-{}", std::process::id());

        first
            .get(format!("/api/write/{key}/green"))
            .await
            .assert_ok();
        assert_eq!(value_of(&second, &key).await, "green");
        assert_eq!(value_of(&second, &key).await, "green");
        assert_eq!(stats_of(&second).await["local_hits"], 1);

        first
            .get(format!("/api/write/{key}/blue"))
            .await
            .assert_ok();

        assert!(
            eventually(&second, &key, "blue").await,
            "the second instance hears of the change"
        );
        assert_eq!(stats_of(&second).await["invalidations"], 1);
        assert_eq!(
            stats_of(&first).await["invalidations"],
            0,
            "an instance ignores its own news"
        );

        first.get(format!("/api/forget/{key}")).await.assert_ok();
        assert!(eventually(&second, &key, "null").await || value_of(&second, &key).await.is_null());

        Ok(())
    }

    #[tokio::test]
    async fn without_the_news_an_instance_keeps_its_copy_for_its_lifetime() {
        let (Some(first), Some(second)) = (instance(false), instance(false)) else {
            return;
        };
        let key = format!("quiet-{}", std::process::id());

        first
            .get(format!("/api/write/{key}/green"))
            .await
            .assert_ok();
        assert_eq!(value_of(&second, &key).await, "green");
        first
            .get(format!("/api/write/{key}/blue"))
            .await
            .assert_ok();
        laravel::task::sleep(Duration::from_millis(200)).await;

        assert_eq!(value_of(&second, &key).await, "green");
        first.get(format!("/api/forget/{key}")).await.assert_ok();
    }
}
