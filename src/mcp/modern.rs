//! MCP 2026-07-28. There is no handshake and no session: every request brings its protocol version, the client's name
//! and what the client can do in `_meta`, and is answered from that alone. So one process can serve clients of both
//! generations, even in turns.

use super::{
    call_tool, capabilities, method_not_found, rpc_error, server_info, tool_list,
    HANDSHAKE_VERSIONS, INSTRUCTIONS, INVALID_PARAMS, MODERN_VERSION,
};
use crate::index::Index;
use serde_json::{json, Value};

const UNSUPPORTED_VERSION: i64 = -32022;
/// How long a client may reuse the tool list and the server description, in milliseconds. Both change only with the
/// binary.
const FRESH_MS: u64 = 300_000;

/// The `io.modelcontextprotocol/<key>` entry of a request's `_meta`.
fn meta<'a>(req: &'a Value, key: &str) -> Option<&'a Value> {
    req.pointer("/params/_meta")?
        .get(format!("io.modelcontextprotocol/{key}"))
}

/// `initialize` always opens the older generation. The two methods that only this one has belong here even when `_meta`
/// is missing, so that the client reads what is wrong.
pub fn is_modern(method: &str, req: &Value) -> bool {
    match method {
        "initialize" => false,
        "server/discover" | "subscriptions/listen" => true,
        _ => meta(req, "protocolVersion").is_some(),
    }
}

