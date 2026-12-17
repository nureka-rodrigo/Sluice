//! `sluice`: scriptable client for `sluiced`, with JSON output.

use clap::{Parser, Subcommand};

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
    Top,
}

fn main() -> anyhow::Result<()> {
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
        Command::Top => {
            anyhow::bail!("`sluice top` needs the daemon IPC server, which is not built yet")
        }
    }
    Ok(())
}
