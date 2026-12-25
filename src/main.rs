mod agent;
mod browser_hub;
mod browser_plugin;
mod cli;
mod desktop_api;
mod jobs_db;
mod proxy;
mod qee;
mod resume;
mod snapshots;
mod thinking;
mod tools;
mod writing_guard;

// `worker_threads` was previously hard-pinned to 2, which caps the proxy to 2 OS threads for
// SQLite transactions, SHA-256 hashing, and concurrent upstream/tool-call I/O no matter how many
// cores the host has. Letting Tokio default to the host's logical core count costs nothing when
// idle and removes that artificial ceiling under concurrent load.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("proxy") => proxy::serve().await,
        Some("mcp") => tools::stdio().await,
        Some("cli") => cli::run().await,
        Some("pdf-read") => {
            let path = std::env::args().nth(2).ok_or("usage: qwen4-pane pdf-read <file.pdf>")?;
            let bytes = std::fs::read(&path)?;
            println!("{}", tools::pdf_text(&bytes)?);
            Ok(())
        }
        _ => Err("usage: qwen4 <proxy|mcp|cli|pdf-read>".into()),
    }
}
