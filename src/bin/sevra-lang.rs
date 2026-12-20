use clap::{Parser, Subcommand};
use serde_json::json;
use sevra::{Access, Diagnostic, Moment, Observation, World, assistant, compile};
use std::{
    error::Error,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    process::ExitCode,
};

type CliResult<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(name = "sevra-lang", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Emit JSON results and diagnostics.
    #[arg(long, global = true)]
    json: bool,
}
#[derive(Subcommand)]
enum Command {
    /// Time compilation, queries, propagation, simulation and SQLite recovery.
    Bench {
        #[arg(long, default_value_t = 100)]
        iterations: usize,
    },
    /// Run the local, deterministic action-validity benchmark.
    Eval {
        #[arg(long,default_value="local",value_parser=["local"])]
        suite: String,
        #[arg(long)]
        offline: bool,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        #[arg(long)]
        resume: bool,
    },
    /// Check every declaration and command, without executing them.
    Check {
        file: PathBuf,
        #[arg(long)]
        mock_mail: bool,
    },
    /// Run the read-only commands in a fresh in-memory world.
    Run {
        file: PathBuf,
        #[arg(long,default_value=assistant::INITIAL)]
        now: String,
    },
    /// Create a private local SQLite journal. An existing file is never replaced.
    Init {
        file: PathBuf,
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        now: String,
    },
    /// Check and run a request against a journal snapshot.
    Read {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        revision: Option<u64>,
        request: String,
    },
    /// Append a batch from a trusted host JSON file.
    Observe {
        #[arg(long)]
        db: PathBuf,
        file: PathBuf,
    },
    /// Show committed events after a revision, including historical evidence.
    History {
        #[arg(long)]
        db: PathBuf,
        #[arg(long, default_value_t = 0)]
        since: usize,
    },
    /// Run the deterministic assistant scenario with a mock outbox.
    Demo {
        #[arg(value_parser=["stale-plan"])]
        scenario: String,
        /// Always offline, accepted explicitly for reproducible invocations.
        #[arg(long)]
        offline: bool,
        /// Optional new journal to keep for inspection.
        #[arg(long)]
        db: Option<PathBuf>,
    },
}
fn load(file: &Path) -> CliResult<String> {
    let mut data = String::new();
    File::open(file)?
        .take(128 * 1024 + 1)
        .read_to_string(&mut data)?;
    if data.len() > 128 * 1024 {
        return Err("Input exceeds 128 KiB".into());
    }
    Ok(data)
}
fn print_json(value: &impl serde::Serialize) -> CliResult<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn run(args: Cli) -> CliResult<()> {
    match args.command {
        Command::Bench { iterations } => {
            print_json(&sevra::evaluation::performance::run(iterations)?)?
        }
        Command::Eval {
            seed,
            limit,
            jobs,
            checkpoint,
            resume,
            ..
        } => {
            let report = sevra::evaluation::run(&sevra::evaluation::Options {
                seed,
                limit,
                jobs,
                checkpoint,
                resume,
            })?;
            if args.json {
                print_json(&report)?
            } else {
                println!("{report}")
            }
            if report.passed != report.total {
                return Err("Local checks failed".into());
            }
        }
        Command::Check { file, mock_mail } => {
            let access = if mock_mail {
                Access::MockMail
            } else {
                Access::ReadOnly
            };
            compile(&load(&file)?, access)?;
            if args.json {
                print_json(&json!({"ok":true}))?
            } else {
                println!("Checked {}", file.display())
            }
        }
        Command::Run { file, now } => {
            let world = World::memory(
                compile(&load(&file)?, Access::ReadOnly)?,
                Moment::parse(&now)?,
                Access::ReadOnly,
            )?;
            print_json(&world.run()?)?;
        }
        Command::Init { file, db, now } => {
            let p = compile(&load(&file)?, Access::ReadOnly)?;
            let world = World::create(db, p, Moment::parse(&now)?, Access::ReadOnly)?;
            print_json(&json!({"revision":world.revision(),"now":world.now()}))?;
        }
        Command::Observe { db, file } => {
            let event: Observation = serde_json::from_str(&load(&file)?)?;
            print_json(&World::open(db, Access::ReadOnly)?.observe(event)?)?;
        }
        Command::History { db, since } => {
            let w = World::open(db, Access::ReadOnly)?;
            let events = w.events().get(since..).ok_or("Revision is in the future")?;
            print_json(&json!({"revision":w.revision(),"since":since,"events":events}))?;
        }
        Command::Read {
            db,
            revision,
            request,
        } => {
            let w = World::open(db, Access::ReadOnly)?;
            let out = if let Some(r) = revision {
                w.read_at(r, &request)?
            } else {
                w.read(&request)?
            };
            print_json(&out)?;
        }
        Command::Demo { db, .. } => {
            let mut world = if let Some(path) = &db {
                World::create(
                    path,
                    compile(assistant::SOURCE, Access::MockMail)?,
                    Moment::parse(assistant::INITIAL)?,
                    Access::MockMail,
                )?
            } else {
                assistant::new_world()?
            };
            let report = assistant::demonstrate(&mut world)?;
            if let Some(path) = db {
                let recovered = World::open(path, Access::ReadOnly)?;
                if !world.outbox().eq(recovered.outbox()) || world.derived() != recovered.derived()
                {
                    return Err("Recovered state differs from committed state".into());
                }
            }
            if args.json {
                print_json(&report)?
            } else {
                println!("{report}")
            }
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if json {
                let out = if let Some(d) = err.downcast_ref::<Diagnostic>() {
                    json!(d)
                } else if let Some(d) = err.downcast_ref::<Box<Diagnostic>>() {
                    json!(d)
                } else {
                    json!({"stage":"cli","message":err.to_string()})
                };
                eprintln!("{out}")
            } else {
                eprintln!("{err}")
            }
            ExitCode::FAILURE
        }
    }
}
