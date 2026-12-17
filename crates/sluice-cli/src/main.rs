//! `sluice`: scriptable client for `sluiced`, with JSON output.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod console;
mod top;

#[derive(Parser)]
#[command(
    name = "sluice",
    version,
    about = "Per-app network monitor and limiter"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print build and protocol information.
    Info {
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Live per-app rates, like `top` (needs a running sluiced).
    Top {
        /// Print one JSON snapshot per line instead of a table.
        #[arg(long)]
        json: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<ExitCode> {
    match Cli::parse().command {
        Command::Info { json } => {
            let version = env!("CARGO_PKG_VERSION");
            let protocol = sluice_ipc::PROTOCOL_VERSION;
            if json {
                let info = serde_json::json!({ "version": version, "protocol": protocol });
                println!("{info}");
            } else {
                println!("sluice {version} (IPC protocol {protocol})");
            }
        }
        Command::Top { json } => return Ok(top::run(json).await),
    }
    Ok(ExitCode::SUCCESS)
}
