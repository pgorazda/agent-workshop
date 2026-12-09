//! Claude Code adapter: turns hook payloads (live) and transcript lines (replay)
//! into canonical Agent Workshop events.
//!
//! Hook payload fields used: `hook_event_name`, `session_id`, `agent_id`, `tool_name`,
//! `tool_input`, `tool_response`, `tool_use_id`, `message`. Field availability differs between
//! Claude Code versions, so every field is treated as optional.
//!
//! Subagents: a hook that fires inside a subagent carries the subagent's `agent_id`. Its events
//! use that id as their `agent`, and `subagent_start` / `subagent_end` use it as their `id`, so
//! the app shows the subagent's own calls on its helper penguin.

use crate::categories::category_for;
use crate::event::{base, with, with_str, with_text};
use crate::js::{get, key_of, non_nullish, s, to_js_string, truthy};
use crate::targets::describe_target;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const FRAMEWORK: &str = "claude-code";

/// Tools that are not work that the user would see: a subagent hands its report back with
/// `SubagentHandback`. Their calls make no events.
const IGNORED_TOOLS: &[&str] = &["SubagentHandback"];

fn is_ignored_tool(tool: Option<&Value>) -> bool {
    tool.and_then(Value::as_str)
        .is_some_and(|name| IGNORED_TOOLS.contains(&name))
}

