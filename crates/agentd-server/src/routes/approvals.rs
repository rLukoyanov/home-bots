use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;

use agentd_core::Approval;
use agentd_engine::PermissionReply;

use crate::error::ApiError;
use crate::events::ThreadEvent;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct Decision {
    pub allow: bool,
    /// Optional explicit option from the engine's list; when absent the matching
    /// allow/reject option is chosen, or the request is cancelled.
    pub option_id: Option<String>,
}

pub async fn decide(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<Decision>) -> Result<Json<Approval>, ApiError> {
    let approval = state.store.get_approval(id)?.ok_or_else(|| ApiError::not_found("approval not found"))?;
    if approval.status != "pending" {
        return Err(ApiError::conflict("approval was already decided"));
    }
    let pending = state.pending.lock().await.remove(&id).ok_or_else(|| ApiError::conflict("approval is no longer waiting"))?;
    let engine = state.engines.lock().await.get(&pending.thread_id).cloned().ok_or_else(|| ApiError::conflict("engine is no longer running"))?;

    engine
        .client
        .answer_permission(
            PermissionReply { request_id: pending.request_id, option_id: body.option_id },
            &pending.options,
            body.allow,
        )
        .await
        .map_err(|e| ApiError::internal(format!("could not deliver decision: {e}")))?;

    let status = if body.allow { "allowed" } else { "denied" };
    let updated = state.store.decide_approval(id, status)?;
    state
        .broadcast(pending.thread_id, ThreadEvent::ApprovalDecided { thread_id: pending.thread_id, approval: updated.clone() })
        .await;
    Ok(Json(updated))
}
