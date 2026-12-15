use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::broadcast;
use tokio::sync::Mutex;

use agentd_core::Store;
use agentd_engine::{Client, PermissionOption};

use crate::events::ThreadEvent;

pub struct ActiveTurn {
    pub turn_id: String,
    pub text: String,
}

pub struct PendingPermission {
    pub thread_id: i64,
    pub request_id: Value,
    pub options: Vec<PermissionOption>,
}

pub struct EngineHandle {
    pub client: Arc<Client>,
    pub session_id: String,
    pub model: String,
    pub tx: broadcast::Sender<ThreadEvent>,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub data_dir: Arc<PathBuf>,
    pub opencode_bin: Arc<String>,
    pub engines: Arc<Mutex<HashMap<i64, Arc<EngineHandle>>>>,
    pub turns: Arc<Mutex<HashMap<i64, ActiveTurn>>>,
    pub channels: Arc<Mutex<HashMap<i64, broadcast::Sender<ThreadEvent>>>>,
    pub pending: Arc<Mutex<HashMap<i64, PendingPermission>>>,
}

impl AppState {
    pub fn new(store: Store, data_dir: PathBuf, opencode_bin: String) -> Self {
        Self {
            store: Arc::new(store),
            data_dir: Arc::new(data_dir),
            opencode_bin: Arc::new(opencode_bin),
            engines: Arc::new(Mutex::new(HashMap::new())),
            turns: Arc::new(Mutex::new(HashMap::new())),
            channels: Arc::new(Mutex::new(HashMap::new())),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn channel(&self, thread_id: i64) -> broadcast::Sender<ThreadEvent> {
        let mut channels = self.channels.lock().await;
        channels
            .entry(thread_id)
            .or_insert_with(|| broadcast::channel(512).0)
            .clone()
    }

    pub async fn broadcast(&self, thread_id: i64, event: ThreadEvent) {
        let tx = self.channel(thread_id).await;
        let _ = tx.send(event);
    }
}