/// The subagent that a hook fired in, or `None` for the main agent.
fn agent_id_of(payload: &Value) -> Option<String> {
    get(payload, "agent_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Best effort: a hook response has no single failure flag across tools and versions.
pub fn response_failed(response: Option<&Value>) -> bool {
    let Some(response) = response.filter(|r| r.is_object()) else {
        return false;
    };
    get(response, "is_error") == Some(&Value::Bool(true))
        || get(response, "interrupted") == Some(&Value::Bool(true))
        || truthy(get(response, "error"))
}

fn response_error(response: Option<&Value>) -> Option<String> {
    let response = response.filter(|r| r.is_object())?;
    let err = non_nullish(get(response, "error")).or_else(|| non_nullish(get(response, "stderr")));
    match err {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn contains_permission(text: &str) -> bool {
    text.to_lowercase().contains("permission")
}

/// The live adapter. For each session it keeps the subagents that have a helper, and whether the
/// session sends `PermissionRequest`.
#[derive(Default)]
pub struct ClaudeCodeAdapter {
    open_subagents: HashMap<String, HashSet<String>>,
    permission_requests: HashSet<String>,
}

impl ClaudeCodeAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_hook(&mut self, payload: &Value) -> Vec<Value> {
        if !payload.is_object() {
            return Vec::new();
        }
        let session = non_nullish(get(payload, "session_id"))
            .cloned()
            .unwrap_or_else(|| s("unknown"));
        let session_key = key_of(&session);
        let main = s("main");
        let subagent = agent_id_of(payload);
        let agent = subagent.clone().map(Value::String).unwrap_or_else(|| main.clone());
        let ev = |kind: &str| base(FRAMEWORK, &session, &agent, kind);
        let tool = get(payload, "tool_name");
        let name = get(payload, "hook_event_name").and_then(Value::as_str).unwrap_or("");

        match name {
            "SessionStart" => {
                self.open_subagents.remove(&session_key);
                self.permission_requests.remove(&session_key);
                return vec![Value::Object(ev("session_start"))];
            }
            "SubagentStart" => {
                return match subagent {
                    Some(id) => self.open_subagent(&session, &id).into_iter().collect(),
                    None => Vec::new(),
                };
            }
            "SubagentStop" => {
                let Some(id) = subagent else {
                    return Vec::new();
                };
                let was_open = self
                    .open_subagents
                    .get_mut(&session_key)
                    .is_some_and(|open| open.remove(&id));
                if !was_open {
                    return Vec::new();
                }
                let end = base(FRAMEWORK, &session, &main, "subagent_end");
                return vec![Value::Object(with(end, "id", Some(Value::String(id))))];
            }
            _ => {}
        }

        let events: Vec<Value> = match name {
            "UserPromptSubmit" => vec![Value::Object(ev("thinking"))],

            "PreToolUse" => {
                if !truthy(tool) || is_ignored_tool(tool) {
                    return Vec::new();
                }
                let category = category_for(FRAMEWORK, tool.and_then(Value::as_str));
                let mut e = ev("tool_start");
                e = with(e, "id", get(payload, "tool_use_id").cloned());
                e = with(e, "tool", tool.cloned());
                e = with_str(e, "category", Some(category));
                e = with_text(e, "target", describe_target(get(payload, "tool_input")));
                vec![Value::Object(e)]
            }

            "PostToolUse" => {
                if !truthy(tool) || is_ignored_tool(tool) {
                    return Vec::new();
                }
                let response = get(payload, "tool_response");
                let mut e = ev("tool_end");
                e = with(e, "id", get(payload, "tool_use_id").cloned());
                e = with(e, "tool", tool.cloned());
                e = with(e, "ok", Some(Value::Bool(!response_failed(response))));
                e = with_text(e, "error", response_error(response));
                vec![Value::Object(e)]
            }

            "PostToolUseFailure" => {
                if !truthy(tool) || is_ignored_tool(tool) {
                    return Vec::new();
                }
                let mut e = ev("tool_end");
                e = with(e, "id", get(payload, "tool_use_id").cloned());
                e = with(e, "tool", tool.cloned());
                e = with(e, "ok", Some(Value::Bool(false)));
                let error = get(payload, "error").filter(|v| v.is_string()).cloned();
                vec![Value::Object(with(e, "error", error))]
            }

            // Sent the moment a permission dialog opens. The Notification about the same dialog
            // comes seconds later, so a session that sends this one ignores those.
            "PermissionRequest" => {
                self.permission_requests.insert(session_key.clone());
                let mut e = ev("waiting_permission");
                e = with(e, "tool", tool.filter(|t| t.is_string()).cloned());
                e = with_text(e, "target", describe_target(get(payload, "tool_input")));
                vec![Value::Object(e)]
            }

            "Notification" => {
                let message = get(payload, "message");
                let text = to_js_string(non_nullish(message).or(Some(&s(""))));
                if contains_permission(&text) && !self.permission_requests.contains(&session_key) {
                    vec![Value::Object(with(
                        ev("waiting_permission"),
                        "message",
                        message.cloned(),
                    ))]
                } else {
                    Vec::new()
                }
            }

            // A background subagent can go on after the main agent's turn ends: its helper stays.
            "Stop" => vec![Value::Object(ev("done"))],

            _ => Vec::new(),
        };

        // The first event of a subagent that has no helper yet opens one (when the settings have
        // no SubagentStart hook, or it was missed).
        match subagent {
            Some(id) if !events.is_empty() => {
                let mut out: Vec<Value> = self.open_subagent(&session, &id).into_iter().collect();
                out.extend(events);
                out
            }
            _ => events,
        }
    }

    /// The `subagent_start` of a subagent, or `None` when it has a helper already.
    fn open_subagent(&mut self, session: &Value, id: &str) -> Option<Value> {
        let added = self
            .open_subagents
            .entry(key_of(session))
            .or_default()
            .insert(id.to_string());
        added.then(|| {
            let start = base(FRAMEWORK, session, &s("main"), "subagent_start");
            Value::Object(with(start, "id", Some(Value::String(id.to_string()))))
        })
    }
}

/// Milliseconds since the epoch of an RFC 3339 time text, or `None` when it cannot be read.
fn parse_time(value: Option<&Value>) -> Option<i64> {
    let text = value?.as_str()?;
    let parsed = OffsetDateTime::parse(text, &Rfc3339).ok()?;
    i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000).ok()
}

/// The replay adapter. It converts the text of a Claude Code transcript (JSONL) into events with
/// timestamps taken from the transcript. Lines that are not understood are skipped.
pub fn transcript_to_events(text: &str) -> Vec<Value> {
    let mut events: Vec<Value> = Vec::new();
    let mut last_ts: Option<i64> = None;
    let mut last_session = s("replay");
    let mut delegate_ids: HashSet<String> = HashSet::new();
    let mut ignored_ids: HashSet<String> = HashSet::new();

    for raw in text.split('\n') {
        let line = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if line.is_empty() {
            continue;
        }
        let Ok(entry) = crate::js::parse_json(line) else {
            continue;
        };
        if !entry.is_object() {
            continue;
        }

        let session = non_nullish(get(&entry, "sessionId"))
            .cloned()
            .unwrap_or_else(|| last_session.clone());
        last_session = session.clone();
        let ts = parse_time(get(&entry, "timestamp")).or(last_ts);
        if ts.is_some() {
            last_ts = ts;
        }
        let agent = if truthy(get(&entry, "isSidechain")) {
            let id = non_nullish(get(&entry, "agentId"))
                .cloned()
                .unwrap_or_else(|| s("sidechain"));
            Value::String(to_js_string(Some(&id)))
        } else {
            s("main")
        };
        let mk = |kind: &str| base(FRAMEWORK, &session, &agent, kind);
        // The time comes last, after the other fields, as in the Node adapter.
        let stamp = |e: crate::js::Object| with(e, "ts", ts.map(Value::from));

        let content = get(&entry, "message").and_then(|m| get(m, "content"));
        let entry_type = get(&entry, "type").and_then(Value::as_str);

        if entry_type == Some("assistant") {
            if let Some(Value::Array(blocks)) = content {
                for block in blocks {
                    let block_type = get(block, "type").and_then(Value::as_str);
                    if block_type == Some("thinking") {
                        events.push(Value::Object(stamp(mk("thinking"))));
                    } else if block_type == Some("tool_use") && truthy(get(block, "name")) {
                        let name = get(block, "name");
                        if is_ignored_tool(name) {
                            if let Some(id) = non_nullish(get(block, "id")) {
                                ignored_ids.insert(key_of(id));
                            }
                            continue;
                        }
                        let category = category_for(FRAMEWORK, name.and_then(Value::as_str));
                        let mut e = mk("tool_start");
                        e = with(e, "id", get(block, "id").cloned());
                        e = with(e, "tool", name.cloned());
                        e = with_str(e, "category", Some(category));
                        e = with_text(e, "target", describe_target(get(block, "input")));
                        events.push(Value::Object(stamp(e)));
                        if category == "delegate" && truthy(get(block, "id")) {
                            let id = get(block, "id").cloned().unwrap_or(Value::Null);
                            delegate_ids.insert(key_of(&id));
                            events.push(Value::Object(stamp(with(mk("subagent_start"), "id", Some(id)))));
                        }
                    }
                }
            }
        } else if entry_type == Some("user") {
            let has_result = matches!(content, Some(Value::Array(blocks))
                if blocks.iter().any(|b| get(b, "type").and_then(Value::as_str) == Some("tool_result")));
            if has_result {
                if let Some(Value::Array(blocks)) = content {
                    for block in blocks {
                        if get(block, "type").and_then(Value::as_str) != Some("tool_result") {
                            continue;
                        }
                        let tool_use_id = get(block, "tool_use_id");
                        if tool_use_id.is_some_and(|id| ignored_ids.remove(&key_of(id))) {
                            continue;
                        }
                        let ok = get(block, "is_error") != Some(&Value::Bool(true));
                        let mut e = mk("tool_end");
                        e = with(e, "id", tool_use_id.cloned());
                        e = with(e, "ok", Some(Value::Bool(ok)));
                        events.push(Value::Object(stamp(e)));
                        if let Some(id) = tool_use_id
                            && delegate_ids.remove(&key_of(id))
                        {
                            events.push(Value::Object(stamp(with(mk("subagent_end"), "id", Some(id.clone())))));
                        }
                    }
                }
            } else if !truthy(get(&entry, "isMeta")) {
                // A real user prompt: the agent starts thinking.
                events.push(Value::Object(stamp(mk("thinking"))));
            }
        }
    }

    if let Some(last) = events.last() {
        let session = get(last, "session").cloned().unwrap_or(Value::Null);
        let ts = get(last, "ts").cloned();
        let e = base(FRAMEWORK, &session, &s("main"), "done");
        events.push(Value::Object(with(e, "ts", ts)));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{normalize_event, validate_event};
    use serde_json::json;

    fn hook(name: &str, extra: Value) -> Value {
        let mut payload = json!({"hook_event_name": name, "session_id": "c1"});
        for (k, v) in extra.as_object().unwrap() {
            payload[k] = v.clone();
        }
        payload
    }

    fn assert_all_valid(events: &[Value]) {
        for e in events {
            assert_eq!(validate_event(&normalize_event(e, false)), Vec::<String>::new(), "{e}");
        }
    }

    #[test]
    fn pre_tool_use_becomes_tool_start_with_category_and_target() {
        let mut adapter = ClaudeCodeAdapter::new();
        let events = adapter.from_hook(&hook(
            "PreToolUse",
            json!({"tool_name": "Edit", "tool_use_id": "tu1", "tool_input": {"file_path": "/repo/src/app.py"}}),
        ));
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!(
            (
                e["type"].clone(),
                e["category"].clone(),
                e["tool"].clone(),
                e["target"].clone(),
                e["id"].clone()
            ),
            (
                json!("tool_start"),
                json!("write"),
                json!("Edit"),
                json!("app.py"),
                json!("tu1")
            )
        );
        assert_all_valid(&events);
    }

    #[test]
    fn post_tool_use_maps_failure_heuristics_to_ok_false() {
        let mut adapter = ClaudeCodeAdapter::new();
        let ok = adapter.from_hook(&hook(
            "PostToolUse",
            json!({"tool_name": "Bash", "tool_response": {"stdout": "fine"}}),
        ));
        let bad = adapter.from_hook(&hook(
            "PostToolUse",
            json!({"tool_name": "Bash", "tool_response": {"is_error": true, "error": "boom"}}),
        ));
        let failure = adapter.from_hook(&hook(
            "PostToolUseFailure",
            json!({"tool_name": "Bash", "error": "denied"}),
        ));
        assert_eq!(ok[0]["ok"], true);
        assert_eq!(bad[0]["ok"], false);
        assert_eq!(bad[0]["error"], "boom");
        assert_eq!(failure[0]["ok"], false);
        assert_eq!(failure[0]["error"], "denied");
        let all: Vec<Value> = [ok, bad, failure].concat();
        assert_all_valid(&all);
    }

    #[test]
    fn the_error_comes_from_stderr_only_when_error_is_missing_or_null() {
        let end = |response: Value| {
            ClaudeCodeAdapter::new().from_hook(&hook(
                "PostToolUse",
                json!({"tool_name": "Bash", "tool_response": response}),
            ))
        };
        assert_eq!(end(json!({"stderr": "oops"}))[0]["error"], "oops");
        assert_eq!(end(json!({"error": null, "stderr": "oops"}))[0]["error"], "oops");
        assert!(end(json!({"error": "", "stderr": "oops"}))[0].get("error").is_none());
        assert_eq!(end(json!({"interrupted": true}))[0]["ok"], false);
        assert_eq!(end(json!("text"))[0]["ok"], true);
        assert_eq!(end(json!({"error": "x"}))[0]["ok"], false);
    }

    fn kinds(events: &[Value]) -> Vec<String> {
        events
            .iter()
            .map(|e| format!("{}:{}", e["type"].as_str().unwrap(), e["agent"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn the_task_tool_of_the_main_agent_is_only_a_call() {
        let mut adapter = ClaudeCodeAdapter::new();
        let start = adapter.from_hook(&hook(
            "PreToolUse",
            json!({"tool_name": "Task", "tool_use_id": "tu1", "tool_input": {"description": "x"}}),
        ));
        assert_eq!(kinds(&start), ["tool_start:main"]);
        assert_eq!(start[0]["category"], "delegate");
    }

    #[test]
    fn subagent_start_opens_a_helper_and_its_calls_use_the_agent_id() {
        let mut adapter = ClaudeCodeAdapter::new();
        let start = adapter.from_hook(&hook(
            "SubagentStart",
            json!({"agent_id": "ag1", "agent_type": "Explore"}),
        ));
        assert_eq!(kinds(&start), ["subagent_start:main"]);
        assert_eq!(start[0]["id"], "ag1");
        let call = adapter.from_hook(&hook(
            "PreToolUse",
            json!({"agent_id": "ag1", "tool_name": "Read", "tool_use_id": "tu2", "tool_input": {"file_path": "/repo/a.py"}}),
        ));
        assert_eq!(kinds(&call), ["tool_start:ag1"]);
        let end = adapter.from_hook(&hook(
            "PostToolUse",
            json!({"agent_id": "ag1", "tool_name": "Read", "tool_use_id": "tu2"}),
        ));
        assert_eq!(kinds(&end), ["tool_end:ag1"]);
        let stop = adapter.from_hook(&hook("SubagentStop", json!({"agent_id": "ag1"})));
        assert_eq!(kinds(&stop), ["subagent_end:main"]);
        assert_eq!(stop[0]["id"], "ag1");
        let all: Vec<Value> = [start, call, end, stop].concat();
        assert_all_valid(&all);
    }

    #[test]
    fn the_first_call_of_a_subagent_without_subagent_start_opens_its_helper_first() {
        let mut adapter = ClaudeCodeAdapter::new();
        let call = adapter.from_hook(&hook(
            "PreToolUse",
            json!({"agent_id": "ag1", "tool_name": "Grep", "tool_use_id": "tu1"}),
        ));
        assert_eq!(kinds(&call), ["subagent_start:main", "tool_start:ag1"]);
        assert_eq!(call[0]["id"], "ag1");
        let next = adapter.from_hook(&hook(
            "PostToolUse",
            json!({"agent_id": "ag1", "tool_name": "Grep", "tool_use_id": "tu1"}),
        ));
        assert_eq!(kinds(&next), ["tool_end:ag1"]);
        assert!(
            adapter
                .from_hook(&hook("SubagentStart", json!({"agent_id": "ag1"})))
                .is_empty(),
            "a late SubagentStart opens no second helper"
        );
    }

    #[test]
    fn subagent_stop_closes_the_subagent_that_stopped_and_not_the_last_one_opened() {
        let mut adapter = ClaudeCodeAdapter::new();
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "first"})));
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "second"})));
        let stop = adapter.from_hook(&hook("SubagentStop", json!({"agent_id": "first"})));
        assert_eq!(stop[0]["id"], "first");
        let stop = adapter.from_hook(&hook("SubagentStop", json!({"agent_id": "second"})));
        assert_eq!(stop[0]["id"], "second");
    }

    #[test]
    fn a_subagent_stop_of_no_open_helper_or_without_an_agent_id_makes_no_event() {
        let mut adapter = ClaudeCodeAdapter::new();
        assert!(adapter.from_hook(&hook("SubagentStop", json!({}))).is_empty());
        assert!(
            adapter
                .from_hook(&hook("SubagentStop", json!({"agent_id": "x"})))
                .is_empty()
        );
        assert!(adapter.from_hook(&hook("SubagentStart", json!({}))).is_empty());
        assert!(
            adapter
                .from_hook(&hook("SubagentStart", json!({"agent_id": ""})))
                .is_empty()
        );
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "a"})));
        adapter.from_hook(&hook("SubagentStop", json!({"agent_id": "a"})));
        assert!(
            adapter
                .from_hook(&hook("SubagentStop", json!({"agent_id": "a"})))
                .is_empty(),
            "a second stop of the same subagent"
        );
    }

    #[test]
    fn a_helper_stays_open_after_the_turn_ends_and_a_new_session_start_forgets_it() {
        let mut adapter = ClaudeCodeAdapter::new();
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "bg"})));
        assert_eq!(kinds(&adapter.from_hook(&hook("Stop", json!({})))), ["done:main"]);
        assert_eq!(
            adapter.from_hook(&hook("SubagentStop", json!({"agent_id": "bg"})))[0]["id"],
            "bg"
        );
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "old"})));
        adapter.from_hook(&hook("SessionStart", json!({})));
        assert!(
            adapter
                .from_hook(&hook("SubagentStop", json!({"agent_id": "old"})))
                .is_empty()
        );
    }

    #[test]
    fn subagents_of_two_sessions_are_kept_apart() {
        let mut adapter = ClaudeCodeAdapter::new();
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "a"})));
        let other =
            adapter.from_hook(&json!({"hook_event_name": "SubagentStart", "session_id": "c2", "agent_id": "a"}));
        assert_eq!(other[0]["session"], "c2");
        assert!(
            adapter
                .from_hook(&json!({"hook_event_name": "SubagentStop", "session_id": "c3", "agent_id": "a"}))
                .is_empty()
        );
    }

    #[test]
    fn the_handback_of_a_subagent_makes_no_events() {
        let mut adapter = ClaudeCodeAdapter::new();
        adapter.from_hook(&hook("SubagentStart", json!({"agent_id": "ag1"})));
        for name in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            assert!(
                adapter
                    .from_hook(&hook(
                        name,
                        json!({"agent_id": "ag1", "tool_name": "SubagentHandback", "tool_use_id": "h"})
                    ))
                    .is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_permission_request_waits_at_once_and_the_later_notification_of_that_session_is_ignored() {
        let mut adapter = ClaudeCodeAdapter::new();
        let ask = adapter.from_hook(&hook(
            "PermissionRequest",
            json!({"tool_name": "Bash", "tool_input": {"command": "pytest -q"}}),
        ));
        assert_eq!(kinds(&ask), ["waiting_permission:main"]);
        assert_eq!(
            (ask[0]["tool"].clone(), ask[0]["target"].clone()),
            (json!("Bash"), json!("pytest -q"))
        );
        assert_all_valid(&ask);
        let late = json!({"message": "Claude needs your permission to use Bash"});
        assert!(adapter.from_hook(&hook("Notification", late.clone())).is_empty());
        let other = adapter
            .from_hook(&json!({"hook_event_name": "Notification", "session_id": "c2", "message": late["message"]}));
        assert_eq!(
            kinds(&other),
            ["waiting_permission:main"],
            "a session that sends no PermissionRequest"
        );
        let sub = adapter.from_hook(&hook(
            "PermissionRequest",
            json!({"agent_id": "ag1", "tool_name": "Bash"}),
        ));
        assert_eq!(kinds(&sub), ["subagent_start:main", "waiting_permission:ag1"]);
    }

    #[test]
    fn the_example_hook_session_maps_to_the_expected_events() {
        let mut adapter = ClaudeCodeAdapter::new();
        let events: Vec<Value> = HOOKS
            .lines()
            .filter(|line| !line.is_empty())
            .flat_map(|line| adapter.from_hook(&serde_json::from_str(line).unwrap()))
            .collect();
        assert_all_valid(&events);
        let summary: Vec<String> = events
            .iter()
            .map(|e| {
                let kind = e["type"].as_str().unwrap();
                let agent = e["agent"].as_str().unwrap();
                match e.get("category") {
                    Some(category) => format!("{kind}:{}:{agent}", category.as_str().unwrap()),
                    None => format!("{kind}:{agent}"),
                }
            })
            .collect();
        assert_eq!(
            summary,
            [
                "session_start:main",
                "thinking:main",
                "tool_start:search:main",
                "tool_end:main",
                "tool_start:read:main",
                "tool_end:main",
                "tool_start:write:main",
                "tool_end:main",
                "tool_start:exec:main",
                "waiting_permission:main",
                "tool_end:main",
                "tool_start:exec:main",
                "tool_end:main",
                "tool_start:delegate:main",
                "subagent_start:main",
                "tool_start:web:agent-demo-1",
                "tool_end:agent-demo-1",
                "subagent_end:main",
                "tool_end:main",
                "tool_start:other:main",
                "tool_end:main",
                "done:main",
            ]
        );
    }

    #[test]
    fn the_example_with_two_subagents_at_once_keeps_each_ones_calls_on_its_own_helper() {
        let mut adapter = ClaudeCodeAdapter::new();
        let events: Vec<Value> = SUBAGENT_HOOKS
            .lines()
            .filter(|line| !line.is_empty())
            .flat_map(|line| adapter.from_hook(&serde_json::from_str(line).unwrap()))
            .collect();
        assert_all_valid(&events);
        let summary: Vec<String> = events
            .iter()
            .map(|e| {
                let kind = e["type"].as_str().unwrap();
                let agent = e["agent"].as_str().unwrap();
                match (e.get("category"), kind) {
                    (Some(category), _) => format!("{kind}:{}:{agent}", category.as_str().unwrap()),
                    (None, "subagent_start" | "subagent_end") => {
                        format!("{kind}:{agent}:{}", e["id"].as_str().unwrap())
                    }
                    (None, _) => format!("{kind}:{agent}"),
                }
            })
            .collect();
        assert_eq!(
            summary,
            [
                "session_start:main",
                "thinking:main",
                "tool_start:delegate:main",
                "subagent_start:main:agent-reader",
                "tool_start:delegate:main",
                "subagent_start:main:agent-timer",
                "tool_end:main",
                "tool_start:read:agent-reader",
                "tool_start:search:agent-timer",
                "tool_end:agent-reader",
                "tool_end:agent-timer",
                "tool_start:exec:agent-timer",
                // The subagent that was opened first stops first: its own helper goes.
                "subagent_end:main:agent-reader",
                "tool_end:main",
                "tool_start:write:main",
                "tool_end:main",
                // The main turn ends while the background subagent still works.
                "done:main",
                "tool_end:agent-timer",
                "tool_start:web:agent-timer",
                "tool_end:agent-timer",
                "subagent_end:main:agent-timer",
            ]
        );
        let failed: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "tool_end" && e["ok"] == false)
            .map(|e| (e["agent"].clone(), e["id"].clone()))
            .collect();
        assert_eq!(failed, [(json!("agent-timer"), json!("toolu_s5"))]);
    }

    #[test]
    fn a_notification_about_permission_waits_and_other_notifications_are_ignored() {
        let mut adapter = ClaudeCodeAdapter::new();
        let ask = adapter.from_hook(&hook(
            "Notification",
            json!({"message": "Claude needs your PERMISSION to use Bash"}),
        ));
        assert_eq!(ask[0]["type"], "waiting_permission");
        assert!(
            adapter
                .from_hook(&hook(
                    "Notification",
                    json!({"message": "Claude is waiting for your input"})
                ))
                .is_empty()
        );
        assert!(adapter.from_hook(&hook("Notification", json!({}))).is_empty());
    }

    #[test]
    fn simple_hooks_and_junk() {
        let mut adapter = ClaudeCodeAdapter::new();
        assert_eq!(adapter.from_hook(&hook("Stop", json!({})))[0]["type"], "done");
        assert_eq!(
            adapter.from_hook(&hook("SessionStart", json!({})))[0]["type"],
            "session_start"
        );
        assert_eq!(
            adapter.from_hook(&hook("UserPromptSubmit", json!({})))[0]["type"],
            "thinking"
        );
        assert!(adapter.from_hook(&hook("PreCompact", json!({}))).is_empty());
        assert!(adapter.from_hook(&json!(null)).is_empty());
        assert!(adapter.from_hook(&json!([1])).is_empty());
        assert!(adapter.from_hook(&hook("PreToolUse", json!({}))).is_empty());
        assert_eq!(
            adapter.from_hook(&json!({"hook_event_name": "Stop"}))[0]["session"],
            "unknown"
        );
    }

    #[test]
    fn a_session_id_that_is_not_a_string_is_kept_so_that_validation_rejects_it() {
        let mut adapter = ClaudeCodeAdapter::new();
        let events = adapter.from_hook(&json!({"hook_event_name": "Stop", "session_id": 5}));
        assert_eq!(events[0]["session"], 5);
        assert!(!validate_event(&normalize_event(&events[0], false)).is_empty());
    }

    const TRANSCRIPT: &str = include_str!("../../../schema/examples/claude-code-transcript.jsonl");
    const HOOKS: &str = include_str!("../../../schema/examples/claude-code-hooks.jsonl");
    const SUBAGENT_HOOKS: &str = include_str!("../../../schema/examples/claude-code-hooks-subagents.jsonl");

    #[test]
    fn transcript_replay_produces_a_valid_ordered_event_stream() {
        let events = transcript_to_events(TRANSCRIPT);
        assert_all_valid(&events);
        let summary: Vec<String> = events
            .iter()
            .map(|e| {
                let kind = e["type"].as_str().unwrap();
                if kind == "tool_start" {
                    format!("{kind}:{}", e["category"].as_str().unwrap())
                } else {
                    kind.to_string()
                }
            })
            .collect();
        assert_eq!(
            summary,
            [
                "thinking",
                "thinking",
                "tool_start:search",
                "tool_end",
                "tool_start:read",
                "tool_end",
                "tool_start:write",
                "tool_end",
                "tool_start:exec",
                "tool_end",
                "tool_start:delegate",
                "subagent_start",
                "tool_end",
                "subagent_end",
                "tool_start:web",
                "tool_end",
                "done",
            ]
        );
        let failed: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "tool_end" && e["ok"] == false)
            .collect();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0]["id"], "toolu_4");
        assert!(events.iter().all(|e| e["session"] == "demo-1"));
        for pair in events.windows(2) {
            assert!(
                pair[1]["ts"].as_i64() >= pair[0]["ts"].as_i64(),
                "timestamps are monotonic"
            );
        }
    }

    #[test]
    fn transcript_replay_skips_garbage_and_returns_nothing_for_empty_input() {
        assert!(transcript_to_events("").is_empty());
        assert!(transcript_to_events("not json\n{\"type\":\"summary\"}\n[1]\n5\n").is_empty());
    }

    #[test]
    fn transcript_times_in_rfc_3339_are_read_and_others_are_ignored() {
        assert_eq!(
            parse_time(Some(&json!("2026-01-01T10:00:00.000Z"))),
            Some(1_767_261_600_000)
        );
        assert_eq!(
            parse_time(Some(&json!("2026-01-01T11:00:00+01:00"))),
            Some(1_767_261_600_000)
        );
        assert_eq!(parse_time(Some(&json!("yesterday"))), None);
        assert_eq!(parse_time(Some(&json!(5))), None);
        assert_eq!(parse_time(None), None);
    }

    #[test]
    fn a_byte_order_mark_at_the_start_of_a_transcript_does_not_hide_the_first_line() {
        let line = r#"{"type":"user","sessionId":"s","timestamp":"2026-01-01T10:00:00Z","message":{"content":"hi"}}"#;
        let events = transcript_to_events(&format!("\u{feff}{line}\n"));
        assert_eq!(events.len(), 2, "a thinking event and the done event");
    }

    #[test]
    fn transcript_replay_skips_the_handback_of_a_subagent() {
        let text = [
            r#"{"type":"user","sessionId":"s","timestamp":"2026-01-01T10:00:00Z","message":{"content":"hi"}}"#,
            r#"{"type":"assistant","sessionId":"s","timestamp":"2026-01-01T10:00:00Z","message":{"content":[{"type":"tool_use","id":"h1","name":"SubagentHandback","input":{}}]}}"#,
            r#"{"type":"user","sessionId":"s","timestamp":"2026-01-01T10:00:01Z","message":{"content":[{"type":"tool_result","tool_use_id":"h1"}]}}"#,
        ]
        .join("\n");
        let kinds: Vec<_> = transcript_to_events(&text).iter().map(|e| e["type"].clone()).collect();
        assert_eq!(kinds, [json!("thinking"), json!("done")]);
    }

    #[test]
    fn sidechain_entries_use_the_agent_id() {
        let text = r#"{"type":"assistant","sessionId":"s","isSidechain":true,"agentId":"ag1","timestamp":"2026-01-01T10:00:00Z","message":{"content":[{"type":"thinking"}]}}"#;
        let events = transcript_to_events(text);
        assert_eq!(events[0]["agent"], "ag1");
        assert_eq!(events.last().unwrap()["agent"], "main");
    }
}
