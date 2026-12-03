//! A fake coding agent speaking ACP on its standard input and output, for the tests: no model, no
//! network. What it does is in `agent.rs`. `fake-agent sleep` only sleeps: the process the agent
//! starts for the prompt `spawn`.

mod agent;

#[tokio::main(flavor = "current_thread")]
async fn main() -> agent_client_protocol::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("sleep") {
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        return Ok(());
    }
    agent::serve(tokio::io::stdin(), tokio::io::stdout(), agent::Options::default()).await
}
