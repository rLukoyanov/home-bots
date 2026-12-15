//! Live check of approvals: a write must ask, and a Deny must leave no file.
//!   cargo run -p agentd-engine --example permission_check -- allow|deny
use agentd_engine::{choose_option, Client, Event, PermissionReply};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let decision = std::env::args().nth(1).unwrap_or_else(|| "deny".into());
    let allow = decision == "allow";
    let dir = std::env::temp_dir().join("agentd-perm-check");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join("out.txt");
    let _ = std::fs::remove_file(&target);

    let (client, mut events) = Client::spawn("opencode", &dir, false).await?;
    let session = client.new_session(&dir).await?;
    client.set_model(&session, "opencode-go/deepseek-v4.1-flash").await?;
    let prompt = format!("Create the file {} containing exactly the word hello. Use a tool to write it.", target.display());
    let turn = {
        let client = client.clone();
        let session = session.clone();
        tokio::spawn(async move { client.prompt(&session, &prompt).await })
    };
    let mut turn = turn;
    let mut asked = false;
    loop {
        tokio::select! {
            Some((_sid, ev)) = events.recv() => {
                if let Event::Permission { request_id, title, options } = ev {
                    asked = true;
                    println!("asked: {title} | options: {:?}", options.iter().map(|o| o.kind.as_str()).collect::<Vec<_>>());
                    let pick = choose_option(&options, allow).map(|o| o.option_id.clone());
                    println!("sending: {} (option {:?})", decision, pick);
                    client.answer_permission(PermissionReply { request_id, option_id: pick }, &options, allow).await?;
                }
            },
            res = &mut turn => { println!("stop: {:?}", res??); break; }
        }
    }
    println!("permission asked: {asked}");
    println!("file exists: {}", target.exists());
    if target.exists() { println!("content: {:?}", std::fs::read_to_string(&target)?); }
    client.shutdown().await;
    Ok(())
}
