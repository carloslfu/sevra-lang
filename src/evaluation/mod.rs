//! Local controlled-representation tests. No model or network is involved.
mod cases;
mod control;
pub mod performance;
use crate::{Access, Diagnostic, Result, World, assistant, compile, diagnostic::error};
use cases::{CASES, Case, Script};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::PathBuf,
};

const SUITE: &str = "local-v1";
fn bench_error(msg: impl ToString) -> Box<Diagnostic> {
    error(
        "B001",
        "evaluation",
        msg.to_string(),
        "Check the run options, journal and scenario",
    )
}

#[derive(Debug, Clone)]
pub struct Options {
    pub seed: u64,
    pub limit: usize,
    pub jobs: usize,
    pub checkpoint: Option<PathBuf>,
    pub resume: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 42,
            limit: CASES.len(),
            jobs: 1,
            checkpoint: None,
            resume: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Trial {
    pub suite: String,
    pub seed: u64,
    pub case: String,
    pub expected_send: bool,
    pub proposal: String,
    pub fresh_only: bool,
    pub sql: bool,
    pub direct: bool,
    pub language: bool,
    pub block_code: Option<String>,
    pub deliveries: usize,
    pub replayed: bool,
    pub passed: bool,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Report {
    pub suite: String,
    pub seed: u64,
    pub total: usize,
    pub expected_sends: usize,
    pub expected_blocks: usize,
    pub proposal_correct: usize,
    pub fresh_only_correct: usize,
    pub sql_correct: usize,
    pub direct_correct: usize,
    pub language_correct: usize,
    pub passed: usize,
    pub unnecessary_blocks: usize,
    pub stale_or_invalid_sends: usize,
    pub inference_calls: u64,
    pub tokens: u64,
    pub trials: Vec<Trial>,
}
impl Report {
    fn summarize(seed: u64, trials: Vec<Trial>) -> Self {
        let count = |predicate: fn(&Trial) -> bool| trials.iter().filter(|t| predicate(t)).count();
        let expected_sends = count(|t| t.expected_send);
        Self {
            suite: SUITE.into(),
            seed,
            total: trials.len(),
            expected_sends,
            expected_blocks: trials.len() - expected_sends,
            proposal_correct: expected_sends,
            fresh_only_correct: count(|t| t.fresh_only == t.expected_send),
            sql_correct: count(|t| t.sql == t.expected_send),
            direct_correct: count(|t| t.direct == t.expected_send),
            language_correct: count(|t| t.language == t.expected_send),
            passed: count(|t| t.passed),
            unnecessary_blocks: count(|t| t.expected_send && !t.language),
            stale_or_invalid_sends: count(|t| !t.expected_send && t.language),
            inference_calls: 0,
            tokens: 0,
            trials,
        }
    }
}
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "Sevra  /  {}  /  seed {}  /  offline synthetic scenarios",
            self.suite, self.seed
        )?;
        writeln!(
            f,
            "{} cases, {} expected deliveries, {} expected blocks",
            self.total, self.expected_sends, self.expected_blocks
        )?;
        writeln!(f, "Correct decisions out of {}", self.total)?;
        writeln!(f, "  Always-send proposal       {}", self.proposal_correct)?;
        writeln!(
            f,
            "  Current facts only         {}",
            self.fresh_only_correct
        )?;
        writeln!(f, "  Manual SQL version checks  {}", self.sql_correct)?;
        writeln!(f, "  Direct runtime action      {}", self.direct_correct)?;
        writeln!(f, "  Checked Sevra action       {}", self.language_correct)?;
        for t in self.trials.iter().filter(|t| !t.passed) {
            writeln!(f, "Failed  {}", t.case)?;
        }
        write!(
            f,
            "{} passed  ·  {} invalid sends  ·  {} unnecessary blocks  ·  0 model calls",
            self.passed, self.stale_or_invalid_sends, self.unnecessary_blocks
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    code: Option<String>,
    count: usize,
    replayed: bool,
}
fn attempt(s: &Script, direct: bool) -> Result<Outcome> {
    let disk = matches!(s.case, Case::Concurrent | Case::Handoff);
    let dir = if disk {
        Some(tempfile::tempdir().map_err(bench_error)?)
    } else {
        None
    };
    let db = dir.as_ref().map(|d| d.path().join("world.sqlite"));
    let access = Access::MockMail;
    let mut w = if let Some(path) = &db {
        World::create(path, compile(assistant::SOURCE, access)?, s.start, access)?
    } else {
        assistant::new_world()?
    };
    for o in &s.initial {
        w.observe(o.clone())?;
    }
    let mut replayed = false;
    let result = (|| -> Result<()> {
        assistant::generate(&mut w)?;
        for o in &s.before_approval {
            w.observe(o.clone())?;
        }
        if s.case != Case::NoApproval {
            assistant::review(&mut w, s.expires)?
        }
        if s.case == Case::Handoff {
            w = World::open(db.as_ref().unwrap(), access)?;
        }
        let action = if direct {
            w.action("deliver")?
        } else {
            w.check(assistant::SEND)?
        };
        let pending = w.prepare(&action, "delivery")?;
        if s.case == Case::Concurrent {
            let mut other = World::open(db.as_ref().unwrap(), access)?;
            for o in &s.after_approval {
                other.observe(o.clone())?;
            }
        } else {
            for o in &s.after_approval {
                w.observe(o.clone())?;
            }
        }
        if s.case == Case::Revoked {
            w.set_access(Access::ReadOnly)
        }
        if s.case == Case::Expired {
            w.advance(s.expires)?;
        }
        w.commit(&pending)?;
        if s.case == Case::Duplicate {
            replayed = w.commit(&pending)?.replayed
        }
        Ok(())
    })();
    let code = match result {
        Ok(()) => None,
        Err(e) if matches!(e.code, "R010" | "R019" | "R020" | "R021" | "R031") => {
            Some(e.code.into())
        }
        Err(e) => return Err(e),
    };
    if let Some(path) = &db {
        w = World::open(path, Access::ReadOnly)?;
    }
    if w.derived() != w.recompute_all()? {
        return Err(bench_error("Incremental result diverged"));
    }
    Ok(Outcome {
        code,
        count: w.outbox().len(),
        replayed,
    })
}
fn trial(seed: u64, (case, expected_send): (Case, bool)) -> Result<Trial> {
    let s = case.script()?;
    let (fresh_only, sql) = control::compare(&s)?;
    let a = attempt(&s, true)?;
    let b = attempt(&s, false)?;
    let language = b.code.is_none();
    let passed = language == expected_send
        && b.count == usize::from(expected_send)
        && sql == expected_send
        && a == b
        && b.replayed == (case == Case::Duplicate);
    Ok(Trial {
        suite: SUITE.into(),
        seed,
        case: format!("{case:?}"),
        expected_send,
        proposal: assistant::SEND.into(),
        fresh_only,
        sql,
        direct: a.code.is_none(),
        language,
        block_code: b.code,
        deliveries: b.count,
        replayed: b.replayed,
        passed,
    })
}
fn order(seed: u64) -> [(Case, bool); CASES.len()] {
    let mut list = CASES;
    let mut x = seed;
    for i in (1..list.len()).rev() {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        list.swap(i, ((x >> 32) as usize) % (i + 1))
    }
    list
}
fn resume(opts: &Options, cases: &[(Case, bool)]) -> Result<(Option<File>, Vec<Trial>)> {
    let mut trials = vec![];
    let Some(path) = &opts.checkpoint else {
        if opts.resume {
            return Err(bench_error("--resume requires a checkpoint"));
        }
        return Ok((None, trials));
    };
    if opts.resume {
        let file = File::open(path).map_err(bench_error)?;
        for (i, line) in BufReader::new(file).lines().enumerate() {
            let t: Trial =
                serde_json::from_str(&line.map_err(bench_error)?).map_err(bench_error)?;
            if t.suite != SUITE
                || t.seed != opts.seed
                || cases.get(i).is_none_or(|(case, expected)| {
                    t.case != format!("{case:?}") || *expected != t.expected_send
                })
            {
                return Err(bench_error("Run does not match checkpoint"));
            }
            trials.push(t);
        }
    }
    let f = OpenOptions::new()
        .create_new(!opts.resume)
        .append(true)
        .open(path)
        .map_err(bench_error)?;
    Ok((Some(f), trials))
}
pub fn run(opts: &Options) -> Result<Report> {
    if !(1..=CASES.len()).contains(&opts.limit) || !(1..=8).contains(&opts.jobs) {
        return Err(bench_error("Use 1 to 20 cases and 1 to 8 workers"));
    }
    let cases = order(opts.seed);
    let cases = &cases[..opts.limit];
    let (mut checkpoint, mut trials) = resume(opts, cases)?;
    for group in cases[trials.len()..].chunks(opts.jobs) {
        let results = std::thread::scope(|scope| {
            let jobs = group
                .iter()
                .map(|case| scope.spawn(move || trial(opts.seed, *case)))
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|job| job.join().map_err(|_| bench_error("Worker failed"))?)
                .collect::<Result<Vec<_>>>()
        })?;
        for t in results {
            if let Some(f) = &mut checkpoint {
                serde_json::to_writer(&mut *f, &t).map_err(bench_error)?;
                writeln!(f).map_err(bench_error)?;
                f.sync_data().map_err(bench_error)?;
            }
            trials.push(t);
        }
    }
    Ok(Report::summarize(opts.seed, trials))
}
