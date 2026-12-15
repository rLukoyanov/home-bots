use serde::Serialize;

use agentd_core::{Approval, Message};

/// One live update on a thread, sent over SSE to every connected client.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ThreadEvent {
    TurnStarted { thread_id: i64, turn_id: String },
    Text { thread_id: i64, delta: String },
    Thought { thread_id: i64, delta: String },
    Tool { thread_id: i64, tool_call_id: String, title: String, status: String },
    Approval { thread_id: i64, approval: Approval },
    ApprovalDecided { thread_id: i64, approval: Approval },
    Done { thread_id: i64, turn_id: String, stop_reason: String, message: Option<Message> },
    Error { thread_id: i64, turn_id: String, error: String },
}
