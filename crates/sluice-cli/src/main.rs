//! `sluice`: scriptable client for `sluiced`, with JSON output.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod console;
mod history;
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
    /// What has been used (needs a running sluiced).
    History {
        /// How far back.
        #[arg(long, value_enum, default_value = "24h")]
        range: history::Range,
        /// What a row is.
        #[arg(long, value_enum, default_value = "apps")]
        by: history::By,
        /// Print JSON instead of a table.
        #[arg(long, conflicts_with = "csv")]
        json: bool,
        /// Print CSV instead of a table, in bytes.
        #[arg(long)]
        csv: bool,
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
        Command::History {
            range,
            by,
            json,
            csv,
        } => {
            let output = if json {
                history::Output::Json
            } else if csv {
                history::Output::Csv
            } else {
                history::Output::Table
            };
            return history::run(range, by, output).await;
        }
    }
    Ok(ExitCode::SUCCESS)
}
