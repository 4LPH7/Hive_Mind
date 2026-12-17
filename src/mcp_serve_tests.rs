use super::*;
use std::io::Cursor;

const PING: &str = r#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#;

/// Every reply `serve_io` writes for `input`, one parsed JSON value per line.
fn replies(input: &[u8]) -> Vec<Value> {
    let mut idx = Index::in_memory().unwrap();
    let mut out = Vec::new();
    serve_io(&mut idx, Cursor::new(input.to_vec()), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// F4 (review 2026-12-09): one line of invalid UTF-8 used to end `hive serve` (exit 0, no message), cutting
/// the session off hive. Lines are decoded lossily: a request with a bad byte in a string is answered, a
/// line of garbage gets a parse error, and the server keeps serving.
#[test]
fn test_serve_survives_invalid_utf8() {
    let mut input =
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"x\":\"\xff\xfe\"}\n".to_vec();
    input.extend_from_slice(b"\xff\xfe\xfd\n");
    input.extend_from_slice(PING.as_bytes());
    input.push(b'\n');
    let r = replies(&input);
    assert_eq!(r.len(), 3, "{r:?}");
    assert_eq!(
        (r[0]["id"].clone(), r[0]["result"].clone()),
        (json!(1), json!({}))
    );
    assert_eq!(r[1]["error"]["code"], -32700, "{r:?}");
    assert_eq!(r[2]["id"], 99, "{r:?}");
}

/// F6: JSON-RPC 2.0 errors instead of silence, so a client never waits out its timeout. Parse errors (bad
/// JSON, a lone surrogate, nesting past serde's 128 limit) get -32700; a batch, a non-object or a request
/// without a string `method` gets -32600. A notification (no `id`) is never answered, an unknown one included,
/// and a response object is ignored (hive sends no requests).
#[test]
fn test_serve_answers_malformed_requests() {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let lines = [
        "{not json".to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"ping","p":"\ud800"}"#.to_string(),
        deep,
        r#"[{"jsonrpc":"2.0","id":3,"method":"ping"}]"#.to_string(),
        "42".to_string(),
        r#"{"jsonrpc":"2.0","id":4}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":5,"method":7}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#
            .to_string(),
        r#"{"jsonrpc":"2.0","method":"ping"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":6,"result":{}}"#.to_string(),
        PING.to_string(),
    ];
    let r = replies(format!("{}\n", lines.join("\n")).as_bytes());
    let got: Vec<(Value, i64)> = r
        .iter()
        .map(|v| (v["id"].clone(), v["error"]["code"].as_i64().unwrap_or(0)))
        .collect();
    let null = Value::Null;
    let want = vec![
        (null.clone(), -32700),
        (null.clone(), -32700),
        (null.clone(), -32700),
        (null.clone(), -32600),
        (null, -32600),
        (json!(4), -32600),
        (json!(5), -32600),
        (json!(99), 0),
    ];
    assert_eq!(got, want, "{r:?}");
}

/// hive_status names the DB this server opened, not the default path (`serve --db X` printed the default).
#[test]
fn test_status_reports_opened_db() {
    let dir = std::env::temp_dir().join(format!("hive-status-db-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("custom.sqlite");
    let mut idx = Index::new(Some(dir.clone()), Some(db.clone())).unwrap();
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "hive_status", "arguments": {}}});
    let resp = handle_rpc(&mut idx, &req).unwrap();
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    drop(idx);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(text.contains(&db.display().to_string()), "{text}");
    assert!(
        text.contains(SERVER_VERSION) && text.contains("binary "),
        "{text}"
    );
}
