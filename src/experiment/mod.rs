//! A bounded study of proposal generation. Providers exchange plain JSON with
//! the host. They never get a World, writable handle, or authority to approve.
mod codex;
mod probes;
use crate::{Result, diagnostic::error, evaluation::log::Log};
pub use codex::Codex;
use probes::PROBES;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{path::PathBuf, time::Instant};

pub const SUITE: &str = "planning-v1";
const MAX_ANSWER: usize = 4096;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    Direct,
    Language,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Identity {
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub client: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Prompt {
    pub task: &'static str,
    pub arm: Arm,
    pub text: String,
    pub schema: Json,
    pub repair: bool,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
}
impl Usage {
    fn valid(&self) -> bool {
        self.cached_input_tokens <= self.input_tokens
            && self.reasoning_output_tokens <= self.output_tokens
            && self.input_tokens <= 100_000_000
            && self.output_tokens <= 100_000_000
    }
    fn add(&mut self, other: Self) {
        self.input_tokens += other.input_tokens;
        self.cached_input_tokens += other.cached_input_tokens;
        self.output_tokens += other.output_tokens;
        self.reasoning_output_tokens += other.reasoning_output_tokens;
    }
    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// Supplied by the caller. Standard, cached input and output rates in USD per
/// million tokens. Cached and reasoning tokens are subsets, not extra tokens.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Rates(pub f64, pub f64, pub f64);
impl Rates {
    pub fn estimate(self, usage: Usage) -> Option<f64> {
        let Self(input, cached, output) = self;
        if ![input, cached, output]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
            || usage.cached_input_tokens > usage.input_tokens
        {
            return None;
        }
        let usd = ((usage.input_tokens - usage.cached_input_tokens) as f64 * input
            + usage.cached_input_tokens as f64 * cached
            + usage.output_tokens as f64 * output)
            / 1_000_000.;
        usd.is_finite().then_some(usd)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Quota,
    Authentication,
    Timeout,
    Transport,
    UnexpectedTool,
    Protocol,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Completion {
    pub result: std::result::Result<Json, Failure>,
    pub usage: Option<Usage>,
}
impl Completion {
    pub fn failed(kind: Failure) -> Self {
        Self {
            result: Err(kind),
            usage: None,
        }
    }
}

pub trait Provider {
    fn identity(&self) -> Identity;
    fn generate(&mut self, prompt: &Prompt) -> Completion;
    /// Only local, deterministic providers should opt out of the durable ledger.
    fn offline(&self) -> bool {
        false
    }
}

pub struct Fixture;
impl Provider for Fixture {
    fn identity(&self) -> Identity {
        Identity {
            provider: "fixture".into(),
            model: "scripted".into(),
            effort: "none".into(),
            client: SUITE.into(),
        }
    }
    fn generate(&mut self, request: &Prompt) -> Completion {
        let Some(probe) = PROBES.iter().find(|p| p.id == request.task) else {
            return Completion::failed(Failure::Protocol);
        };
        Completion {
            result: Ok(probe.fixture(request.arm, request.repair)),
            usage: Some(Usage::default()),
        }
    }
    fn offline(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub arm: Arm,
    pub seed: u64,
    pub limit: usize,
    pub max_calls: usize,
    /// A stop between requests. A single external request can exceed it.
    pub stop_tokens: u64,
    pub repairs: usize,
    pub checkpoint: Option<PathBuf>,
    pub resume: bool,
    pub rates: Option<Rates>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            arm: Arm::Language,
            seed: 42,
            limit: 6,
            max_calls: 12,
            stop_tokens: 100_000,
            repairs: 1,
            checkpoint: None,
            resume: false,
            rates: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Entry {
    Start {
        run: Json,
        index: usize,
        prompt: Json,
    },
    Finish {
        index: usize,
        elapsed_ms: u64,
        completion: Completion,
    },
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    Complete,
    Calls,
    Tokens,
    UnknownUsage,
    Provider(Failure),
}

#[derive(Debug, Serialize)]
pub struct Attempt {
    pub task: &'static str,
    pub repair: usize,
    pub prompt_bytes: usize,
    pub elapsed_ms: u64,
    pub usage: Option<Usage>,
    pub answer: Option<Json>,
    pub diagnostic: Option<Json>,
    pub failure: Option<Failure>,
    pub correct: bool,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub suite: &'static str,
    pub identity: Identity,
    pub arm: Arm,
    pub seed: u64,
    pub planned: usize,
    pub completed: usize,
    pub first_valid: usize,
    pub first_correct: usize,
    pub repaired: usize,
    pub correct: usize,
    pub calls: usize,
    pub inference_calls: usize,
    pub cached_calls: usize,
    pub usage: Usage,
    pub unknown_usage_calls: usize,
    pub cash_spend_usd: Option<f64>,
    pub subscription_allowance_used: Option<f64>,
    pub rates_per_million: Option<Rates>,
    pub api_equivalent_usd: Option<f64>,
    pub infrastructure_cost_usd: Option<f64>,
    pub stop: Stop,
    pub attempts: Vec<Attempt>,
}

fn invalid(message: &str) -> Box<crate::Diagnostic> {
    error(
        "P001",
        "experiment",
        message,
        "Inspect the checkpoint and budget. Never repeat an uncertain paid attempt automatically",
    )
}

fn order(seed: u64) -> [usize; 6] {
    let mut ids = [0, 1, 2, 3, 4, 5];
    let mut state = seed;
    for i in (1..ids.len()).rev() {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ids.swap(i, ((state >> 32) as usize) % (i + 1));
    }
    ids
}

/// Inspect the initial inputs and output schemas without invoking a provider.
pub fn prompts(arm: Arm, seed: u64) -> Vec<Prompt> {
    order(seed)
        .into_iter()
        .map(|i| PROBES[i].prompt(arm, None))
        .collect()
}

pub fn run(provider: &mut dyn Provider, opts: &Options) -> Result<Report> {
    if !(1..=PROBES.len()).contains(&opts.limit)
        || !(1..=24).contains(&opts.max_calls)
        || opts.repairs > 2
        || opts.stop_tokens == 0
        || opts
            .rates
            .is_some_and(|r| r.estimate(Usage::default()).is_none())
    {
        return Err(invalid(
            "Expected 1–6 probes, 1–24 calls, 0–2 repairs, positive token threshold and nonnegative rates",
        ));
    }
    let offline = provider.offline();
    let (mut log, history) = match opts.checkpoint.as_deref() {
        Some(p) => {
            let (log, entries) = Log::open::<Entry>(p, opts.resume)?;
            (Some(log), entries)
        }
        None if !offline || opts.resume => {
            return Err(invalid("External calls and resume require a checkpoint"));
        }
        None => (None, vec![]),
    };
    if history.len() % 2 != 0 || history.len() / 2 > opts.max_calls {
        return Err(invalid(
            "Unfinished attempt or incompatible call limit. Check usage before starting a new run",
        ));
    }
    let identity = provider.identity();
    let run = json!({"suite":SUITE,"identity":identity,"seed":opts.seed,"arm":opts.arm,"repairs":opts.repairs,"offline":offline});
    let mut report = Report {
        suite: SUITE,
        identity,
        arm: opts.arm,
        seed: opts.seed,
        planned: opts.limit,
        completed: 0,
        first_valid: 0,
        first_correct: 0,
        repaired: 0,
        correct: 0,
        calls: 0,
        inference_calls: 0,
        cached_calls: 0,
        usage: Usage::default(),
        unknown_usage_calls: 0,
        cash_spend_usd: offline.then_some(0.),
        subscription_allowance_used: offline.then_some(0.),
        rates_per_million: opts.rates,
        api_equivalent_usd: None,
        infrastructure_cost_usd: None,
        stop: Stop::Complete,
        attempts: vec![],
    };
    let mut stored = history.into_iter();
    'tasks: for i in order(opts.seed).into_iter().take(opts.limit) {
        let p = &PROBES[i];
        let mut correction = None;
        for repair in 0..=opts.repairs {
            let index = report.calls;
            let request = p.prompt(opts.arm, correction.as_ref().map(|(a, b)| (a, b)));
            let start = Entry::Start {
                run: run.clone(),
                index,
                prompt: json!(&request),
            };
            let (elapsed_ms, completion) = if let Some(record) = stored.next() {
                if start != record {
                    return Err(invalid(
                        "Request, model, prompt or experiment settings changed",
                    ));
                }
                let Some(Entry::Finish {
                    index: idx,
                    elapsed_ms,
                    completion,
                }) = stored.next()
                else {
                    return Err(invalid("Unpaired experiment records"));
                };
                if idx != index {
                    return Err(invalid("Checkpoint sequence mismatch"));
                }
                report.cached_calls += 1;
                (elapsed_ms, completion)
            } else {
                if report.calls >= opts.max_calls {
                    report.stop = Stop::Calls;
                    break 'tasks;
                }
                if report.usage.total() >= opts.stop_tokens {
                    report.stop = Stop::Tokens;
                    break 'tasks;
                }
                if let Some(f) = &mut log {
                    f.append(&start)?
                }
                let before = Instant::now();
                let mut completion = provider.generate(&request);
                let elapsed = if offline {
                    0
                } else {
                    before.elapsed().as_millis() as u64
                };
                if completion.usage.is_some_and(|u| !u.valid()) {
                    completion = Completion::failed(Failure::Protocol);
                }
                if completion
                    .result
                    .as_ref()
                    .is_ok_and(|answer| answer.to_string().len() > MAX_ANSWER)
                {
                    completion.result = Err(Failure::Protocol);
                }
                if let Some(f) = &mut log {
                    f.append(&Entry::Finish {
                        index,
                        elapsed_ms: elapsed,
                        completion: completion.clone(),
                    })?
                }
                (elapsed, completion)
            };
            report.calls += 1;
            report.inference_calls += usize::from(!offline);
            match completion.usage {
                Some(u) if u.valid() => report.usage.add(u),
                None => report.unknown_usage_calls += 1,
                _ => return Err(invalid("Invalid token counts in checkpoint")),
            }
            let mut attempt = Attempt {
                task: p.id,
                repair,
                prompt_bytes: request.text.len(),
                elapsed_ms,
                usage: completion.usage,
                answer: None,
                diagnostic: None,
                failure: None,
                correct: false,
            };
            let answer = match completion.result {
                Err(failure) => {
                    attempt.failure = Some(failure);
                    report.attempts.push(attempt);
                    report.stop = Stop::Provider(failure);
                    break 'tasks;
                }
                Ok(a) if a.to_string().len() <= MAX_ANSWER => a,
                Ok(_) => return Err(invalid("Oversized cached response")),
            };
            attempt.answer = Some(answer.clone());
            let mut done = true;
            match p.grade(opts.arm, &answer) {
                Ok(correct) => {
                    attempt.correct = correct;
                    report.first_valid += usize::from(repair == 0);
                    report.first_correct += usize::from(repair == 0 && correct);
                    report.repaired += usize::from(repair > 0 && correct);
                    report.correct += usize::from(correct);
                }
                Err(d) => {
                    let diagnostic = json!(d);
                    attempt.diagnostic = Some(diagnostic.clone());
                    correction = Some((answer, diagnostic));
                    done = repair == opts.repairs;
                }
            }
            report.attempts.push(attempt);
            report.completed += usize::from(done);
            if report.unknown_usage_calls > 0 {
                report.stop = Stop::UnknownUsage;
                break 'tasks;
            }
            if done {
                break;
            }
        }
    }
    if stored.next().is_some() {
        return Err(invalid(
            "Extra attempts after run. Check the limit and checkpoint",
        ));
    }
    if report.unknown_usage_calls == 0 {
        report.api_equivalent_usd = opts.rates.and_then(|r| r.estimate(report.usage));
    }
    Ok(report)
}
