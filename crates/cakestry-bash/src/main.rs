use std::process::{Command, ExitCode};

use anyhow::{Context, Result};
use clap::Parser;
use serde::Deserialize;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// JSON object containing the tool parameters.
    #[arg(long)]
    json: String,
}

#[derive(Deserialize)]
struct Params {
    command: String,
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();

    let params: Params = serde_json::from_str(&args.json)
        .with_context(|| format!("failed to parse {} as parameters", args.json))?;
    let status = Command::new("bash")
        .arg("-c")
        .arg(&params.command)
        .status()
        .with_context(|| format!("failed to execute command {}", params.command))?;

    Ok(match status.code() {
        Some(code) => ExitCode::from(code as u8),
        None => ExitCode::FAILURE,
    })
}
