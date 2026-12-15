use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

use agentd_core::Store;
use agentd_server::routes::router;
use agentd_server::scheduler::spawn_scheduler;
use agentd_server::state::AppState;

struct Config {
    addr: String,
    data_dir: PathBuf,
    ui_dir: Option<PathBuf>,
    opencode_bin: String,
}

fn parse_args() -> anyhow::Result<Config> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        anyhow::bail!(
            "usage: agentd serve [--addr HOST:PORT] [--data-dir DIR] [--ui-dir DIR] [--opencode PATH]\n\n\
             Defaults: --addr 127.0.0.1:8788 --data-dir ~/.agentd --ui-dir web/dist --opencode opencode\n\
             For phones on the same Wi-Fi use --addr 0.0.0.0:8788"
        );
    }
    let mut cfg = Config {
        addr: "127.0.0.1:8788".to_string(),
        data_dir: PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".agentd"),
        ui_dir: None,
        opencode_bin: std::env::var("AGENTD_OPENCODE").unwrap_or_else(|_| "opencode".into()),
    };
    let mut i = 1;
    while i < args.len() {
        let value = |i: usize| -> anyhow::Result<String> {
            args.get(i + 1).cloned().ok_or_else(|| anyhow::anyhow!("missing value for {}", args[i]))
        };
        match args[i].as_str() {
            "--addr" => { cfg.addr = value(i)?; i += 2; }
            "--data-dir" => { cfg.data_dir = PathBuf::from(value(i)?); i += 2; }
            "--ui-dir" => { cfg.ui_dir = Some(PathBuf::from(value(i)?)); i += 2; }
            "--opencode" => { cfg.opencode_bin = value(i)?; i += 2; }
            other => anyhow::bail!("unknown argument {other:?}"),
        }
    }
    Ok(cfg)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,agentd_server=debug")))
        .init();

    let cfg = parse_args().context("bad arguments")?;
    let addr: SocketAddr = cfg.addr.parse().context("--addr must be HOST:PORT")?;

    std::fs::create_dir_all(&cfg.data_dir).with_context(|| format!("create data dir {}", cfg.data_dir.display()))?;
    let store = Store::open(&cfg.data_dir.join("agentd.db")).context("open database")?;

    let ui_dir = cfg.ui_dir.or_else(|| {
        let default = std::env::current_dir().ok()?.join("web").join("dist");
        default.is_dir().then_some(default)
    });
    if let Some(dir) = &ui_dir {
        tracing::info!(path = %dir.display(), "serving UI");
    }

    let state = AppState::new(store, cfg.data_dir.clone(), cfg.opencode_bin.clone());
    spawn_scheduler(state.clone());
    let app = router(state.clone(), ui_dir);

    let listener = tokio::net::TcpListener::bind(addr).await.with_context(|| format!("bind {addr}"))?;
    tracing::info!(%addr, data_dir = %cfg.data_dir.display(), opencode = %cfg.opencode_bin, "agentd listening");

    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;

    agentd_server::engine::shutdown_all(&state).await;
    Ok(())
}
