//! OpenCode adapter (<https://opencode.ai>). Input is the v2 `Event` objects (types:
//! `@opencode-ai/sdk/v2`) that OpenCode passes to a plugin's `event` hook, reduced and wrapped as
//! `{ event }` by the plugin (`adapters/opencode/arena.js`).
//!
//! OpenCode runs a session in one of two runtimes. Both publish to the same event bus:
//!
//! ```text
//! both runtimes
//!   session.created / session.updated   Session { id, parentID? }: a parentID marks a subagent
//!   session.deleted                      a child session that is still open ends its subagent
//!   session.error                        error (the error name only)
//!
//! message runtime (the classic prompt routes; the TUI uses it)
//!   message.updated                      role "user": the agent starts thinking
//!   message.part.updated                 ToolPart { callID, tool, state.status } and ReasoningPart
//!   session.status                       busy, retry (error), idle (end of the turn)
//!   session.idle                         the same end of the turn, sent after status idle
//!   permission.asked                     waiting_permission { permission }
//!
//! event runtime (the v2 prompt route)
//!   session.next.prompted                the agent starts thinking
//!   session.next.reasoning.started       thinking
//!   session.next.tool.called / .success / .failed     tool_start / tool_end
//!   session.next.shell.started / .ended  a shell command typed by the user (tool "bash")
//!   session.next.step.ended              end of the turn when the step called no local tool
//!   session.next.step.failed             error, and the end of the turn
//!   session.next.retried                 error "retry N"
//!   permission.v2.asked                  waiting_permission { action }
//! ```
//!
//! Tool lifecycle in the message runtime comes from `ToolPart.state.status` (pending, running,
//! completed, error), which reports failures reliably, unlike the `tool.execute.after` hook.
//!
//! Subagents run in child sessions. Their events are reported under the root session with
//! agent = the child session id, which is also the id of the `subagent_start` event, so the game
//! can attach the activity to the helper penguin. A child session that goes idle ends its
//! subagent; when it starts work again (the task tool can resume it), the subagent starts again.

use crate::categories::category_for;
use crate::event::{base, with, with_str, with_text};
use crate::js::{Object, get, key_of, non_empty_str, non_nullish, s, to_js_string, truthy};
use crate::targets::describe_target;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const FRAMEWORK: &str = "opencode";
const MAX_REMEMBERED: usize = 5000;

fn remember(set: &mut HashSet<String>, value: String) {
    if set.len() >= MAX_REMEMBERED {
        set.clear();
    }
    set.insert(value);
}

/// Where the events of a session are reported.
#[derive(Clone)]
struct Context {
    root: Value,
    agent: Value,
    parent: Option<Value>, // the id of the parent session
}

/// A tool call that has started: its session and tool name, for the matching `tool_end`.
struct OpenTool {
    session: Value,
    tool: Option<Value>,
}

#[derive(Default)]
pub struct OpenCodeAdapter {
    sessions: HashMap<String, Context>,
    started_tools: HashSet<String>,
    ended_tools: HashSet<String>,
    /// Calls of the event runtime that started and have not ended. Its end events carry no tool name.
    open_tools: HashMap<String, OpenTool>,
    thinking_parts: HashSet<String>,
    user_messages: HashSet<String>,
    open_subagents: HashSet<String>,
    /// Root sessions whose turn has ended (`done` was sent) and which have not started work again.
    idle_sessions: HashSet<String>,
    /// Sessions of the event runtime whose current step called a local tool, so another step follows.
    continuing: HashSet<String>,
}

