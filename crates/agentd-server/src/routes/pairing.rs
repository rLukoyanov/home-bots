use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use chrono::{SecondsFormat, Utc};
use rand::rngs::OsRng;
use rand::Rng;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use agentd_core::{now_iso, Device};

use crate::auth::sha256_hex;
use crate::error::ApiError;
use crate::state::AppState;

const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_TTL: Duration = Duration::from_secs(300);
const CODE_LEN: usize = 8;

fn random_code() -> String {
    let mut rng = rand::thread_rng();
    (0..CODE_LEN).map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char).collect()
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn server_url(headers: &HeaderMap) -> String {
    if let Ok(url) = std::env::var("AGENTD_PUBLIC_URL") {
        let url = url.trim().trim_end_matches('/');
        if !url.is_empty() {
            return url.to_string();
        }
    }
    match headers.get(axum::http::header::HOST).and_then(|v| v.to_str().ok()) {
        Some(host) if !host.is_empty() => format!("http://{host}"),
        _ => "http://127.0.0.1:8788".to_string(),
    }
}

#[derive(Debug, Serialize)]
pub struct PairingCode {
    pub code: String,
    pub expires_at: String,
    pub server_url: String,
    pub payload: String,
    pub qr_svg: String,
}

pub async fn create_code(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<PairingCode>, ApiError> {
    let code = random_code();
    let expires = Utc::now() + chrono::Duration::from_std(CODE_TTL).unwrap();
    let expires_at = expires.to_rfc3339_opts(SecondsFormat::Secs, true);
    state.store.create_pairing_code(&sha256_hex(&code), &expires_at)?;

    let url = server_url(&headers);
    let payload = format!("agentd://pair?server={}&code={}", percent_encode(&url), percent_encode(&code));
    let qr_svg = qrcode::QrCode::new(payload.as_bytes())
        .map(|qr| qr.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).build())
        .map_err(|e| ApiError::internal(format!("could not build QR code: {e}")))?;

    Ok(Json(PairingCode { code, expires_at, server_url: url, payload, qr_svg }))
}

#[derive(Debug, Deserialize)]
pub struct PairRequest {
    pub code: String,
    pub device_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PairResponse {
    pub token: String,
    pub device: Device,
}

pub async fn pair(State(state): State<AppState>, Json(body): Json<PairRequest>) -> Result<Json<PairResponse>, ApiError> {
    let code = body.code.trim().to_ascii_uppercase();
    let code_hash = sha256_hex(&code);
    if !state.store.consume_pairing_code(&code_hash, &now_iso())? {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "that code is wrong, expired or already used",
        ));
    }
    let name = body.device_name.unwrap_or_else(|| "Phone".to_string());
    let name = name.trim();
    let name = if name.is_empty() { "Phone" } else { name };
    let token = random_token();
    let device = state.store.create_device(name, &sha256_hex(&token))?;
    Ok(Json(PairResponse { token, device }))
}

pub async fn list_devices(State(state): State<AppState>) -> Result<Json<Vec<Device>>, ApiError> {
    Ok(Json(state.store.list_devices()?))
}

pub async fn revoke_device(State(state): State<AppState>, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    if state.store.revoke_device(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("device not found or already revoked"))
    }
}

#[derive(Debug, Serialize)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

pub async fn me() -> Json<ServerInfo> {
    Json(ServerInfo { name: "agentd".into(), version: env!("CARGO_PKG_VERSION").into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_use_unambiguous_alphabet_and_requested_length() {
        let code = random_code();
        assert_eq!(code.len(), CODE_LEN);
        assert!(code.chars().all(|c| CODE_ALPHABET.contains(&(c as u8))));
        assert_ne!(random_code(), random_code());
    }

    #[test]
    fn payload_escapes_query_and_fragment() {
        let encoded = percent_encode("http://192.168.0.3:8787/?x=1&y=2#z");
        assert!(!encoded.contains('?'));
        assert!(!encoded.contains('&'));
        assert!(!encoded.contains('#'));
    }
}
