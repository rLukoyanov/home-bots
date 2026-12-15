//! HTTP server for agentd: JSON API, SSE streaming and pairing.

pub mod auth;
pub mod engine;
pub mod error;
pub mod events;
pub mod routes;
pub mod scheduler;
pub mod state;
