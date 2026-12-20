#![cfg(feature = "cli")]
use serde_json::{Value, json};
use sevra::{Access, World, assistant, mcp};

fn exchange(lines: Vec<Value>) -> Vec<Value> {
    let bytes = lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = Vec::new();
    mcp::serve(assistant::new_world().unwrap(), bytes.as_bytes(), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}
fn message(id: u32, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}
fn invoke(id: u32, tool: &str, args: Value) -> Value {
    message(id, "tools/call", json!({"name":tool,"arguments":args}))
}

#[test]
fn negotiation_read_only_tools_and_no_cross_request_simulation_state() {
    let replies = exchange(vec![
        message(
            0,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
        ),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        message(1, "tools/list", json!({})),
        invoke(2, "world_schema", json!({})),
        invoke(3, "world_check", json!({"source":"commit deliver"})),
        invoke(
            4,
            "world_read",
            json!({"source":"simulate { set projections.effort = 1h query finish }"}),
        ),
        invoke(5, "world_read", json!({"source":"query finish"})),
        invoke(6, "world_read", json!({"source":"explain finish"})),
        invoke(
            7,
            "world_read",
            json!({"source":"query finish","path":"unapproved"}),
        ),
        invoke(8, "world_commit", json!({"source":"commit deliver"})),
        invoke(9, "world_check", json!({"source":"query at_risk"})),
    ]);
    assert_eq!(replies.len(), 10);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    let data = |i: usize| &replies[i]["result"]["structuredContent"];
    assert_eq!(data(2)["derivations"]["finish"], "Instant");
    assert_eq!(data(3)["error"]["code"], "E020");
    let value = |v: &Value| v["reading"]["result"]["Ok"]["value"].clone();
    assert_eq!(
        value(&data(4)["outputs"][0]["outputs"][0]),
        "2026-12-17T11:00:00-05:00"
    );
    assert_eq!(value(&data(5)["outputs"][0]), "2026-12-17T12:00:00-05:00");
    assert!(data(6)["outputs"][0]["dependencies"]["revenue.expected"]["fact"].is_object());
    assert_eq!(replies[7]["error"]["code"], -32602);
    assert_eq!(replies[8]["error"]["code"], -32602);
    assert_eq!(data(9)["ok"], true);
}

#[test]
fn modern_requests_are_individually_negotiated() {
    let meta = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}});
    let replies = exchange(vec![
        message(1, "server/discover", json!({"_meta":meta})),
        message(2, "tools/list", json!({})),
        message(
            3,
            "tools/list",
            json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"unknown"}}),
        ),
        message(4, "tools/list", json!({"_meta":meta})),
        message(5, "tools/call", json!({"_meta":meta,"name":"world_schema"})),
        message(
            6,
            "tools/list",
            json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}),
        ),
    ]);
    assert_eq!(replies[0]["result"]["resultType"], "complete");
    assert_eq!(replies[1]["error"]["code"], -32602);
    assert_eq!(replies[2]["error"]["code"], -32022);
    assert_eq!(replies[3]["result"]["tools"].as_array().unwrap().len(), 3);
    assert_eq!(replies[4]["result"]["structuredContent"]["revision"], 0);
    assert_eq!(replies[5]["error"]["code"], -32602);
}

#[test]
fn oversized_and_bad_frames_do_not_poison_next_message() {
    let input = format!("{}\n{{\n{{}}\n", " ".repeat(300_000));
    let mut out = vec![];
    mcp::serve(assistant::new_world().unwrap(), input.as_bytes(), &mut out).unwrap();
    let rows = String::from_utf8(out).unwrap();
    assert_eq!(rows.lines().count(), 3);
    assert!(rows.contains("-32700") && rows.contains("-32600"));
}

#[test]
fn detached_snapshot_cannot_write_back_into_host_storage() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lab.sqlite");
    let original = World::create(
        &path,
        sevra::compile(assistant::SOURCE, Access::ReadOnly).unwrap(),
        sevra::Moment::parse(assistant::INITIAL).unwrap(),
        Access::MockMail,
    )
    .unwrap();
    let mut copy = World::snapshot(&path).unwrap();
    assistant::delay(&mut copy).unwrap();
    assert_eq!(copy.revision(), 1);
    assert_eq!(original.revision(), 0);
    assert_eq!(World::snapshot(&path).unwrap().revision(), 0);
}
