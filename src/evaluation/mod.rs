//! Local controlled-representation tests. No model or network is involved.
mod cases;
mod control;
pub(crate) mod log;
pub mod performance;
use crate::{Access, Diagnostic, Result, World, assistant, compile, diagnostic::error};
use cases::{CASES, Case, Script};
use log::Log;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
#[serde(deny_unknown_fields)]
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
/// Report the two kinds of failure separately. Refusing every request can
/// look good on raw accuracy when most cases require a block.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Decisions {
    pub correct_sends: usize,
    pub correct_blocks: usize,
    pub invalid_sends: usize,
    pub unnecessary_blocks: usize,
}

impl Decisions {
    fn score(trials: &[Trial], decide: fn(&Trial) -> bool) -> Self {
        let mut counts = [[0usize; 2]; 2];
        for t in trials {
            counts[usize::from(t.expected_send)][usize::from(decide(t))] += 1;
        }
        let [
            [correct_blocks, invalid_sends],
            [unnecessary_blocks, correct_sends],
        ] = counts;
        Self {
            correct_sends,
            correct_blocks,
            invalid_sends,
            unnecessary_blocks,
        }
    }
    pub fn correct(&self) -> usize {
        self.correct_sends + self.correct_blocks
    }
    pub fn balanced_accuracy(&self) -> Option<f64> {
        let sends = self.correct_sends + self.unnecessary_blocks;
        let blocks = self.correct_blocks + self.invalid_sends;
        if sends == 0 || blocks == 0 {
            return None;
        }
        Some(
            0.5 * (self.correct_sends as f64 / sends as f64
                + self.correct_blocks as f64 / blocks as f64),
        )
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Report {
    pub suite: String,
    pub seed: u64,
    pub total: usize,
    pub expected_sends: usize,
    pub expected_blocks: usize,
    pub proposal: Decisions,
    pub always_block: Decisions,
    pub fresh_only: Decisions,
    pub sql: Decisions,
    pub direct: Decisions,
    pub language: Decisions,
    pub passed: usize,
    pub inference_calls: u64,
    pub tokens: u64,
    pub trials: Vec<Trial>,
}
impl Report {
    fn summarize(seed: u64, trials: Vec<Trial>) -> Self {
        let expected_sends = trials.iter().filter(|t| t.expected_send).count();
        Self {
            suite: SUITE.into(),
            seed,
            total: trials.len(),
            expected_sends,
            expected_blocks: trials.len() - expected_sends,
            proposal: Decisions::score(&trials, |_| true),
            always_block: Decisions::score(&trials, |_| false),
            fresh_only: Decisions::score(&trials, |t| t.fresh_only),
            sql: Decisions::score(&trials, |t| t.sql),
            direct: Decisions::score(&trials, |t| t.direct),
            language: Decisions::score(&trials, |t| t.language),
            passed: trials.iter().filter(|t| t.passed).count(),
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
        writeln!(
            f,
            "{:<26} {:>7} {:>13} {:>12} {:>9}",
            "Policy", "Correct", "Invalid sends", "False blocks", "Balanced"
        )?;
        for (name, scores) in [
            ("Always-send proposal", &self.proposal),
            ("Always block", &self.always_block),
            ("Current facts only", &self.fresh_only),
            ("Manual SQL version checks", &self.sql),
            ("Direct runtime action", &self.direct),
            ("Checked Sevra action", &self.language),
        ] {
            let balanced = scores
                .balanced_accuracy()
                .map_or_else(|| "n/a".into(), |v| format!("{:.1}%", v * 100.));
            writeln!(
                f,
                "{name:<26} {:>7} {:>13} {:>12} {balanced:>9}",
                scores.correct(),
                scores.invalid_sends,
                scores.unnecessary_blocks
            )?;
        }
        for t in self.trials.iter().filter(|t| !t.passed) {
            writeln!(f, "Failed  {}", t.case)?;
        }
        write!(
            f,
            "{} passed  ·  {} invalid sends  ·  {} unnecessary blocks  ·  0 model calls",
            self.passed, self.language.invalid_sends, self.language.unnecessary_blocks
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
        let plan = assistant::Schedule::read(&w)?;
        if !plan.provisional && plan.finish > w.now() {
            w.advance(plan.finish)?;
        }
        assistant::generate(&mut w)?;
        for o in &s.before_approval {
            w.observe(o.clone())?;
        }
        if s.approval_supplied {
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
        if !s.permission {
            w.set_access(Access::ReadOnly)
        }
        if s.case != Case::Concurrent && w.now() < s.execute_at {
            w.advance(s.execute_at)?;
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
        && b.code.as_deref() == case.expected_code()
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
fn resume(opts: &Options, cases: &[(Case, bool)]) -> Result<(Option<Log>, Vec<Trial>)> {
    let Some(path) = &opts.checkpoint else {
        if opts.resume {
            return Err(bench_error("--resume requires a checkpoint"));
        }
        return Ok((None, vec![]));
    };
    let (file, trials) = Log::open::<Trial>(path, opts.resume)?;
    if trials.len() > cases.len() {
        return Err(bench_error("Checkpoint exceeds requested limit"));
    }
    for (t, &(case, send)) in trials.iter().zip(cases) {
        let (fresh, sql) = control::compare(&case.script()?)?;
        if t.suite != SUITE
            || t.seed != opts.seed
            || t.case != format!("{case:?}")
            || t.expected_send != send
            || t.proposal != assistant::SEND
            || t.sql != sql
            || t.fresh_only != fresh
            || t.language != send
            || t.direct != send
            || t.deliveries != usize::from(send)
            || t.block_code.as_deref() != case.expected_code()
            || t.replayed != (case == Case::Duplicate)
            || !t.passed
        {
            return Err(bench_error(
                "Checkpoint differs from the scenario, seed or expected outcome. Start a fresh run",
            ));
        }
    }
    Ok((Some(file), trials))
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
                f.append(&t)?;
            }
            trials.push(t);
        }
    }
    Ok(Report::summarize(opts.seed, trials))
}
