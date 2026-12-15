pub mod agents;
pub mod approvals;
pub mod notes;
pub mod pairing;
pub mod routines;
pub mod threads;

use std::path::PathBuf;

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::auth;
use crate::state::AppState;

async fn health() -> Json<serde_json::Value> {
    Json(json!({"ok": true}))
}

pub fn router(state: AppState, ui_dir: Option<PathBuf>) -> Router {
    let protected = Router::new()
        .route("/api/agents", get(agents::list).post(agents::create))
        .route("/api/agents/{id}", get(agents::get).put(agents::update).delete(agents::delete))
        .route("/api/threads", get(threads::list).post(threads::create))
        .route("/api/threads/{id}", get(threads::get).delete(threads::delete))
        .route("/api/threads/{id}/messages", post(threads::send_message))
        .route("/api/threads/{id}/events", get(threads::events))
        .route("/api/approvals/{id}/decision", post(approvals::decide))
        .route("/api/notes", get(notes::list).post(notes::create))
        .route("/api/notes/{id}", axum::routing::put(notes::update).delete(notes::delete))
        .route("/api/routines", get(routines::list).post(routines::create))
        .route("/api/routines/{id}", axum::routing::put(routines::update).delete(routines::delete))
        .route("/api/routines/{id}/run", post(routines::run_now))
        .route("/api/routines/{id}/runs", get(routines::runs))
        .route("/api/pairing-codes", post(pairing::create_code))
        .route("/api/devices", get(pairing::list_devices))
        .route("/api/devices/{id}", delete(pairing::revoke_device))
        .route("/api/me", get(pairing::me))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::require_auth));

    let public = Router::new()
        .route("/api/health", get(health))
        .route("/api/pair", post(pairing::pair));

    let app = Router::new()
        .merge(public)
        .merge(protected)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024));

    let app = match ui_dir {
        Some(dir) if dir.is_dir() => {
            let index = dir.join("index.html");
            app.fallback_service(ServeDir::new(&dir).append_index_html_on_directories(true).fallback(ServeFile::new(index)))
        }
        _ => app.fallback(|| async { (StatusCode::NOT_FOUND, "agentd API. UI not built.") }),
    };

    app.layer(CorsLayer::permissive()).with_state(state)
}
