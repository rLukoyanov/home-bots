use std::convert::Infallible;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::Json;
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use agentd_core::{Approval, Message, Thread};

use crate::engine;
use crate::error::ApiError;
use crate::events::ThreadEvent;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct CreateThread {
    pub agent_id: i64,
    pub title: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SendMessage {
    pub content: String,
}

#[derive(Debug, Serialize)]
pub struct ThreadDetail {
    pub thread: Thread,
    pub messages: Vec<Message>,
    pub pending_approvals: Vec<Approval>,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Thread>>, ApiError> {
    Ok(Json(state.store.list_threads()?))
}

pub async fn create(State(state): State<AppState>, Json(body): Json<CreateThread>) -> Result<(StatusCode, Json<Thread>), ApiError> {
    if state.store.get_agent(body.agent_id)?.is_none() {
        return Err(ApiError::not_found("agent not found"));
    }
    let title = body.title.unwrap_or_else(|| "New conversation".to_string());
    let title = if title.trim().is_empty() { "New conversation".to_string() } else { title.trim().to_string() };
    let thread = state.store.create_thread(body.agent_id, &title)?;
    Ok((StatusCode::CREATED, Json(thread)))
}

pub async fn get(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<ThreadDetail>, ApiError> {
    let thread = state.store.get_thread(id)?.ok_or_else(|| ApiError::not_found("thread not found"))?;
    let messages = state.store.list_messages(id)?;
    let pending_approvals = state.store.list_pending_approvals(id)?;
    Ok(Json(ThreadDetail { thread, messages, pending_approvals }))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    if state.store.delete_thread(id)? {
        if let Some(handle) = state.engines.lock().await.remove(&id) {
            handle.client.shutdown().await;
        }
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("thread not found"))
    }
}

pub async fn send_message(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<SendMessage>) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(ApiError::bad_request("content is required"));
    }
    let turn_id = engine::start_chat_turn(state, id, content).await?;
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({"turn_id": turn_id}))))
}

pub async fn events(State(state): State<AppState>, Path(id): Path<i64>) -> Result<impl IntoResponse, ApiError> {
    if state.store.get_thread(id)?.is_none() {
        return Err(ApiError::not_found("thread not found"));
    }
    let rx = state.channel(id).await.subscribe();
    let stream = sse_stream(rx);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

fn sse_stream(rx: tokio::sync::broadcast::Receiver<ThreadEvent>) -> impl Stream<Item = Result<SseEvent, Infallible>> + Send + 'static {
    futures::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
                    return Some((Ok(SseEvent::default().event("thread").data(data)), rx));
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return None,
            }
        }
    })
}
