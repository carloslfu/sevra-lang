use clap::{Parser, Subcommand};
use sevra::{Access, compile};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Return structured diagnostics.
    #[arg(long, global = true)]
    json: bool,
}
#[derive(Subcommand)]
enum Command {
    /// Check a complete Sevra program without executing it.
    Check {
        file: PathBuf,
        #[arg(long)]
        mock_mail: bool,
    },
}

fn main() -> ExitCode {
    let args = Cli::parse();
    match args.command {
        Command::Check { file, mock_mail } => {
            let source = match std::fs::read_to_string(&file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let access = if mock_mail {
                Access::MockMail
            } else {
                Access::ReadOnly
            };
            match compile(&source, access) {
                Ok(_) => {
                    if args.json {
                        println!(r#"{{"ok":true}}"#)
                    } else {
                        println!("Checked {}", file.display())
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    if args.json {
                        eprintln!("{}", serde_json::to_string(&e).unwrap())
                    } else {
                        eprintln!("{e}")
                    }
                    ExitCode::FAILURE
                }
            }
        }
    }
}
