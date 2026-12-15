use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;

use agentd_core::{Agent, NewAgent, UpdateAgent, DEFAULT_MODEL};

use crate::error::ApiError;
use crate::state::AppState;

const APPROVAL_MODES: &[&str] = &["ask", "plan"];

fn validate_approval(mode: &str) -> Result<(), ApiError> {
    if APPROVAL_MODES.contains(&mode) {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!("approval_mode must be one of {:?}", APPROVAL_MODES)))
    }
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Agent>>, ApiError> {
    Ok(Json(state.store.list_agents()?))
}

pub async fn create(State(state): State<AppState>, Json(mut body): Json<NewAgent>) -> Result<(StatusCode, Json<Agent>), ApiError> {
    body.name = body.name.trim().to_string();
    if body.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if body.model.trim().is_empty() {
        body.model = DEFAULT_MODEL.to_string();
    }
    validate_approval(&body.approval_mode)?;
    let agent = state.store.create_agent(body)?;
    Ok((StatusCode::CREATED, Json(agent)))
}

pub async fn get(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Agent>, ApiError> {
    state.store.get_agent(id)?.map(Json).ok_or_else(|| ApiError::not_found("agent not found"))
}

pub async fn update(State(state): State<AppState>, Path(id): Path<i64>, Json(patch): Json<UpdateAgent>) -> Result<Json<Agent>, ApiError> {
    if let Some(name) = &patch.name {
        if name.trim().is_empty() {
            return Err(ApiError::bad_request("name cannot be empty"));
        }
    }
    if let Some(mode) = &patch.approval_mode {
        validate_approval(mode)?;
    }
    Ok(Json(state.store.update_agent(id, patch)?))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    if state.store.delete_agent(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("agent not found"))
    }
}
