//! Client for `opencode acp` (Agent Client Protocol over JSON-RPC on stdio).
//!
//! Flow per conversation: `initialize` once, then `session/new`, optionally
//! `session/set_config_option` for the model, then `session/prompt` per turn.
//! The agent streams `session/update` notifications and may send
//! `session/request_permission`, which we surface as [`Event::Permission`] and
//! answer through [`PermissionReply`].

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, Mutex};

use crate::env::{engine_env, permission_json};

pub const PROTOCOL_VERSION: u64 = 1;

/// What the engine reports while a turn runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Visible answer text (`agent_message_chunk`).
    Text(String),
    /// Reasoning text (`agent_thought_chunk`). Kept apart so the UI can hide it.
    Thought(String),
    /// A tool call started or changed (`tool_call` / `tool_call_update`).
    Tool { id: String, title: String, status: String },
    /// The engine asks before doing something. Answer with [`Client::answer_permission`].
    Permission { request_id: Value, title: String, options: Vec<PermissionOption> },
    /// The turn ended (`session/prompt` returned).
    Done { stop_reason: String },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    pub kind: String,
}

/// Parsed form of one line from the engine's stdout.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    Response { id: u64, result: Option<Value>, error: Option<Value> },
    Update { session_id: String, update: Value },
    PermissionRequest { request_id: Value, params: Value },
    Other,
}

pub fn parse_line(line: &str) -> Result<Incoming> {
    let v: Value = serde_json::from_str(line).context("engine sent invalid JSON")?;
    let method = v.get("method").and_then(Value::as_str);
    match (method, v.get("id")) {
        (Some("session/update"), _) => {
            let p = v.get("params").cloned().unwrap_or(Value::Null);
            let session_id = p.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_string();
            Ok(Incoming::Update { session_id, update: p.get("update").cloned().unwrap_or(Value::Null) })
        }
        (Some("session/request_permission"), Some(id)) => Ok(Incoming::PermissionRequest {
            request_id: id.clone(),
            params: v.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let id = id.as_u64().ok_or_else(|| anyhow!("response id is not a number"))?;
            Ok(Incoming::Response { id, result: v.get("result").cloned(), error: v.get("error").cloned() })
        }
        _ => Ok(Incoming::Other),
    }
}

/// Turns one `session/update` payload into zero or one events.
pub fn update_to_event(update: &Value) -> Option<Event> {
    let kind = update.get("sessionUpdate")?.as_str()?;
    let text = || update.pointer("/content/text").and_then(Value::as_str).unwrap_or_default().to_string();
    match kind {
        "agent_message_chunk" => Some(Event::Text(text())),
        "agent_thought_chunk" => Some(Event::Thought(text())),
        "tool_call" | "tool_call_update" => Some(Event::Tool {
            id: update.get("toolCallId").and_then(Value::as_str).unwrap_or_default().to_string(),
            title: update.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            status: update.get("status").and_then(Value::as_str).unwrap_or_default().to_string(),
        }),
        _ => None,
    }
}

pub fn permission_event(request_id: Value, params: &Value) -> Event {
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| PermissionOption {
                    option_id: o.get("optionId").and_then(Value::as_str).unwrap_or_default().to_string(),
                    name: o.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or_default().to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    let title = params
        .pointer("/toolCall/title")
        .and_then(Value::as_str)
        .unwrap_or("The agent asks permission")
        .to_string();
    Event::Permission { request_id, title, options }
}

/// Picks the option to send for "allow" or "deny". Never guesses: returns `None`
/// when the engine did not offer a matching kind.
pub fn choose_option(options: &[PermissionOption], allow: bool) -> Option<&PermissionOption> {
    let wanted: &[&str] = if allow { &["allow_once", "allow_always"] } else { &["reject_once", "reject_always"] };
    wanted.iter().find_map(|k| options.iter().find(|o| o.kind == *k))
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

pub struct Client {
    stdin: Mutex<ChildStdin>,
    next_id: Mutex<u64>,
    pending: Pending,
    child: Mutex<Child>,
    events: mpsc::UnboundedSender<(String, Event)>,
}

pub struct PermissionReply {
    pub request_id: Value,
    pub option_id: Option<String>,
}

impl Client {
    /// Starts `opencode acp` in `cwd` with the allow-listed environment.
    /// Returns the client and the receiver of `(session_id, event)` pairs.
    pub async fn spawn(
        binary: &str,
        cwd: &std::path::Path,
        deny_tools: bool,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<(String, Event)>)> {
        let perm = permission_json(deny_tools);
        let env = engine_env(
            std::env::vars(),
            &[
                ("OPENCODE_PERMISSION", perm.as_str()),
                ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
            ],
        );
        let mut cmd = Command::new(binary);
        cmd.arg("acp")
            .arg("--cwd")
            .arg(cwd)
            .env_clear()
            .envs(&env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = cmd.spawn().with_context(|| format!("could not start {binary} acp"))?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;

        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let client = Arc::new(Self {
            stdin: Mutex::new(stdin),
            next_id: Mutex::new(1),
            pending: pending.clone(),
            child: Mutex::new(child),
            events: ev_tx.clone(),
        });

        tokio::spawn(read_loop(stdout, pending, ev_tx));
        client.request("initialize", json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {}
        }))
        .await?;
        Ok((client, ev_rx))
    }

    async fn send(&self, msg: Value) -> Result<()> {
        let mut line = serde_json::to_vec(&msg)?;
        line.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&line).await?;
        stdin.flush().await?;
        Ok(())
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = {
            let mut n = self.next_id.lock().await;
            let id = *n;
            *n += 1;
            id
        };
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        rx.await.map_err(|_| anyhow!("engine closed before answering {method}"))?
    }

    pub async fn new_session(&self, cwd: &std::path::Path) -> Result<String> {
        let res = self.request("session/new", json!({"cwd": cwd, "mcpServers": []})).await?;
        res.get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow!("session/new returned no sessionId"))
    }

    /// Selects the model and checks the engine confirmed it.
    pub async fn set_model(&self, session_id: &str, model: &str) -> Result<()> {
        let res = self
            .request(
                "session/set_config_option",
                json!({"sessionId": session_id, "configId": "model", "value": model}),
            )
            .await?;
        let confirmed = res
            .get("configOptions")
            .and_then(Value::as_array)
            .and_then(|opts| opts.iter().find(|o| o.get("id") == Some(&json!("model"))))
            .and_then(|o| o.get("currentValue"))
            .and_then(Value::as_str);
        if confirmed != Some(model) {
            bail!("the engine did not confirm model {model}");
        }
        Ok(())
    }

    /// Sends one user message. Events arrive on the receiver from `spawn`;
    /// the returned value is the stop reason (`end_turn`, `cancelled`, ...).
    pub async fn prompt(&self, session_id: &str, text: &str) -> Result<String> {
        let res = self
            .request(
                "session/prompt",
                json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}),
            )
            .await?;
        Ok(res.get("stopReason").and_then(Value::as_str).unwrap_or("unknown").to_string())
    }

    /// Answers a permission request. `allow = false` (or a missing matching
    /// option) sends a rejection, never a silent allow.
    pub async fn answer_permission(&self, reply: PermissionReply, options: &[PermissionOption], allow: bool) -> Result<()> {
        let chosen = match reply.option_id {
            Some(id) => Some(id),
            None => choose_option(options, allow).map(|o| o.option_id.clone()),
        };
        let outcome = match chosen {
            Some(option_id) => json!({"outcome": {"outcome": "selected", "optionId": option_id}}),
            None => json!({"outcome": {"outcome": "cancelled"}}),
        };
        self.send(json!({"jsonrpc": "2.0", "id": reply.request_id, "result": outcome})).await
    }

    pub async fn shutdown(&self) {
        let _ = self.child.lock().await.kill().await;
    }

    pub fn event_sender(&self) -> mpsc::UnboundedSender<(String, Event)> {
        self.events.clone()
    }
}

