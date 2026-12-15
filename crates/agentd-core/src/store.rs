use std::path::Path;
use std::sync::Mutex;

use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::models::*;

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("not found")]
    NotFound,
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

const SCHEMA_VERSION: i64 = 1;

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| StoreError::Db(rusqlite::Error::InvalidPath(e.to_string().into())))?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            migrate(&conn)?;
            conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&conn)
    }

    // ---- agents ----

    pub fn create_agent(&self, new: NewAgent) -> Result<Agent> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO agents (name, title, instructions, model, workspace_dir, approval_mode, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![new.name, new.title, new.instructions, new.model, new.workspace_dir, new.approval_mode, now],
            )?;
            let id = c.last_insert_rowid();
            get_agent(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_agents(&self) -> Result<Vec<Agent>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT id, name, title, instructions, model, workspace_dir, approval_mode, created_at, updated_at FROM agents ORDER BY id")?;
            let rows = stmt.query_map([], |r| {
                Ok(Agent {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    title: r.get(2)?,
                    instructions: r.get(3)?,
                    model: r.get(4)?,
                    workspace_dir: r.get(5)?,
                    approval_mode: r.get(6)?,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    pub fn get_agent(&self, id: i64) -> Result<Option<Agent>> {
        self.with(|c| get_agent(c, id))
    }

    pub fn update_agent(&self, id: i64, patch: UpdateAgent) -> Result<Agent> {
        self.with(|c| {
            let Some(mut a) = get_agent(c, id)? else { return Err(StoreError::NotFound) };
            if let Some(v) = patch.name { a.name = v; }
            if let Some(v) = patch.title { a.title = v; }
            if let Some(v) = patch.instructions { a.instructions = v; }
            if let Some(v) = patch.model { a.model = v; }
            if let Some(v) = patch.workspace_dir { a.workspace_dir = v; }
            if let Some(v) = patch.approval_mode { a.approval_mode = v; }
            a.updated_at = now_iso();
            c.execute(
                "UPDATE agents SET name=?2, title=?3, instructions=?4, model=?5, workspace_dir=?6, approval_mode=?7, updated_at=?8 WHERE id=?1",
                params![a.id, a.name, a.title, a.instructions, a.model, a.workspace_dir, a.approval_mode, a.updated_at],
            )?;
            Ok(a)
        })
    }

    pub fn delete_agent(&self, id: i64) -> Result<bool> {
        self.with(|c| Ok(c.execute("DELETE FROM agents WHERE id=?1", params![id])? > 0))
    }

    // ---- threads ----

    pub fn create_thread(&self, agent_id: i64, title: &str) -> Result<Thread> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO threads (agent_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
                params![agent_id, title, now],
            )?;
            let id = c.last_insert_rowid();
            get_thread(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_threads(&self) -> Result<Vec<Thread>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT t.id, t.agent_id, COALESCE(a.name, ''), t.title, t.created_at, t.updated_at
                 FROM threads t LEFT JOIN agents a ON a.id = t.agent_id ORDER BY t.updated_at DESC, t.id DESC",
            )?;
            let rows = stmt.query_map([], map_thread)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    pub fn get_thread(&self, id: i64) -> Result<Option<Thread>> {
        self.with(|c| get_thread(c, id))
    }

    pub fn delete_thread(&self, id: i64) -> Result<bool> {
        self.with(|c| Ok(c.execute("DELETE FROM threads WHERE id=?1", params![id])? > 0))
    }

    // ---- messages ----

    pub fn add_message(&self, thread_id: i64, role: &str, content: &str) -> Result<Message> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO messages (thread_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![thread_id, role, content, now],
            )?;
            let id = c.last_insert_rowid();
            c.execute("UPDATE threads SET updated_at=?2 WHERE id=?1", params![thread_id, now])?;
            Ok(Message { id, thread_id, role: role.to_string(), content: content.to_string(), created_at: now })
        })
    }

    pub fn list_messages(&self, thread_id: i64) -> Result<Vec<Message>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT id, thread_id, role, content, created_at FROM messages WHERE thread_id=?1 ORDER BY id")?;
            let rows = stmt.query_map(params![thread_id], |r| {
                Ok(Message { id: r.get(0)?, thread_id: r.get(1)?, role: r.get(2)?, content: r.get(3)?, created_at: r.get(4)? })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    // ---- approvals ----

    pub fn create_approval(&self, thread_id: i64, turn_id: &str, title: &str, options_json: &str) -> Result<Approval> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO approvals (thread_id, turn_id, title, options_json, status, created_at) VALUES (?1, ?2, ?3, ?4, 'pending', ?5)",
                params![thread_id, turn_id, title, options_json, now],
            )?;
            let id = c.last_insert_rowid();
            get_approval(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn get_approval(&self, id: i64) -> Result<Option<Approval>> {
        self.with(|c| get_approval(c, id))
    }

    pub fn decide_approval(&self, id: i64, status: &str) -> Result<Approval> {
        self.with(|c| {
            let now = now_iso();
            let changed = c.execute(
                "UPDATE approvals SET status=?2, decided_at=?3 WHERE id=?1 AND status='pending'",
                params![id, status, now],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound);
            }
            get_approval(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_pending_approvals(&self, thread_id: i64) -> Result<Vec<Approval>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, thread_id, turn_id, title, options_json, status, created_at, decided_at
                 FROM approvals WHERE thread_id=?1 AND status='pending' ORDER BY id",
            )?;
            let rows = stmt.query_map(params![thread_id], map_approval)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    // ---- notes ----

    pub fn create_note(&self, agent_id: Option<i64>, title: &str, body: &str) -> Result<Note> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO notes (agent_id, title, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                params![agent_id, title, body, now],
            )?;
            let id = c.last_insert_rowid();
            get_note(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_notes(&self, agent_id: Option<i64>) -> Result<Vec<Note>> {
        self.with(|c| match agent_id {
            None => {
                let mut stmt = c.prepare("SELECT id, agent_id, title, body, created_at, updated_at FROM notes ORDER BY updated_at DESC, id DESC")?;
                let rows = stmt.query_map([], map_note)?;
                rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
            }
            Some(aid) => {
                let mut stmt = c.prepare(
                    "SELECT id, agent_id, title, body, created_at, updated_at FROM notes
                     WHERE agent_id IS NULL OR agent_id=?1 ORDER BY updated_at DESC, id DESC",
                )?;
                let rows = stmt.query_map(params![aid], map_note)?;
                rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
            }
        })
    }

    pub fn get_note(&self, id: i64) -> Result<Option<Note>> {
        self.with(|c| get_note(c, id))
    }

    pub fn update_note(&self, id: i64, title: Option<String>, body: Option<String>, agent_id: Option<Option<i64>>) -> Result<Note> {
        self.with(|c| {
            let Some(mut n) = get_note(c, id)? else { return Err(StoreError::NotFound) };
            if let Some(v) = title { n.title = v; }
            if let Some(v) = body { n.body = v; }
            if let Some(v) = agent_id { n.agent_id = v; }
            n.updated_at = now_iso();
            c.execute(
                "UPDATE notes SET agent_id=?2, title=?3, body=?4, updated_at=?5 WHERE id=?1",
                params![n.id, n.agent_id, n.title, n.body, n.updated_at],
            )?;
            Ok(n)
        })
    }

    pub fn delete_note(&self, id: i64) -> Result<bool> {
        self.with(|c| Ok(c.execute("DELETE FROM notes WHERE id=?1", params![id])? > 0))
    }

    /// Full-text search over notes. Every whitespace-separated word must match.
    pub fn search_notes(&self, query: &str, agent_id: Option<i64>, limit: usize) -> Result<Vec<Note>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let match_expr = terms.join(" AND ");
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT n.id, n.agent_id, n.title, n.body, n.created_at, n.updated_at
                 FROM notes_fts f JOIN notes n ON n.id = f.rowid
                 WHERE notes_fts MATCH ?1 AND (?2 IS NULL OR n.agent_id IS NULL OR n.agent_id = ?2)
                 ORDER BY rank LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![match_expr, agent_id, limit as i64], map_note)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    /// The most recently updated notes visible to an agent, for the prompt.
    pub fn recent_notes(&self, agent_id: i64, limit: usize) -> Result<Vec<Note>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, agent_id, title, body, created_at, updated_at FROM notes
                 WHERE agent_id IS NULL OR agent_id = ?1 ORDER BY updated_at DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![agent_id, limit as i64], map_note)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    // ---- routines ----

    #[allow(clippy::too_many_arguments)]
    pub fn create_routine(&self, agent_id: i64, name: &str, prompt: &str, cron_expr: &str, enabled: bool, next_run_at: Option<&str>) -> Result<Routine> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO routines (agent_id, name, prompt, cron_expr, enabled, next_run_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![agent_id, name, prompt, cron_expr, enabled as i64, next_run_at, now],
            )?;
            let id = c.last_insert_rowid();
            get_routine(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_routines(&self) -> Result<Vec<Routine>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, agent_id, name, prompt, cron_expr, enabled, last_run_at, next_run_at, created_at, updated_at FROM routines ORDER BY id",
            )?;
            let rows = stmt.query_map([], map_routine)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    pub fn get_routine(&self, id: i64) -> Result<Option<Routine>> {
        self.with(|c| get_routine(c, id))
    }

    pub fn delete_routine(&self, id: i64) -> Result<bool> {
        self.with(|c| Ok(c.execute("DELETE FROM routines WHERE id=?1", params![id])? > 0))
    }

    pub fn update_routine(
        &self,
        id: i64,
        name: Option<String>,
        prompt: Option<String>,
        cron_expr: Option<String>,
        enabled: Option<bool>,
        next_run_at: Option<Option<String>>,
    ) -> Result<Routine> {
        self.with(|c| {
            let Some(mut r) = get_routine(c, id)? else { return Err(StoreError::NotFound) };
            if let Some(v) = name { r.name = v; }
            if let Some(v) = prompt { r.prompt = v; }
            if let Some(v) = cron_expr { r.cron_expr = v; }
            if let Some(v) = enabled { r.enabled = v; }
            if let Some(v) = next_run_at { r.next_run_at = v; }
            r.updated_at = now_iso();
            c.execute(
                "UPDATE routines SET name=?2, prompt=?3, cron_expr=?4, enabled=?5, next_run_at=?6, updated_at=?7 WHERE id=?1",
                params![r.id, r.name, r.prompt, r.cron_expr, r.enabled as i64, r.next_run_at, r.updated_at],
            )?;
            Ok(r)
        })
    }

    pub fn set_routine_enabled(&self, id: i64, enabled: bool, next_run_at: Option<&str>) -> Result<Routine> {
        self.with(|c| {
            let now = now_iso();
            let changed = c.execute(
                "UPDATE routines SET enabled=?2, next_run_at=?3, updated_at=?4 WHERE id=?1",
                params![id, enabled as i64, next_run_at, now],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound);
            }
            get_routine(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn due_routines(&self, now: &str) -> Result<Vec<Routine>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, agent_id, name, prompt, cron_expr, enabled, last_run_at, next_run_at, created_at, updated_at
                 FROM routines WHERE enabled=1 AND next_run_at IS NOT NULL AND next_run_at <= ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![now], map_routine)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    pub fn mark_routine_run(&self, id: i64, last_run_at: &str, next_run_at: Option<&str>) -> Result<()> {
        self.with(|c| {
            c.execute(
                "UPDATE routines SET last_run_at=?2, next_run_at=?3, updated_at=?2 WHERE id=?1",
                params![id, last_run_at, next_run_at],
            )?;
            Ok(())
        })
    }

    pub fn start_routine_run(&self, routine_id: i64, thread_id: Option<i64>) -> Result<RoutineRun> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO routine_runs (routine_id, thread_id, status, started_at) VALUES (?1, ?2, 'running', ?3)",
                params![routine_id, thread_id, now],
            )?;
            Ok(RoutineRun {
                id: c.last_insert_rowid(),
                routine_id,
                thread_id,
                status: "running".into(),
                output: String::new(),
                started_at: now,
                finished_at: None,
            })
        })
    }

    pub fn finish_routine_run(&self, id: i64, status: &str, output: &str) -> Result<()> {
        self.with(|c| {
            c.execute(
                "UPDATE routine_runs SET status=?2, output=?3, finished_at=?4 WHERE id=?1",
                params![id, status, output, now_iso()],
            )?;
            Ok(())
        })
    }

    pub fn list_routine_runs(&self, routine_id: i64) -> Result<Vec<RoutineRun>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, routine_id, thread_id, status, output, started_at, finished_at
                 FROM routine_runs WHERE routine_id=?1 ORDER BY id DESC LIMIT 20",
            )?;
            let rows = stmt.query_map(params![routine_id], |r| {
                Ok(RoutineRun {
                    id: r.get(0)?,
                    routine_id: r.get(1)?,
                    thread_id: r.get(2)?,
                    status: r.get(3)?,
                    output: r.get(4)?,
                    started_at: r.get(5)?,
                    finished_at: r.get(6)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    // ---- devices & pairing ----

    pub fn create_pairing_code(&self, code_hash: &str, expires_at: &str) -> Result<()> {
        self.with(|c| {
            c.execute("INSERT INTO pairing_codes (code_hash, expires_at) VALUES (?1, ?2)", params![code_hash, expires_at])?;
            Ok(())
        })
    }

    /// Returns true once, if the code exists, is unused and not expired.
    pub fn consume_pairing_code(&self, code_hash: &str, now: &str) -> Result<bool> {
        self.with(|c| {
            let changed = c.execute(
                "UPDATE pairing_codes SET used_at=?2 WHERE code_hash=?1 AND used_at IS NULL AND expires_at > ?2",
                params![code_hash, now],
            )?;
            Ok(changed == 1)
        })
    }

    pub fn create_device(&self, name: &str, token_hash: &str) -> Result<Device> {
        self.with(|c| {
            let now = now_iso();
            c.execute(
                "INSERT INTO devices (name, token_hash, created_at) VALUES (?1, ?2, ?3)",
                params![name, token_hash, now],
            )?;
            let id = c.last_insert_rowid();
            get_device(c, id)?.ok_or(StoreError::NotFound)
        })
    }

    pub fn list_devices(&self) -> Result<Vec<Device>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT id, name, created_at, last_seen_at, revoked_at FROM devices ORDER BY id")?;
            let rows = stmt.query_map([], map_device)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(StoreError::Db)
        })
    }

    pub fn revoke_device(&self, id: i64) -> Result<bool> {
        self.with(|c| {
            let changed = c.execute("UPDATE devices SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL", params![id, now_iso()])?;
            Ok(changed > 0)
        })
    }

    /// True when the token matches a device that is not revoked. Updates last_seen_at.
    pub fn device_token_valid(&self, token_hash: &str) -> Result<bool> {
        self.with(|c| {
            let now = now_iso();
            let changed = c.execute(
                "UPDATE devices SET last_seen_at=?2 WHERE token_hash=?1 AND revoked_at IS NULL",
                params![token_hash, now],
            )?;
            Ok(changed > 0)
        })
    }

    /// Number of owner browsing sessions? Kept simple: no accounts in the MVP.
    pub fn has_agents(&self) -> Result<bool> {
        self.with(|c| Ok(c.query_row("SELECT COUNT(*) FROM agents", [], |r| r.get::<_, i64>(0))? > 0))
    }
}

fn migrate(c: &Connection) -> Result<()> {
    c.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS agents (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            title TEXT NOT NULL DEFAULT '',
            instructions TEXT NOT NULL DEFAULT '',
            model TEXT NOT NULL,
            workspace_dir TEXT NOT NULL DEFAULT '',
            approval_mode TEXT NOT NULL DEFAULT 'ask',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS threads (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
            title TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
            role TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS approvals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
            turn_id TEXT NOT NULL,
            title TEXT NOT NULL,
            options_json TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            created_at TEXT NOT NULL,
            decided_at TEXT
        );
        CREATE TABLE IF NOT EXISTS notes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            body TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(title, body, content='notes', content_rowid='id');
        CREATE TRIGGER IF NOT EXISTS notes_ai AFTER INSERT ON notes BEGIN
            INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
        END;
        CREATE TRIGGER IF NOT EXISTS notes_ad AFTER DELETE ON notes BEGIN
            INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES('delete', old.id, old.title, old.body);
        END;
        CREATE TRIGGER IF NOT EXISTS notes_au AFTER UPDATE ON notes BEGIN
            INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES('delete', old.id, old.title, old.body);
            INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
        END;
        CREATE TABLE IF NOT EXISTS routines (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            prompt TEXT NOT NULL,
            cron_expr TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 0,
            last_run_at TEXT,
            next_run_at TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS routine_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            routine_id INTEGER NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
            thread_id INTEGER,
            status TEXT NOT NULL,
            output TEXT NOT NULL DEFAULT '',
            started_at TEXT NOT NULL,
            finished_at TEXT
        );
        CREATE TABLE IF NOT EXISTS devices (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            last_seen_at TEXT,
            revoked_at TEXT
        );
        CREATE TABLE IF NOT EXISTS pairing_codes (
            code_hash TEXT PRIMARY KEY,
            expires_at TEXT NOT NULL,
            used_at TEXT
        );
        "#,
    )?;
    Ok(())
}

fn get_agent(c: &Connection, id: i64) -> Result<Option<Agent>> {
    Ok(c.query_row(
        "SELECT id, name, title, instructions, model, workspace_dir, approval_mode, created_at, updated_at FROM agents WHERE id=?1",
        params![id],
        |r| {
            Ok(Agent {
                id: r.get(0)?,
                name: r.get(1)?,
                title: r.get(2)?,
                instructions: r.get(3)?,
                model: r.get(4)?,
                workspace_dir: r.get(5)?,
                approval_mode: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
            })
        },
    )
    .optional()?)
}

fn map_thread(r: &rusqlite::Row<'_>) -> rusqlite::Result<Thread> {
    Ok(Thread {
        id: r.get(0)?,
        agent_id: r.get(1)?,
        agent_name: r.get(2)?,
        title: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

fn get_thread(c: &Connection, id: i64) -> Result<Option<Thread>> {
    Ok(c.query_row(
        "SELECT t.id, t.agent_id, COALESCE(a.name, ''), t.title, t.created_at, t.updated_at
         FROM threads t LEFT JOIN agents a ON a.id = t.agent_id WHERE t.id=?1",
        params![id],
        map_thread,
    )
    .optional()?)
}

fn map_approval(r: &rusqlite::Row<'_>) -> rusqlite::Result<Approval> {
    Ok(Approval {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        turn_id: r.get(2)?,
        title: r.get(3)?,
        options_json: r.get(4)?,
        status: r.get(5)?,
        created_at: r.get(6)?,
        decided_at: r.get(7)?,
    })
}

fn get_approval(c: &Connection, id: i64) -> Result<Option<Approval>> {
    Ok(c.query_row(
        "SELECT id, thread_id, turn_id, title, options_json, status, created_at, decided_at FROM approvals WHERE id=?1",
        params![id],
        map_approval,
    )
    .optional()?)
}

fn map_note(r: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        agent_id: r.get(1)?,
        title: r.get(2)?,
        body: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

fn get_note(c: &Connection, id: i64) -> Result<Option<Note>> {
    Ok(c.query_row(
        "SELECT id, agent_id, title, body, created_at, updated_at FROM notes WHERE id=?1",
        params![id],
        map_note,
    )
    .optional()?)
}

fn map_routine(r: &rusqlite::Row<'_>) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: r.get(0)?,
        agent_id: r.get(1)?,
        name: r.get(2)?,
        prompt: r.get(3)?,
        cron_expr: r.get(4)?,
        enabled: r.get::<_, i64>(5)? != 0,
        last_run_at: r.get(6)?,
        next_run_at: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

fn get_routine(c: &Connection, id: i64) -> Result<Option<Routine>> {
    Ok(c.query_row(
        "SELECT id, agent_id, name, prompt, cron_expr, enabled, last_run_at, next_run_at, created_at, updated_at FROM routines WHERE id=?1",
        params![id],
        map_routine,
    )
    .optional()?)
}

fn map_device(r: &rusqlite::Row<'_>) -> rusqlite::Result<Device> {
    Ok(Device { id: r.get(0)?, name: r.get(1)?, created_at: r.get(2)?, last_seen_at: r.get(3)?, revoked_at: r.get(4)? })
}

fn get_device(c: &Connection, id: i64) -> Result<Option<Device>> {
    Ok(c.query_row("SELECT id, name, created_at, last_seen_at, revoked_at FROM devices WHERE id=?1", params![id], map_device).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn default_agent(s: &Store) -> Agent {
        s.create_agent(NewAgent {
            name: "Ops".into(),
            title: "Briefing".into(),
            instructions: "Be brief".into(),
            model: DEFAULT_MODEL.into(),
            workspace_dir: String::new(),
            approval_mode: "ask".into(),
        })
        .unwrap()
    }

    #[test]
    fn agent_crud() {
        let s = store();
        let a = default_agent(&s);
        assert_eq!(a.name, "Ops");
        let upd = s.update_agent(a.id, UpdateAgent { title: Some("New".into()), ..Default::default() }).unwrap();
        assert_eq!(upd.title, "New");
        assert_eq!(s.list_agents().unwrap().len(), 1);
        assert!(s.delete_agent(a.id).unwrap());
        assert!(s.get_agent(a.id).unwrap().is_none());
    }

    #[test]
    fn thread_and_messages() {
        let s = store();
        let a = default_agent(&s);
        let t = s.create_thread(a.id, "First").unwrap();
        assert_eq!(t.agent_name, "Ops");
        s.add_message(t.id, "user", "hi").unwrap();
        s.add_message(t.id, "assistant", "hello").unwrap();
        let msgs = s.list_messages(t.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].content, "hello");
        assert!(s.delete_thread(t.id).unwrap());
        assert!(s.list_messages(t.id).unwrap().is_empty());
    }

    #[test]
    fn approval_decides_once() {
        let s = store();
        let a = default_agent(&s);
        let t = s.create_thread(a.id, "t").unwrap();
        let ap = s.create_approval(t.id, "turn1", "Write file", r#"[{"kind":"allow_once"}]"#).unwrap();
        assert_eq!(s.list_pending_approvals(t.id).unwrap().len(), 1);
        let decided = s.decide_approval(ap.id, "allowed").unwrap();
        assert_eq!(decided.status, "allowed");
        assert!(s.decide_approval(ap.id, "denied").is_err());
        assert!(s.list_pending_approvals(t.id).unwrap().is_empty());
    }

    #[test]
    fn notes_search_uses_fts_and_scopes_by_agent() {
        let s = store();
        let a = default_agent(&s);
        let b = s.create_agent(NewAgent { name: "Other".into(), title: String::new(), instructions: String::new(), model: DEFAULT_MODEL.into(), workspace_dir: String::new(), approval_mode: "ask".into() }).unwrap();
        s.create_note(None, "Global", "coffee preferences are flat white").unwrap();
        s.create_note(Some(a.id), "A note", "the tester project uses sqlite").unwrap();
        s.create_note(Some(b.id), "B note", "secret sqlite password").unwrap();

        let hits = s.search_notes("sqlite", Some(a.id), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "A note");
        let global = s.search_notes("coffee", Some(a.id), 10).unwrap();
        assert_eq!(global.len(), 1);
        // Multiple words must all match.
        assert!(s.search_notes("sqlite coffee", Some(a.id), 10).unwrap().is_empty());
    }

    #[test]
    fn note_update_and_delete_keep_fts_in_sync() {
        let s = store();
        let n = s.create_note(None, "Old title", "alpha beta").unwrap();
        s.update_note(n.id, Some("New title".into()), Some("gamma delta".into()), None).unwrap();
        assert!(s.search_notes("beta", None, 10).unwrap().is_empty());
        assert_eq!(s.search_notes("gamma", None, 10).unwrap().len(), 1);
        s.delete_note(n.id).unwrap();
        assert!(s.search_notes("gamma", None, 10).unwrap().is_empty());
    }

    #[test]
    fn routine_due_and_mark_run() {
        let s = store();
        let a = default_agent(&s);
        s.create_routine(a.id, "off", "p", "0 9 * * 1-5", false, None).unwrap();
        let r = s.create_routine(a.id, "on", "p", "0 9 * * 1-5", true, Some("2026-01-01T09:00:00Z")).unwrap();
        let due = s.due_routines("2026-01-01T09:00:01Z").unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, r.id);
        s.mark_routine_run(r.id, "2026-01-01T09:00:01Z", Some("2026-01-02T09:00:00Z")).unwrap();
        assert!(s.due_routines("2026-01-01T09:00:02Z").unwrap().is_empty());
    }

    #[test]
    fn pairing_code_is_single_use_and_expires() {
        let s = store();
        s.create_pairing_code("h1", "2026-01-01T00:05:00Z").unwrap();
        assert!(!s.consume_pairing_code("h1", "2026-01-01T00:06:00Z").unwrap());
        assert!(s.consume_pairing_code("h1", "2026-01-01T00:01:00Z").unwrap());
        assert!(!s.consume_pairing_code("h1", "2026-01-01T00:02:00Z").unwrap());
        assert!(!s.consume_pairing_code("missing", "2026-01-01T00:02:00Z").unwrap());
    }

    #[test]
    fn device_token_valid_until_revoked() {
        let s = store();
        let d = s.create_device("Phone", "hash1").unwrap();
        assert!(s.device_token_valid("hash1").unwrap());
        assert!(!s.device_token_valid("other").unwrap());
        assert!(s.revoke_device(d.id).unwrap());
        assert!(!s.device_token_valid("hash1").unwrap());
    }
}
