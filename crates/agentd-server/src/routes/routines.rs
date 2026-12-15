use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;

use agentd_core::{Routine, RoutineRun};

use crate::error::ApiError;
use crate::scheduler::{self, next_run};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct CreateRoutine {
    pub agent_id: i64,
    pub name: String,
    pub prompt: String,
    pub cron_expr: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRoutine {
    pub name: Option<String>,
    pub prompt: Option<String>,
    pub cron_expr: Option<String>,
    pub enabled: Option<bool>,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Routine>>, ApiError> {
    Ok(Json(state.store.list_routines()?))
}

pub async fn create(State(state): State<AppState>, Json(body): Json<CreateRoutine>) -> Result<(StatusCode, Json<Routine>), ApiError> {
    if state.store.get_agent(body.agent_id)?.is_none() {
        return Err(ApiError::not_found("agent not found"));
    }
    if body.name.trim().is_empty() || body.prompt.trim().is_empty() {
        return Err(ApiError::bad_request("name and prompt are required"));
    }
    scheduler::validate_cron(&body.cron_expr).map_err(ApiError::bad_request)?;
    let next = if body.enabled { next_run(&body.cron_expr, Utc::now()) } else { None };
    let routine = state.store.create_routine(body.agent_id, body.name.trim(), body.prompt.trim(), body.cron_expr.trim(), body.enabled, next.as_deref())?;
    Ok((StatusCode::CREATED, Json(routine)))
}

pub async fn update(State(state): State<AppState>, Path(id): Path<i64>, Json(patch): Json<UpdateRoutine>) -> Result<Json<Routine>, ApiError> {
    let existing = state.store.get_routine(id)?.ok_or_else(|| ApiError::not_found("routine not found"))?;
    let cron_expr = patch.cron_expr.clone().unwrap_or_else(|| existing.cron_expr.clone());
    scheduler::validate_cron(&cron_expr).map_err(ApiError::bad_request)?;
    let enabled = patch.enabled.unwrap_or(existing.enabled);
    let next = if enabled { next_run(&cron_expr, Utc::now()) } else { None };
    let routine = state.store.update_routine(id, patch.name, patch.prompt, patch.cron_expr, patch.enabled, Some(next))?;
    Ok(Json(routine))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    if state.store.delete_routine(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("routine not found"))
    }
}

pub async fn run_now(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    let routine = state.store.get_routine(id)?.ok_or_else(|| ApiError::not_found("routine not found"))?;
    tokio::spawn(async move {
        if let Err(e) = scheduler::execute_routine(state, routine).await {
            tracing::error!(error = %e.message, "manual routine run failed");
        }
    });
    Ok(StatusCode::ACCEPTED)
}

pub async fn runs(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Vec<RoutineRun>>, ApiError> {
    if state.store.get_routine(id)?.is_none() {
        return Err(ApiError::not_found("routine not found"));
    }
    Ok(Json(state.store.list_routine_runs(id)?))
}
