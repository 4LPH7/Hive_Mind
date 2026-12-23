//! ACE delta JSON: ADD/TAG operations and their parser (both accepted shapes).

use super::*;

#[derive(Debug, Clone, Deserialize)]
pub struct AddOp {
    pub section: String,
    pub content: String,
    /// RATCHET-01: commit sha or session id the lesson came from
    #[serde(default)]
    pub failure_ref: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagOp {
    pub id: String,
    pub helpful: Option<i64>,
    pub harmful: Option<i64>,
    /// QUOR-02: the session this tag speaks for (`ledger score` credits the scored session). Trusted-only:
    /// never read from a delta, so an agent-written delta cannot forge sessions or test evidence.
    #[serde(skip_deserializing)]
    pub session: Option<String>,
    /// QUOR-02: evidence hint, `test_pass` from a passing scored session. Trusted-only, like `session`.
    #[serde(skip_deserializing)]
    pub evidence: Option<String>,
    /// Compensating tag: subtract helpful/harmful (never below 0) to undo an earlier credit that a later
    /// outcome at the same (session, HEAD) replaced. Trusted-only: a delta can never decrement.
    #[serde(skip_deserializing)]
    pub undo: bool,
    /// When the evidence happened (unix seconds), from the ledger row behind a credit. Trusted-only.
    #[serde(skip_deserializing)]
    pub ts: Option<i64>,
    /// HEAD the credit was earned at (the outcome's repo_sha): keys the `test_pass` evidence it writes or
    /// drops. Trusted-only.
    #[serde(skip_deserializing)]
    pub head: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeltaOps {
    pub add: Option<Vec<AddOp>>,
    pub tag: Option<Vec<TagOp>>,
    pub remove: Option<Vec<String>>,
    /// Why `remove` drops its lessons; kept in the ledger, where `hive audit <id>` finds it.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Parse a delta in either format: native `{add, tag, remove}` or the `hive-ace` skill / Python format
/// `{operations: [{type: ADD|TAG, ...}], bullet_tags: [{id, tag}]}`. A JSON object with none of these keys
/// is an error, so a format mismatch can never again apply "0 changes" silently.
pub fn parse_delta(json_str: &str) -> Result<DeltaOps, String> {
    let v: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("invalid JSON: {e}"))?;
    let known = ["add", "tag", "remove", "operations", "bullet_tags"];
    if !v.is_object() || !known.iter().any(|k| v.get(k).is_some()) {
        return Err(format!("delta has none of the keys {known:?}"));
    }
    let mut ops: DeltaOps = serde_json::from_value(serde_json::json!({
        "add": v.get("add"), "tag": v.get("tag"), "remove": v.get("remove"), "reason": v.get("reason"),
    }))
    .map_err(|e| format!("bad native delta: {e}"))?;
    let reason = ops.reason.as_deref().unwrap_or("").trim();
    if ops.remove.as_ref().is_some_and(|ids| !ids.is_empty()) && reason.is_empty() {
        return Err(
            "\"remove\" deletes lessons for good, so the delta must say why: add \"reason\": \"...\"".into(),
        );
    }
    let mut adds = ops.add.take().unwrap_or_default();
    let mut tags = ops.tag.take().unwrap_or_default();
    let list = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    for op in list("operations").iter().chain(list("bullet_tags").iter()) {
        let field = |k: &str| op.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let kind = op
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or("TAG")
            .to_ascii_uppercase();
        match kind.as_str() {
            "ADD" => adds.push(AddOp {
                section: field("section"),
                content: field("content"),
                failure_ref: Some(field("failure_ref")).filter(|r| !r.is_empty()),
            }),
            "TAG" => {
                let num = |k: &str| op.get(k).and_then(|x| x.as_i64());
                let (helpful, harmful) = match field("tag").as_str() {
                    "helpful" => (Some(1), None),
                    "harmful" => (None, Some(1)),
                    "" => (num("helpful"), num("harmful")), // Python form {id, helpful: n}
                    _ => (None, None),                      // neutral
                };
                if helpful.is_some() || harmful.is_some() {
                    tags.push(TagOp {
                        id: field("id"),
                        helpful,
                        harmful,
                        session: None, // trusted-only fields are dropped at this boundary
                        evidence: None,
                        undo: false,
                        ts: None,
                        head: None,
                    });
                }
            }
            other => return Err(format!("unknown operation type {other:?}")),
        }
    }
    // a delta is one session's word: it only ever adds evidence, and one vote of a kind per lesson at most, whatever
    // number it gives. Anything else could outvote or prune a proven lesson by a slip of the hand.
    let mut voted = HashSet::new();
    let mut one = |id: &str, kind: &str, n: Option<i64>| {
        n.filter(|n| *n > 0 && voted.insert((id.to_string(), kind.to_string())))
            .map(|_| 1)
    };
    for t in tags.iter_mut() {
        t.helpful = one(&t.id, "helpful", t.helpful);
        t.harmful = one(&t.id, "harmful", t.harmful);
    }
    ops.add = (!adds.is_empty()).then_some(adds);
    ops.tag = (!tags.is_empty()).then_some(tags);
    Ok(ops)
}