impl OpenCodeAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    fn context_for(&mut self, session_id: &Value) -> Context {
        self.sessions
            .entry(key_of(session_id))
            .or_insert_with(|| Context {
                root: session_id.clone(),
                agent: s("main"),
                parent: None,
            })
            .clone()
    }

    fn make(&mut self, session_id: &Value, kind: &str) -> Object {
        let ctx = self.context_for(session_id);
        base(FRAMEWORK, &ctx.root, &ctx.agent, kind)
    }

    fn parent_of(&self, session_id: &Value) -> Option<Value> {
        self.sessions.get(&key_of(session_id)).and_then(|c| c.parent.clone())
    }

    /// Registers a session the first time it is seen. A child session also announces a subagent.
    fn register(&mut self, info: Option<&Value>) -> Vec<Value> {
        let Some(info) = info else { return Vec::new() };
        let Some(Value::String(id)) = get(info, "id") else {
            return Vec::new();
        };
        let id_value = Value::String(id.clone());
        if self.sessions.contains_key(&key_of(&id_value)) {
            return Vec::new();
        }
        if truthy(get(info, "parentID")) {
            let parent_id = get(info, "parentID").cloned().unwrap_or(Value::Null);
            let parent = self.context_for(&parent_id);
            self.sessions.insert(
                key_of(&id_value),
                Context {
                    root: parent.root.clone(),
                    agent: id_value.clone(),
                    parent: Some(parent_id),
                },
            );
            return self.start_subagent(&id_value);
        }
        self.sessions.insert(
            key_of(&id_value),
            Context {
                root: id_value.clone(),
                agent: s("main"),
                parent: None,
            },
        );
        vec![Value::Object(self.make(&id_value, "session_start"))]
    }

    /// Announces the subagent of a child session, unless it is already open.
    fn start_subagent(&mut self, session_id: &Value) -> Vec<Value> {
        let Some(parent_id) = self.parent_of(session_id) else {
            return Vec::new();
        };
        let key = key_of(session_id);
        if self.open_subagents.contains(&key) {
            return Vec::new();
        }
        remember(&mut self.open_subagents, key);
        let e = with(self.make(&parent_id, "subagent_start"), "id", Some(session_id.clone()));
        vec![Value::Object(e)]
    }

    fn end_subagent(&mut self, session_id: &Value) -> Vec<Value> {
        let Some(parent_id) = self.parent_of(session_id) else {
            return Vec::new();
        };
        if !self.open_subagents.remove(&key_of(session_id)) {
            return Vec::new();
        }
        let e = with(self.make(&parent_id, "subagent_end"), "id", Some(session_id.clone()));
        vec![Value::Object(e)]
    }

    /// Called before an event that starts work in a session: the session is no longer idle, and a
    /// child session whose subagent has ended starts it again.
    fn wake(&mut self, session_id: &Value) -> Vec<Value> {
        self.idle_sessions.remove(&key_of(session_id));
        self.start_subagent(session_id)
    }

    /// The end of a turn: `done` for a root session (once), `subagent_end` for a child session.
    fn finish_turn(&mut self, session_id: &Value) -> Vec<Value> {
        self.continuing.remove(&key_of(session_id));
        if self.parent_of(session_id).is_some() {
            return self.end_subagent(session_id);
        }
        let key = key_of(session_id);
        if self.idle_sessions.contains(&key) {
            return Vec::new();
        }
        remember(&mut self.idle_sessions, key);
        vec![Value::Object(self.make(session_id, "done"))]
    }

    /// An event of a session that starts work: `kind` with the fields that `fill` sets.
    fn work(&mut self, session_id: &Value, kind: &str, fill: impl FnOnce(Object) -> Object) -> Vec<Value> {
        let mut events = self.wake(session_id);
        let e = fill(self.make(session_id, kind));
        events.push(Value::Object(e));
        events
    }

    fn start_tool(
        &mut self,
        session_id: &Value,
        key: &Value,
        tool: Option<&Value>,
        input: Option<&Value>,
    ) -> Vec<Value> {
        if self.started_tools.contains(&key_of(key)) {
            return Vec::new();
        }
        remember(&mut self.started_tools, key_of(key));
        if self.open_tools.len() >= MAX_REMEMBERED {
            self.open_tools.clear();
        }
        self.open_tools.insert(
            key_of(key),
            OpenTool {
                session: session_id.clone(),
                tool: tool.cloned(),
            },
        );
        let category = category_for(FRAMEWORK, tool.and_then(Value::as_str));
        self.work(session_id, "tool_start", |e| {
            let e = with(e, "id", Some(key.clone()));
            let e = with(e, "tool", tool.cloned());
            let e = with_str(e, "category", Some(category));
            with_text(e, "target", describe_target(input))
        })
    }

    fn end_tool(
        &mut self,
        session_id: &Value,
        key: &Value,
        tool: Option<Value>,
        error: Option<Option<&str>>,
    ) -> Vec<Value> {
        if self.ended_tools.contains(&key_of(key)) {
            return Vec::new();
        }
        remember(&mut self.ended_tools, key_of(key));
        self.open_tools.remove(&key_of(key));
        let mut e = self.make(session_id, "tool_end");
        e = with(e, "id", Some(key.clone()));
        e = with(e, "tool", tool);
        e = with(e, "ok", Some(Value::Bool(error.is_none())));
        e = with_str(e, "error", error.flatten());
        vec![Value::Object(e)]
    }

    /// The end of a call of the event runtime. A call that never started is ignored.
    fn end_next_tool(&mut self, key: Option<&Value>, error: Option<Option<&str>>) -> Vec<Value> {
        let Some(key) = key.filter(|k| truthy(Some(k))) else {
            return Vec::new();
        };
        let Some(open) = self.open_tools.remove(&key_of(key)) else {
            return Vec::new();
        };
        self.end_tool(&open.session, key, open.tool, error)
    }

    fn map_tool_part(&mut self, part: &Value) -> Vec<Value> {
        let session_id = get(part, "sessionID");
        let key = non_nullish(get(part, "callID")).or_else(|| get(part, "id"));
        let state = get(part, "state");
        let status = state.and_then(|st| get(st, "status")).and_then(Value::as_str);
        if !truthy(session_id) || !truthy(key) || !truthy(get(part, "tool")) {
            return Vec::new();
        }
        let (session_id, key) = (session_id.unwrap().clone(), key.unwrap().clone());
        let tool = get(part, "tool");
        let input = state.and_then(|st| get(st, "input"));

        match status {
            // 'pending' is skipped: its input is usually still empty.
            Some("running") => self.start_tool(&session_id, &key, tool, input),
            Some(done @ ("completed" | "error")) => {
                if self.ended_tools.contains(&key_of(&key)) {
                    return Vec::new();
                }
                let mut events = self.start_tool(&session_id, &key, tool, input);
                let error = (done == "error").then(|| non_empty_str(state.and_then(|st| get(st, "error"))));
                events.extend(self.end_tool(&session_id, &key, tool.cloned(), error));
                events
            }
            _ => Vec::new(),
        }
    }

    /// `thinking` once per id (a user message, a reasoning part or block).
    fn think_once(
        &mut self,
        session_id: Option<&Value>,
        id: Option<&Value>,
        seen: fn(&mut Self) -> &mut HashSet<String>,
    ) -> Vec<Value> {
        if !truthy(session_id) || !truthy(id) {
            return Vec::new();
        }
        let id = key_of(id.unwrap());
        if seen(self).contains(&id) {
            return Vec::new();
        }
        remember(seen(self), id);
        self.work(&session_id.unwrap().clone(), "thinking", |e| e)
    }

    fn error(&mut self, session_id: &Value, message: Option<&str>) -> Vec<Value> {
        let e = with_str(self.make(session_id, "error"), "message", message);
        vec![Value::Object(e)]
    }

    pub fn from_event(&mut self, event: &Value) -> Vec<Value> {
        if !event.is_object() {
            return Vec::new();
        }
        let empty = Value::Object(Default::default());
        let props = non_nullish(get(event, "properties")).unwrap_or(&empty);
        let session = get(props, "sessionID").filter(|id| truthy(Some(id))).cloned();
        let Some(kind) = get(event, "type").and_then(Value::as_str) else {
            return Vec::new();
        };

        match (kind, session) {
            ("session.created" | "session.updated", _) => self.register(get(props, "info")),

            ("session.deleted", _) => {
                let Some(id) = get(props, "info")
                    .and_then(|i| get(i, "id"))
                    .filter(|id| truthy(Some(id)))
                else {
                    return Vec::new();
                };
                let id = id.clone();
                let events = self.end_subagent(&id);
                let key = key_of(&id);
                self.sessions.remove(&key);
                self.idle_sessions.remove(&key);
                self.continuing.remove(&key);
                events
            }

            ("session.error", Some(id)) => {
                let name = get(props, "error").and_then(|e| get(e, "name"));
                self.error(&id, non_empty_str(name))
            }

            // The message runtime.
            ("session.status", Some(id)) => {
                let status = get(props, "status");
                match status.and_then(|st| get(st, "type")).and_then(Value::as_str) {
                    Some("busy") => self.wake(&id),
                    Some("idle") => self.finish_turn(&id),
                    Some("retry") => {
                        let attempt = status.and_then(|st| get(st, "attempt"));
                        self.error(&id, Some(&format!("retry {}", to_js_string(attempt))))
                    }
                    _ => Vec::new(),
                }
            }

            ("session.idle", Some(id)) => self.finish_turn(&id),

            ("message.updated", _) => {
                let Some(info) = get(props, "info") else {
                    return Vec::new();
                };
                if get(info, "role").and_then(Value::as_str) != Some("user") {
                    return Vec::new();
                }
                self.think_once(get(info, "sessionID"), get(info, "id"), |a| &mut a.user_messages)
            }

            ("message.part.updated", _) => {
                let Some(part) = get(props, "part").filter(|p| truthy(Some(p))) else {
                    return Vec::new();
                };
                match get(part, "type").and_then(Value::as_str) {
                    Some("tool") => self.map_tool_part(part),
                    Some("reasoning") if !truthy(get(part, "time").and_then(|t| get(t, "end"))) => {
                        self.think_once(get(part, "sessionID"), get(part, "id"), |a| &mut a.thinking_parts)
                    }
                    _ => Vec::new(),
                }
            }

            ("permission.asked" | "permission.v2.asked", Some(id)) => {
                let what = non_empty_str(get(props, "permission")).or_else(|| non_empty_str(get(props, "action")));
                self.work(&id, "waiting_permission", |e| {
                    let e = with_str(e, "tool", what);
                    with_str(e, "message", what)
                })
            }

            // The event runtime.
            ("session.next.prompted", Some(id)) => {
                self.think_once(Some(&id), get(props, "messageID"), |a| &mut a.user_messages)
            }

            ("session.next.reasoning.started", Some(id)) => {
                self.think_once(Some(&id), get(props, "reasoningID"), |a| &mut a.thinking_parts)
            }

            ("session.next.tool.called", Some(id)) => {
                let Some(key) = get(props, "callID").filter(|k| truthy(Some(k))) else {
                    return Vec::new();
                };
                let executed = get(props, "provider").and_then(|p| get(p, "executed")) == Some(&Value::Bool(true));
                if !executed {
                    remember(&mut self.continuing, key_of(&id));
                }
                let tool = get(props, "tool").filter(|t| truthy(Some(t)));
                self.start_tool(&id, &key.clone(), tool, get(props, "input"))
            }

            ("session.next.tool.success", Some(_)) => self.end_next_tool(get(props, "callID"), None),

            ("session.next.tool.failed", Some(_)) => {
                let message = get(props, "error").and_then(|e| get(e, "message"));
                self.end_next_tool(get(props, "callID"), Some(non_empty_str(message)))
            }

            ("session.next.shell.started", Some(id)) => {
                let Some(key) = get(props, "callID").filter(|k| truthy(Some(k))) else {
                    return Vec::new();
                };
                let input = get(props, "command").map(|c| serde_json::json!({ "command": c }));
                self.start_tool(&id, &key.clone(), Some(&s("bash")), input.as_ref())
            }

            ("session.next.shell.ended", Some(_)) => self.end_next_tool(get(props, "callID"), None),

            ("session.next.step.ended", Some(id)) => {
                if self.continuing.remove(&key_of(&id)) {
                    return Vec::new();
                }
                self.finish_turn(&id)
            }

            ("session.next.step.failed", Some(id)) => {
                let mut events = self.error(&id, Some("step failed"));
                events.extend(self.finish_turn(&id));
                events
            }

            ("session.next.retried", Some(id)) => {
                let attempt = get(props, "attempt");
                self.error(&id, Some(&format!("retry {}", to_js_string(attempt))))
            }

            _ => Vec::new(),
        }
    }

    /// The adapter for `POST /hook/opencode`. The payload is `{ event }` or a bare event.
    pub fn from_payload(&mut self, payload: &Value) -> Vec<Value> {
        if !payload.is_object() {
            return Vec::new();
        }
        let event = non_nullish(get(payload, "event")).unwrap_or(payload);
        self.from_event(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{normalize_event, validate_event};
    use serde_json::json;

    const MESSAGE_RUNTIME: &str = include_str!("../../../schema/examples/opencode-events.jsonl");
    const EVENT_RUNTIME: &str = include_str!("../../../schema/examples/opencode-next-events.jsonl");

    fn summarize(e: &Value) -> String {
        match e["type"].as_str().unwrap() {
            "tool_start" => format!(
                "tool_start:{}:{}",
                e["category"].as_str().unwrap(),
                e.get("target").and_then(Value::as_str).unwrap_or("")
            ),
            "tool_end" => {
                if e["ok"] == false {
                    "tool_end(fail)".to_string()
                } else {
                    "tool_end".to_string()
                }
            }
            other => other.to_string(),
        }
    }

    fn parse(text: &str) -> Vec<Value> {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn run_with(adapter: &mut OpenCodeAdapter, events: &[Value]) -> Vec<Value> {
        events
            .iter()
            .flat_map(|event| adapter.from_payload(&json!({"event": event})))
            .collect()
    }

    fn run(events: &[Value]) -> Vec<Value> {
        run_with(&mut OpenCodeAdapter::new(), events)
    }

    fn kinds(events: &[Value]) -> Vec<String> {
        events.iter().map(summarize).collect()
    }

    fn assert_valid(events: &[Value]) {
        for e in events {
            assert!(validate_event(&normalize_event(e, false)).is_empty(), "{e}");
        }
    }

    const MESSAGE_EXPECTED: [&str; 18] = [
        "session_start",
        "thinking", // the user message (the repeated update is ignored)
        "thinking", // the reasoning part
        "tool_start:read:app.py",
        "tool_end",
        "tool_start:exec:pytest -q",
        "tool_end(fail)",
        "tool_start:delegate:Investigate failure",
        "subagent_start", // the child session is created
        "thinking",       // the prompt of the child session
        "tool_start:search:fixture",
        "tool_end",
        "subagent_end", // the child session goes idle (status idle, then session.idle)
        "tool_end",     // the task tool completes
        "tool_start:exec:rm -rf build",
        "waiting_permission",
        "tool_end",
        "done", // the root session goes idle once, although two events say so
    ];

    const EVENT_EXPECTED: [&str; 16] = [
        "session_start",
        "thinking", // prompted (admitted is not the start of a turn)
        "thinking", // reasoning started
        "tool_start:read:app.py",
        "tool_end",
        "tool_start:exec:pytest -q",
        "tool_end(fail)",
        "error", // retried
        "tool_start:write:app.py",
        "waiting_permission",
        "tool_end",
        "tool_start:web:pytest fixtures", // run by the provider
        "tool_end",
        "done",                       // the third step called no local tool
        "tool_start:exec:git status", // a shell command typed by the user
        "tool_end",
    ];

    #[test]
    fn the_message_runtime_maps_to_the_expected_events_and_every_event_is_valid() {
        let out = run(&parse(MESSAGE_RUNTIME));
        assert_eq!(kinds(&out), MESSAGE_EXPECTED);
        assert_valid(&out);
        assert!(
            out.iter()
                .all(|e| e["framework"] == "opencode" && e["session"] == "ses_root")
        );
    }

    #[test]
    fn the_event_runtime_maps_to_the_expected_events_and_every_event_is_valid() {
        let out = run(&parse(EVENT_RUNTIME));
        assert_eq!(kinds(&out), EVENT_EXPECTED);
        assert_valid(&out);
        assert!(out.iter().all(|e| e["session"] == "ses_next" && e["agent"] == "main"));
        let failed = out.iter().find(|e| e["ok"] == false).unwrap();
        assert_eq!((&failed["id"], &failed["tool"]), (&json!("call_2"), &json!("bash")));
        assert_eq!(failed["error"], "exit code 1");
        let retry = out.iter().find(|e| e["type"] == "error").unwrap();
        assert_eq!(retry["message"], "retry 1");
        let ends: Vec<_> = out
            .iter()
            .filter(|e| e["type"] == "tool_end")
            .map(|e| &e["tool"])
            .collect();
        assert_eq!(
            ends,
            [
                &json!("read"),
                &json!("bash"),
                &json!("edit"),
                &json!("websearch"),
                &json!("bash")
            ]
        );
    }

    #[test]
    fn subagent_activity_is_reported_under_the_root_with_the_child_as_agent() {
        let out = run(&parse(MESSAGE_RUNTIME));
        let start = out.iter().find(|e| e["type"] == "subagent_start").unwrap();
        let end = out.iter().find(|e| e["type"] == "subagent_end").unwrap();
        let child: Vec<_> = out.iter().filter(|e| e["agent"] == "ses_child").collect();
        assert_eq!((&start["id"], &start["agent"]), (&json!("ses_child"), &json!("main")));
        assert_eq!(end["id"], "ses_child");
        let kinds: Vec<_> = child.iter().map(|e| e["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["thinking", "tool_start", "tool_end"]);
        assert!(out.iter().filter(|e| e["agent"] == "main").count() > child.len());
    }

    #[test]
    fn a_failed_tool_part_carries_its_error_text() {
        let out = run(&parse(MESSAGE_RUNTIME));
        let failed = out
            .iter()
            .find(|e| e["type"] == "tool_end" && e["ok"] == false)
            .unwrap();
        assert_eq!(failed["id"], "call_2");
        assert_eq!(failed["error"], "exit code 1");
    }

    #[test]
    fn a_permission_says_only_what_kind_it_is() {
        let message = run(&parse(MESSAGE_RUNTIME));
        let event = run(&parse(EVENT_RUNTIME));
        let wait = |out: &[Value]| out.iter().find(|e| e["type"] == "waiting_permission").cloned().unwrap();
        let (a, b) = (wait(&message), wait(&event));
        assert_eq!((&a["tool"], &a["message"]), (&json!("bash"), &json!("bash")));
        assert_eq!((&b["tool"], &b["message"]), (&json!("edit"), &json!("edit")));
        assert!(!a.to_string().contains("rm -rf"), "the patterns are not used");
    }

    #[test]
    fn a_tool_first_seen_as_completed_still_starts_and_ends_and_repeats_are_ignored() {
        let part = |status: &str| {
            json!({"type": "message.part.updated", "properties": {"sessionID": "s", "part": {
                "type": "tool", "id": "p", "sessionID": "s", "callID": "c", "tool": "read",
                "state": {"status": status, "input": {"filePath": "/a/b.txt"}}}}})
        };
        let out = run(&[part("completed"), part("completed"), part("running")]);
        assert_eq!(kinds(&out), ["tool_start:read:b.txt", "tool_end"]);
    }

    #[test]
    fn event_runtime_tool_ends_without_a_start_are_ignored() {
        let out = run(&[
            json!({"type": "session.next.tool.success", "properties": {"sessionID": "s", "callID": "x"}}),
            json!({"type": "session.next.tool.failed", "properties": {"sessionID": "s", "callID": "y", "error": {"message": "no"}}}),
            json!({"type": "session.next.shell.ended", "properties": {"sessionID": "s", "callID": "z"}}),
        ]);
        assert!(out.is_empty());
    }

    #[test]
    fn a_step_with_only_provider_tools_ends_the_turn_and_a_failed_step_ends_it_once() {
        let mut adapter = OpenCodeAdapter::new();
        let step = |props: Value| json!({"type": "session.next.step.ended", "properties": props});
        let called = |id: &str, executed: bool| {
            json!({"type": "session.next.tool.called", "properties": {
                "sessionID": "s", "callID": id, "tool": "websearch", "input": {}, "provider": {"executed": executed}}})
        };
        let out = run_with(
            &mut adapter,
            &[
                called("a", true),
                step(json!({"sessionID": "s", "finish": "tool-calls"})),
            ],
        );
        assert_eq!(kinds(&out), ["tool_start:web:", "done"]);
        let failed = json!({"type": "session.next.step.failed", "properties": {"sessionID": "s", "error": {"type": "unknown", "message": "secret provider text"}}});
        let out = run_with(
            &mut adapter,
            &[
                called("b", false),
                failed,
                step(json!({"sessionID": "s", "finish": "error"})),
            ],
        );
        assert_eq!(kinds(&out), ["tool_start:web:", "error", "done"]);
        assert_eq!(out[1]["message"], "step failed");
    }

    #[test]
    fn errors_retries_deletion_and_noise() {
        let mut adapter = OpenCodeAdapter::new();
        let mut one = |event: Value| adapter.from_event(&event);
        assert_eq!(
            one(json!({"type": "session.error", "properties": {"sessionID": "s", "error": {"name": "APIError"}}}))[0]["message"],
            "APIError"
        );
        assert!(one(json!({"type": "session.error", "properties": {"error": {"name": "UnknownError"}}})).is_empty());
        assert_eq!(
            one(
                json!({"type": "session.status", "properties": {"sessionID": "s", "status": {"type": "retry", "attempt": 2}}})
            )[0]["message"],
            "retry 2"
        );
        assert!(
            one(json!({"type": "session.status", "properties": {"sessionID": "s", "status": {"type": "busy"}}}))
                .is_empty()
        );
        assert!(one(json!({"type": "file.edited", "properties": {}})).is_empty());
        assert!(one(json!({"type": "session.idle", "properties": {}})).is_empty());
        assert!(
            one(json!({"type": "permission.updated", "properties": {"sessionID": "s", "title": "Run rm"}})).is_empty()
        );
        assert!(one(json!(null)).is_empty());
        // A child session deleted while still open ends its subagent exactly once.
        one(json!({"type": "session.created", "properties": {"info": {"id": "root"}}}));
        one(json!({"type": "session.created", "properties": {"info": {"id": "kid", "parentID": "root"}}}));
        let gone = one(json!({"type": "session.deleted", "properties": {"info": {"id": "kid"}}}));
        let pairs: Vec<_> = gone.iter().map(|e| (e["type"].clone(), e["id"].clone())).collect();
        assert_eq!(pairs, [(json!("subagent_end"), json!("kid"))]);
        // The deleted child is unknown now, so an idle event for it is a root "done".
        let idle = one(json!({"type": "session.idle", "properties": {"sessionID": "kid"}}));
        assert_eq!(kinds(&idle), ["done"]);
    }

    #[test]
    fn a_bare_event_is_accepted_too() {
        let mut adapter = OpenCodeAdapter::new();
        let out = adapter.from_payload(&json!({"type": "session.idle", "properties": {"sessionID": "s"}}));
        assert_eq!(out[0]["type"], "done");
        assert!(adapter.from_payload(&json!(null)).is_empty());
        assert!(adapter.from_payload(&json!(5)).is_empty());
    }

    #[test]
    fn a_turn_ends_once_and_the_next_turn_ends_again() {
        let mut adapter = OpenCodeAdapter::new();
        let status =
            |kind: &str| json!({"type": "session.status", "properties": {"sessionID": "s", "status": {"type": kind}}});
        let idle = json!({"type": "session.idle", "properties": {"sessionID": "s"}});
        let user = |id: &str| json!({"type": "message.updated", "properties": {"info": {"id": id, "sessionID": "s", "role": "user"}}});
        let turn = |adapter: &mut OpenCodeAdapter, id: &str| {
            kinds(&run_with(
                adapter,
                &[status("busy"), user(id), status("idle"), idle.clone()],
            ))
        };
        assert_eq!(turn(&mut adapter, "m1"), ["thinking", "done"]);
        assert_eq!(turn(&mut adapter, "m2"), ["thinking", "done"]);
        // A turn without a user message (busy is enough) also ends again.
        assert_eq!(
            kinds(&run_with(&mut adapter, &[status("busy"), status("idle")])),
            ["done"]
        );
    }

    #[test]
    fn a_resumed_child_session_starts_its_subagent_again() {
        let mut adapter = OpenCodeAdapter::new();
        let created = |id: &str, parent: Option<&str>| {
            let mut info = json!({"id": id});
            if let Some(parent) = parent {
                info["parentID"] = json!(parent);
            }
            json!({"type": "session.created", "properties": {"info": info}})
        };
        let user = |id: &str| json!({"type": "message.updated", "properties": {"info": {"id": id, "sessionID": "kid", "role": "user"}}});
        let idle = json!({"type": "session.idle", "properties": {"sessionID": "kid"}});
        let first = run_with(
            &mut adapter,
            &[
                created("root", None),
                created("kid", Some("root")),
                user("m1"),
                idle.clone(),
            ],
        );
        assert_eq!(
            kinds(&first),
            ["session_start", "subagent_start", "thinking", "subagent_end"]
        );
        // The task tool resumes the same child session (task_id).
        let again = run_with(&mut adapter, &[user("m2"), idle.clone(), idle]);
        assert_eq!(kinds(&again), ["subagent_start", "thinking", "subagent_end"]);
        assert_eq!(
            (&again[0]["agent"], &again[1]["agent"]),
            (&json!("main"), &json!("kid"))
        );
    }

    #[test]
    fn user_messages_and_reasoning_parts_count_once() {
        let mut adapter = OpenCodeAdapter::new();
        let user =
            json!({"type": "message.updated", "properties": {"info": {"id": "m", "sessionID": "s", "role": "user"}}});
        assert_eq!(adapter.from_event(&user).len(), 1);
        assert!(adapter.from_event(&user).is_empty());
        let assistant = json!({"type": "message.updated", "properties": {"info": {"id": "a", "sessionID": "s", "role": "assistant"}}});
        assert!(adapter.from_event(&assistant).is_empty());
        let reasoning = |end: bool| {
            let mut part = json!({"type": "reasoning", "id": "r", "sessionID": "s"});
            if end {
                part["time"] = json!({"end": 5});
            }
            json!({"type": "message.part.updated", "properties": {"part": part}})
        };
        assert!(adapter.from_event(&reasoning(true)).is_empty());
        assert_eq!(adapter.from_event(&reasoning(false)).len(), 1);
        assert!(adapter.from_event(&reasoning(false)).is_empty());
        let next =
            json!({"type": "session.next.reasoning.started", "properties": {"sessionID": "s", "reasoningID": "n"}});
        assert_eq!(adapter.from_event(&next).len(), 1);
        assert!(adapter.from_event(&next).is_empty());
    }

    #[test]
    fn remembered_ids_are_cleared_when_the_set_is_full() {
        let mut set = HashSet::new();
        for i in 0..MAX_REMEMBERED {
            remember(&mut set, i.to_string());
        }
        assert_eq!(set.len(), MAX_REMEMBERED);
        remember(&mut set, "new".into());
        assert_eq!(set.len(), 1);
    }
}
