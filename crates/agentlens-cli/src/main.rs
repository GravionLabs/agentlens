mod args;
mod commands;
mod output;

use std::process::ExitCode;

use clap::Parser;

fn main() -> anyhow::Result<ExitCode> {
    // Lets the desktop application recognize an old copy of this binary in ~/.local/bin.
    agentlens_core::cli_tools::embed_marker();
    let cli = args::Cli::parse();
    commands::run(cli)
}
