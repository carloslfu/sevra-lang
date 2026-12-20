use clap::{Parser, Subcommand};
use serde_json::json;
use sevra::{
    Access, Diagnostic, Moment, Observation, World, assistant, compile,
    experiment::{self, Arm, Codex, Fixture, Rates},
};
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
    /// Serve read-only MCP tools over stdio on one fixed snapshot.
    Mcp {
        /// Defaults to the bundled assistant when no path is supplied.
        #[arg(long, conflicts_with = "file")]
        db: Option<PathBuf>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long,default_value=assistant::INITIAL,conflicts_with="db")]
        now: String,
    },
    /// Run read-only proposal and repair probes. Scripted offline by default.
    Study(Study),
    /// Check CLI version and login mode. Does not send a model request.
    CodexCheck,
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
#[derive(Clone, Copy, clap::ValueEnum)]
enum Source {
    Fixture,
    CodexChatgpt,
}
#[derive(clap::Args)]
struct Study {
    #[arg(long, value_enum, default_value = "language")]
    arm: Arm,
    #[arg(long, value_enum, default_value = "fixture")]
    provider: Source,
    /// Print model-visible prompts and schemas without invoking a provider.
    #[arg(long)]
    prompts: bool,
    #[arg(long, default_value_t = 42)]
    seed: u64,
    /// Between 1 and 6. The live default is one task.
    #[arg(long)]
    limit: Option<usize>,
    /// Includes attempted repairs. The live default is one call.
    #[arg(long)]
    max_calls: Option<usize>,
    /// Stop before the next request once this many tokens have been reported.
    #[arg(long, default_value_t = 100_000)]
    stop_tokens: u64,
    #[arg(long, default_value_t = 1)]
    repairs: usize,
    #[arg(long)]
    checkpoint: Option<PathBuf>,
    #[arg(long)]
    resume: bool,
    /// Opt into ChatGPT usage after checking plan eligibility, allowance and any extra billing.
    #[arg(long)]
    allow_subscription_usage: bool,
    #[arg(long, default_value_t = 90)]
    timeout_seconds: u64,
    /// Optional API-equivalent USD rates per million input,cached,output tokens.
    #[arg(long,value_delimiter=',',num_args=1..=3)]
    rates: Vec<f64>,
}
fn study(s: Study) -> CliResult<()> {
    if s.prompts {
        return print_json(&experiment::prompts(s.arm, s.seed));
    }
    let live = matches!(s.provider, Source::CodexChatgpt);
    let opts = experiment::Options {
        arm: s.arm,
        seed: s.seed,
        limit: s.limit.unwrap_or(if live { 1 } else { 6 }),
        max_calls: s.max_calls.unwrap_or(if live { 1 } else { 12 }),
        repairs: s.repairs,
        stop_tokens: s.stop_tokens,
        checkpoint: s.checkpoint,
        resume: s.resume,
        rates: match s.rates.as_slice() {
            [] => None,
            [input, cached, output] => Some(Rates(*input, *cached, *output)),
            _ => return Err("Specify all three comma-separated rates".into()),
        },
    };
    let report = match s.provider {
        Source::Fixture => experiment::run(&mut Fixture, &opts)?,
        Source::CodexChatgpt => {
            if !s.allow_subscription_usage || opts.checkpoint.is_none() {
                return Err("Live mode requires --allow-subscription-usage and --checkpoint. Check your allowance and possible additional charges first".into());
            }
            let mut provider=Codex::connect(true,std::time::Duration::from_secs(s.timeout_seconds))
                .map_err(|e|format!("Codex preflight failed ({e:?}). Check codex login status and use a 5–300 second timeout"))?;
            experiment::run(&mut provider, &opts)?
        }
    };
    print_json(&report)?;
    if report.stop != experiment::Stop::Complete {
        return Err(format!(
            "Study stopped ({:?}). Results include all recorded attempts",
            report.stop
        )
        .into());
    }
    Ok(())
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
        Command::Mcp { db, file, now } => {
            let w = if let Some(path) = db {
                World::snapshot(path)?
            } else {
                let source = match file {
                    Some(path) => load(&path)?,
                    None => assistant::SOURCE.to_owned(),
                };
                World::memory(
                    compile(&source, Access::ReadOnly)?,
                    Moment::parse(&now)?,
                    Access::ReadOnly,
                )?
            };
            sevra::mcp::serve(w, std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Command::Study(s) => study(s)?,
        Command::CodexCheck => {
            let client = Codex::preflight()
                .map_err(|e| format!("Codex preflight failed ({e:?}). No model request sent"))?;
            print_json(
                &json!({"cli":client.client,"login":"ChatGPT","requested_model":client.model,"availability_verified":false,"model_calls":0}),
            )?;
        }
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
            let w = World::snapshot(db)?;
            let events = w.events().get(since..).ok_or("Revision is in the future")?;
            print_json(&json!({"revision":w.revision(),"since":since,"events":events}))?;
        }
        Command::Read {
            db,
            revision,
            request,
        } => {
            let w = World::snapshot(db)?;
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
