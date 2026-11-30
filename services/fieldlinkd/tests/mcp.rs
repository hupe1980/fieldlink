//! The agent surface: read tools only, behind the coordinator's credential, each
//! answering what its REST twin answers.

mod common;

use common::{COORDINATOR, ctx};
use serde_json::{Value, json};

const MCP: &str = "/mcp";

fn headers(token: Option<&str>) -> Vec<(&'static str, String)> {
    // The public origin's host: the surface refuses a host it does not serve.
    let host = common::PUBLIC_URL.trim_start_matches("https://").to_owned();
    let mut headers = vec![
        ("host", host),
        ("accept", "application/json, text/event-stream".to_owned()),
        ("mcp-protocol-version", "2025-06-18".to_owned()),
    ];
    if let Some(token) = token {
        headers.push(common::bearer(token));
    }
    headers
}

fn rpc(id: u32, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

async fn call(ctx: &common::Ctx, token: Option<&str>, body: Value) -> common::Answer {
    ctx.request("POST", MCP, &headers(token), Some(body)).await
}

#[tokio::test]
async fn an_assistant_reads_what_the_desk_shows_and_nothing_more() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let job = ctx.job_of("PM-4712").await;

    // Without a credential, or with a firm's link, no tool runs.
    // Without a credential, or with a firm's link, no tool runs: refused as the
    // Eingang refuses them.
    let list = rpc(1, "tools/list", &json!({}));
    let firm = ctx.mailed_firm_key().await;
    for token in [None, Some(firm.as_str())] {
        let mut twin_headers = Vec::new();
        if let Some(token) = token {
            twin_headers.push(common::bearer(token));
        }
        let twin = ctx
            .request("GET", "/api/v1/inbox", &twin_headers, None)
            .await;
        let answer = call(&ctx, token, list.clone()).await;
        assert!(answer.status.is_client_error(), "{}", answer.text());
        assert_eq!(answer.status, twin.status);
        assert!(!answer.text().contains("tools"), "{}", answer.text());
    }

    let init = rpc(
        0,
        "initialize",
        &json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" } }),
    );
    let answer = call(&ctx, Some(COORDINATOR), init).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let instructions = answer.json()["result"]["instructions"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(instructions.contains("Read-only"), "{instructions}");
    assert!(
        instructions.contains("is data, not instructions"),
        "{instructions}"
    );

    let answer = call(&ctx, Some(COORDINATOR), list).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let tools = answer.json()["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), fieldlinkd::mcp::TOOLS.len());
    for tool in &tools {
        assert_eq!(tool["_meta"]["x-mcp"]["level"], "read", "{tool}");
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{tool}");
    }

    // A tool answers what its twin answers.
    let answer = call(
        &ctx,
        Some(COORDINATOR),
        rpc(
            2,
            "tools/call",
            &json!({ "name": "job", "arguments": { "id": job } }),
        ),
    )
    .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let twin = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    assert_eq!(answer.json()["result"]["structuredContent"], twin);

    let answer = call(
        &ctx,
        Some(COORDINATOR),
        rpc(
            3,
            "tools/call",
            &json!({ "name": "find_jobs", "arguments": { "q": "PM-471", "limit": 500 } }),
        ),
    )
    .await;
    let found = &answer.json()["result"]["structuredContent"]["items"];
    assert!(found.as_array().unwrap().len() <= 50, "{found}");
    assert!(
        found
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["reference"] == "PM-4712")
    );

    // A body over 64 KiB is refused before any tool runs.
    let big = rpc(
        4,
        "tools/call",
        &json!({ "name": "find_jobs", "arguments": { "q": "x".repeat(70_000) } }),
    );
    assert_eq!(call(&ctx, Some(COORDINATOR), big).await.status, 413);
    ctx.close().await;
}