async fn read_loop(
    stdout: tokio::process::ChildStdout,
    pending: Pending,
    events: mpsc::UnboundedSender<(String, Event)>,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = parse_line(&line) else { continue };
        match msg {
            Incoming::Response { id, result, error } => {
                if let Some(tx) = pending.lock().await.remove(&id) {
                    let out = match error {
                        Some(e) => Err(anyhow!("engine error: {e}")),
                        None => Ok(result.unwrap_or(Value::Null)),
                    };
                    let _ = tx.send(out);
                }
            }
            Incoming::Update { session_id, update } => {
                if let Some(ev) = update_to_event(&update) {
                    let _ = events.send((session_id, ev));
                }
            }
            Incoming::PermissionRequest { request_id, params } => {
                let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_string();
                let _ = events.send((session_id, permission_event(request_id, &params)));
            }
            Incoming::Other => {}
        }
    }
    // The engine closed: fail every request still waiting.
    for (_, tx) in pending.lock().await.drain() {
        let _ = tx.send(Err(anyhow!("engine process exited")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_and_thought_updates() {
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"pong"}}}}"#;
        match parse_line(line).unwrap() {
            Incoming::Update { session_id, update } => {
                assert_eq!(session_id, "s1");
                assert_eq!(update_to_event(&update), Some(Event::Text("pong".into())));
            }
            other => panic!("unexpected {other:?}"),
        }
        let thought = json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hmm"}});
        assert_eq!(update_to_event(&thought), Some(Event::Thought("hmm".into())));
    }

    #[test]
    fn ignores_unknown_update_kinds() {
        let v = json!({"sessionUpdate": "available_commands_update", "availableCommands": []});
        assert_eq!(update_to_event(&v), None);
    }

    #[test]
    fn parses_response_and_error() {
        match parse_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#).unwrap() {
            Incoming::Response { id, result, error } => {
                assert_eq!(id, 3);
                assert_eq!(result.unwrap()["stopReason"], "end_turn");
                assert!(error.is_none());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn permission_request_keeps_options_and_title() {
        let line = r#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"title":"Write notes.txt"},"options":[{"optionId":"once","name":"Allow once","kind":"allow_once"},{"optionId":"no","name":"Reject","kind":"reject_once"}]}}"#;
        let Incoming::PermissionRequest { request_id, params } = parse_line(line).unwrap() else {
            panic!("expected permission request");
        };
        let Event::Permission { title, options, .. } = permission_event(request_id, &params) else {
            panic!("expected permission event");
        };
        assert_eq!(title, "Write notes.txt");
        assert_eq!(choose_option(&options, true).unwrap().option_id, "once");
        assert_eq!(choose_option(&options, false).unwrap().option_id, "no");
    }

    #[test]
    fn never_allows_when_engine_offers_no_allow_option() {
        let only_reject = vec![PermissionOption { option_id: "no".into(), name: "Reject".into(), kind: "reject_once".into() }];
        assert!(choose_option(&only_reject, true).is_none());
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_line("not json").is_err());
    }
}
