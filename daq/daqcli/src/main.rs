mod asset;
mod import;
mod out_csv;

use clap::Parser as _;
use std::{path, process};

#[derive(clap::Parser)]
#[command(
    name = "daqcli",
    about = "Import DAQ logs into daqstore or out CSVs",
    args_conflicts_with_subcommands = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[arg(long, requires_all = ["output_dir", "superdbc"])]
    logs_dir: Option<path::PathBuf>,

    #[arg(long, requires_all = ["logs_dir", "superdbc"])]
    output_dir: Option<path::PathBuf>,

    #[arg(long, default_value = "out", value_parser = parse_non_empty)]
    prefix: String,

    #[arg(long, requires_all = ["logs_dir", "output_dir"])]
    superdbc: Option<path::PathBuf>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Import recorded .log files into a partitioned daqstore directory
    Import(import::ImportArgs),
    /// Manage assets and asset parameters in a daqstore directory
    Asset(asset::AssetArgs),
}

pub fn parse_non_empty(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Err("must not be empty".to_owned())
    } else {
        Ok(trimmed.to_owned())
    }
}

fn main() -> process::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();

    if let Some(command) = cli.command {
        return match command {
            Command::Import(args) => import::run(&args),
            Command::Asset(args) => asset::run(&args),
        };
    }

    let (Some(logs_dir), Some(output_dir), Some(superdbc)) =
        (cli.logs_dir, cli.output_dir, cli.superdbc)
    else {
        log::error!("missing required arguments; run with --help for usage");
        return process::ExitCode::FAILURE;
    };

    out_csv::run(&logs_dir, &output_dir, &cli.prefix, &superdbc)
}
