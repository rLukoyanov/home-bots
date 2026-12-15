//! Live check against the real `opencode` CLI:
//!   cargo run -p agentd-engine --example spike -- "Reply with exactly: pong"
use agentd_engine::{Client, Event};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let prompt = std::env::args().nth(1).unwrap_or_else(|| "Reply with exactly: pong".into());
    let model = std::env::var("AGENTD_MODEL").unwrap_or_else(|_| "opencode-go/deepseek-v4.1-flash".into());
    let cwd = std::env::temp_dir();

    let (client, mut events) = Client::spawn("opencode", &cwd, true).await?;
    let session = client.new_session(&cwd).await?;
    client.set_model(&session, &model).await?;

    let turn = {
        let client = client.clone();
        let session = session.clone();
        tokio::spawn(async move { client.prompt(&session, &prompt).await })
    };
    let mut answer = String::new();
    let mut turn = turn;
    loop {
        tokio::select! {
            Some((_sid, ev)) = events.recv() => match ev {
                Event::Text(t) => answer.push_str(&t),
                Event::Tool { title, status, .. } => eprintln!("[tool {status}] {title}"),
                Event::Permission { title, .. } => eprintln!("[permission asked] {title}"),
                _ => {}
            },
            res = &mut turn => {
                let stop = res??;
                println!("answer: {answer}");
                println!("stop: {stop}");
                break;
            }
        }
    }
    client.shutdown().await;
    Ok(())
}