pub fn answer(idx: &mut Index, id: Value, method: &str, req: &Value) -> Value {
    let invalid = |message: &str| rpc_error(id.clone(), INVALID_PARAMS, message);
    let Some(version) = meta(req, "protocolVersion").and_then(Value::as_str) else {
        return invalid("params._meta needs the string io.modelcontextprotocol/protocolVersion");
    };
    let supported = || -> Vec<&str> {
        let older = HANDSHAKE_VERSIONS.iter().copied();
        std::iter::once(MODERN_VERSION).chain(older).collect()
    };
    if version != MODERN_VERSION {
        let mut error = rpc_error(id, UNSUPPORTED_VERSION, "Unsupported protocol version");
        error["error"]["data"] = json!({"supported": supported(), "requested": version});
        return error;
    }
    if !meta(req, "clientCapabilities").is_some_and(Value::is_object) {
        return invalid("params._meta needs the object io.modelcontextprotocol/clientCapabilities");
    }

    // PROV-01: who asks, for the ledger. Nothing carries over from the request before.
    let agent = meta(req, "clientInfo")
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .and_then(crate::ledger::agent_from_hint)
        .unwrap_or_else(crate::ledger::detect_agent);
    crate::ledger::set_context(Some(&agent), None);

    let mut result = match method {
        "server/discover" => json!({
            "supportedVersions": supported(),
            "capabilities": capabilities(),
            "instructions": INSTRUCTIONS
        }),
        "tools/list" => json!({"tools": tool_list()}),
        "tools/call" => match call_tool(idx, req) {
            Ok(result) => result,
            Err(e) => return invalid(&e),
        },
        // Nothing hive offers changes while it runs. The spec wants the stream opened all the same, with a first message
        // that says which of the wanted notifications will come. The request has no other answer until the client leaves.
        "subscriptions/listen" => {
            if !req
                .pointer("/params/notifications")
                .is_some_and(Value::is_object)
            {
                return invalid("subscriptions/listen needs the object params.notifications");
            }
            return json!({
                "jsonrpc": "2.0",
                "method": "notifications/subscriptions/acknowledged",
                "params": {
                    "_meta": {"io.modelcontextprotocol/subscriptionId": id},
                    "notifications": {}
                }
            });
        }
        _ => return method_not_found(id, method),
    };
    if method != "tools/call" {
        result["ttlMs"] = FRESH_MS.into();
        result["cacheScope"] = "public".into();
    }
    result["resultType"] = "complete".into();
    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

#[cfg(test)]
mod tests {
    use super::super::handle_rpc;
    use super::*;

    const P: &str = "io.modelcontextprotocol/";

    /// A request of this generation. Every one names the same client as the other tests here do, because the ledger's
    /// agent is one setting for the whole process.
    fn request(id: Value, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({
            format!("{P}protocolVersion"): "2026-07-28",
            format!("{P}clientInfo"): {"name": "claude-code", "version": "2"},
            format!("{P}clientCapabilities"): {}
        });
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    }

    fn ask(req: &Value) -> Value {
        handle_rpc(&mut Index::in_memory().unwrap(), req).unwrap()
    }

    #[test]
    fn test_discover_says_what_hive_speaks_and_offers() {
        let answer = ask(&request(json!("d"), "server/discover", json!({})));
        let r = &answer["result"];
        let versions = r["supportedVersions"].as_array().unwrap();
        assert_eq!(versions[0], "2026-07-28");
        assert!(HANDSHAKE_VERSIONS
            .iter()
            .all(|v| versions.contains(&json!(v))));
        assert!(r["capabilities"]["tools"].is_object());
        assert_eq!(r["instructions"], INSTRUCTIONS);
        let me = &r["_meta"][format!("{P}serverInfo")];
        assert_eq!(
            (&me["name"], &me["version"]),
            (&json!("hive"), &json!(crate::VERSION))
        );
        assert_eq!(answer["id"], "d");
    }

    /// No handshake is needed. All answers say that they are complete, and those a client may keep say for how long.
    #[test]
    fn test_every_request_stands_alone() {
        for (method, params, kept) in [
            ("server/discover", json!({}), true),
            ("tools/list", json!({}), true),
            ("tools/call", json!({"name": "hive_status"}), false),
            (
                "tools/call",
                json!({"name": "hive_search", "arguments": {}}),
                false,
            ),
        ] {
            let r = ask(&request(json!(1), method, params))["result"].clone();
            assert_eq!(r["resultType"], "complete", "{method}: {r}");
            assert!(r["_meta"][format!("{P}serverInfo")]["name"].is_string());
            assert_eq!(r["ttlMs"].is_u64(), kept, "{method}: {r}");
            assert_eq!(r["cacheScope"] == "public", kept, "{method}: {r}");
        }
        // the older generation gets the answers it always got, from the same process
        let old = ask(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
        assert_eq!(old["result"], json!({"tools": tool_list()}));
    }

    #[test]
    fn test_a_request_with_a_broken_meta_is_refused() {
        let code = |req: &Value| ask(req)["error"]["code"].as_i64();
        let with = |method: &str, key: &str, value: Value| {
            let mut req = request(json!(1), method, json!({}));
            req["params"]["_meta"][format!("{P}{key}")] = value;
            req
        };
        let bare = json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover"});
        assert_eq!(code(&bare), Some(INVALID_PARAMS));
        for (key, value) in [
            ("protocolVersion", json!(7)),
            ("clientCapabilities", Value::Null),
        ] {
            assert_eq!(
                code(&with("tools/list", key, value)),
                Some(INVALID_PARAMS),
                "{key}"
            );
        }
        for version in ["1900-01-01", "2025-11-25", "2027-01-01"] {
            let answer = ask(&with("tools/list", "protocolVersion", json!(version)));
            let error = &answer["error"];
            assert_eq!(error["code"], UNSUPPORTED_VERSION, "{answer}");
            assert_eq!(error["data"]["requested"], version);
            assert_eq!(error["data"]["supported"][0], "2026-07-28");
        }
    }

    #[test]
    fn test_methods_this_version_dropped_or_added() {
        let gone = ask(&request(json!(1), "ping", json!({})));
        assert_eq!(gone["error"]["code"], -32601, "{gone}");
        // nothing hive offers changes while it runs, so of all wanted notifications it promises none
        let wanted = json!({"notifications": {"toolsListChanged": true}});
        let first = ask(&request(json!("s1"), "subscriptions/listen", wanted));
        assert_eq!(first["method"], "notifications/subscriptions/acknowledged");
        assert_eq!(first["params"]["_meta"][format!("{P}subscriptionId")], "s1");
        assert_eq!(first["params"]["notifications"], json!({}));
        assert!(
            first.get("id").is_none(),
            "a notification has no id: {first}"
        );
        let no_filter = ask(&request(json!(2), "subscriptions/listen", json!({})));
        assert_eq!(no_filter["error"]["code"], INVALID_PARAMS);
        // `initialize` opens the older generation, whatever else it carries
        let mut init = request(json!(3), "initialize", json!({}));
        init["params"]["protocolVersion"] = json!("2026-07-28");
        assert_eq!(ask(&init)["result"]["protocolVersion"], "2025-11-25");
    }
}
