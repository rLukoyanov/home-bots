use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;

use agentd_core::Note;

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ListNotes {
    pub agent_id: Option<i64>,
    pub q: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateNote {
    pub title: String,
    pub body: String,
    pub agent_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateNote {
    pub title: Option<String>,
    pub body: Option<String>,
    pub agent_id: Option<i64>,
}

pub async fn list(State(state): State<AppState>, Query(q): Query<ListNotes>) -> Result<Json<Vec<Note>>, ApiError> {
    let notes = match q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(query) => state.store.search_notes(query, q.agent_id, 50)?,
        None => state.store.list_notes(q.agent_id)?,
    };
    Ok(Json(notes))
}

pub async fn create(State(state): State<AppState>, Json(body): Json<CreateNote>) -> Result<(StatusCode, Json<Note>), ApiError> {
    let title = body.title.trim();
    let body_text = body.body.trim();
    if title.is_empty() || body_text.is_empty() {
        return Err(ApiError::bad_request("title and body are required"));
    }
    if let Some(aid) = body.agent_id {
        if state.store.get_agent(aid)?.is_none() {
            return Err(ApiError::not_found("agent not found"));
        }
    }
    let note = state.store.create_note(body.agent_id, title, body_text)?;
    Ok((StatusCode::CREATED, Json(note)))
}

pub async fn update(State(state): State<AppState>, Path(id): Path<i64>, Json(patch): Json<UpdateNote>) -> Result<Json<Note>, ApiError> {
    if let Some(t) = &patch.title {
        if t.trim().is_empty() {
            return Err(ApiError::bad_request("title cannot be empty"));
        }
    }
    Ok(Json(state.store.update_note(id, patch.title, patch.body, patch.agent_id.map(Some))?))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    if state.store.delete_note(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("note not found"))
    }
}
