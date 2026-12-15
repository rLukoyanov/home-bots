use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};

use crate::error::ApiError;
use crate::state::AppState;

pub fn sha256_hex(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}

fn bearer_token(req: &Request) -> Option<String> {
    let value = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))?;
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_string())
}

fn query_token(query: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == "token" && !v.is_empty()).then(|| v.to_string())
    })
}

/// Requests from this machine (the Mac's own browser) need no token; everything
/// else needs a paired device's bearer token. The token may also arrive in
/// `?token=` so an EventSource-style stream can authenticate.
pub async fn require_auth(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if addr.ip().is_loopback() {
        return Ok(next.run(req).await);
    }
    let token = bearer_token(&req).or_else(|| req.uri().query().and_then(query_token));
    if let Some(token) = token {
        if state.store.device_token_valid(&sha256_hex(&token))? {
            return Ok(next.run(req).await);
        }
    }
    Err(ApiError::new(StatusCode::UNAUTHORIZED, "authentication required"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_stable() {
        assert_eq!(sha256_hex("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn query_token_found() {
        assert_eq!(query_token("a=1&token=xyz&b=2").as_deref(), Some("xyz"));
        assert_eq!(query_token("token="), None);
        assert_eq!(query_token("a=1"), None);
    }
}
