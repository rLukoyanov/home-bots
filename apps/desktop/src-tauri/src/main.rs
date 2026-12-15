#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use tauri::Manager;

const ADDR: &str = "127.0.0.1:8788";
const BIND_ADDR: &str = "0.0.0.0:8788";

struct Sidecar(Mutex<Option<Child>>);

fn agentd_running() -> bool {
    let Ok(addr) = ADDR.parse() else { return false };
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

fn is_executable(path: &PathBuf) -> bool {
    path.is_file()
}

fn find_agentd() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AGENTD_BIN") {
        let p = PathBuf::from(p);
        if is_executable(&p) {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let candidates = [
        format!("{home}/Documents/agentd/target/release/agentd"),
        format!("{home}/Documents/agentd/target/debug/agentd"),
        "/opt/homebrew/bin/agentd".to_string(),
        "/usr/local/bin/agentd".to_string(),
    ];
    candidates.iter().map(PathBuf::from).find(is_executable)
}

fn find_ui_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("AGENTD_UI_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let p = PathBuf::from(format!("{home}/Documents/agentd/web/dist"));
    p.is_dir().then_some(p)
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let mut child = None;
            if !agentd_running() {
                if let Some(bin) = find_agentd() {
                    let data_dir = app.path().app_data_dir()?.join("data");
                    let log_dir = app.path().app_log_dir()?;
                    let _ = std::fs::create_dir_all(&log_dir);
                    let log_file = std::fs::File::create(log_dir.join("agentd.log")).ok();
                    let mut cmd = Command::new(&bin);
                    cmd.args(["serve", "--addr", BIND_ADDR, "--data-dir"]);
                    cmd.arg(&data_dir);
                    if let Some(ui) = find_ui_dir() {
                        cmd.arg("--ui-dir").arg(ui);
                    }
                    cmd.stdin(Stdio::null());
                    match log_file {
                        Some(f) => {
                            let err = f.try_clone().ok();
                            cmd.stdout(Stdio::from(f));
                            if let Some(e) = err {
                                cmd.stderr(Stdio::from(e));
                            }
                        }
                        None => {
                            cmd.stdout(Stdio::null()).stderr(Stdio::null());
                        }
                    }
                    child = cmd.spawn().ok();
                    for _ in 0..60 {
                        if agentd_running() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
            app.manage(Sidecar(Mutex::new(child)));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                let child = {
                    let sidecar = window.app_handle().state::<Sidecar>();
                    let child = sidecar.0.lock().unwrap().take();
                    child
                };
                if let Some(mut child) = child {
                    let _ = child.kill();
                };
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running agentd desktop");
}
