use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tiered_cache::TieredCacheServiceProvider;

fn create() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("MCP_TOKEN", "agent-agent-agent-agent-agent-agent"),
        ])
        .with_providers(|providers| {
            providers.add(TieredCacheServiceProvider);
            providers.add(mcp::McpServiceProvider);
        })
        .create()
}

#[laravel::test(app = create)]
async fn an_agent_reads_the_statistics(app: Application) {
    let answer: Value = app
        .post("/api/mcp")
        .header("authorization", "Bearer agent-agent-agent-agent-agent-agent")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "tiered_cache_stats" } }))
        .await
        .assert_ok()
        .json();

    assert_eq!(answer["result"]["isError"], false);
    assert_eq!(
        answer["result"]["structuredContent"]["stats"]["local_hits"],
        0
    );
    assert!(mcp::skills().iter().any(|(name, _)| name == "tiered-cache"));
}
