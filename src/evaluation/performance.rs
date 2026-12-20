//! Descriptive timings, intentionally separate from the deterministic grader.
use super::bench_error;
use crate::{Access, Moment, Observation, Result, Value, World, assistant, compile};
use serde::Serialize;
use std::{hint::black_box, time::Instant};

#[derive(Debug, Serialize)]
pub struct LatencyUs {
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
}
#[derive(Debug, Serialize)]
pub struct Sample {
    pub rows: usize,
    pub rules: usize,
    pub affected: usize,
    pub fan_in: usize,
    pub compile_us: LatencyUs,
    pub startup_us: LatencyUs,
    pub query_us: LatencyUs,
    pub simulation_us: LatencyUs,
    pub update_us: LatencyUs,
    pub full_reference_us: LatencyUs,
    pub update_per_second: f64,
}
#[derive(Debug, Serialize)]
pub struct Timings {
    pub iterations: usize,
    pub release: bool,
    pub graphs: Vec<Sample>,
    pub durable_write_us: LatencyUs,
    pub reopen_us: LatencyUs,
    pub journal_bytes: u64,
}
fn measure<T>(times: &mut Vec<u64>, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    let answer = black_box(f()?);
    times.push(start.elapsed().as_nanos() as u64);
    Ok(answer)
}
fn summarize(mut values: Vec<u64>) -> LatencyUs {
    values.sort_unstable();
    let p = |rank: usize| values[(values.len() * rank).div_ceil(100) - 1] as f64 / 1000.;
    LatencyUs {
        p50: p(50),
        p95: p(95),
        p99: p(99),
    }
}
fn program(n: usize, affected: usize, fan_in: usize) -> String {
    let mut src = String::from("entity Row { amount: Int }\nlet source = Row { amount: 1 }\n");
    for i in 0..n {
        src.push_str(&format!("let r{i} = Row {{ amount: {i} }}\n"));
        let mut parts = vec![if i < affected {
            "source.amount".to_owned()
        } else {
            format!("r{i}.amount")
        }];
        for j in 1..fan_in {
            parts.push(format!("r{}.amount", (i + j) % n));
        }
        src.push_str(&format!("derive d{i} = {} + 1\n", parts.join(" + ")));
    }
    src
}
fn graph(
    iterations: usize,
    n: usize,
    affected: usize,
    fan_in: usize,
    now: Moment,
) -> Result<Sample> {
    let src = program(n, affected, fan_in);
    let make = || compile(&src, Access::ReadOnly);
    let mut w = World::memory(make()?, now, Access::ReadOnly)?;
    let q = w.check("query d0")?;
    let preview = w.check("simulate { set source.amount = 99999 query d0 }")?;
    let (mut cp, mut create, mut query, mut sim, mut update, mut full) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    // Warm up the compiler, evaluator and allocator before sampling.
    for _ in 0..5 {
        black_box(make()?);
        black_box(w.execute(&q)?);
        black_box(w.execute(&preview)?);
    }
    for i in 1..=iterations {
        let compiled = measure(&mut cp, make)?;
        measure(&mut create, || {
            World::memory(compiled, now, Access::ReadOnly)
        })?;
        measure(&mut query, || w.execute(&q))?;
        measure(&mut sim, || w.execute(&preview))?;
        let at = now
            .plus(i as i64)
            .ok_or_else(|| bench_error("Clock overflow"))?;
        let o = Observation::new("sample", at, at).set("source.amount", Value::Int(i as i64 + 1));
        let d = measure(&mut update, || w.observe(o))?;
        let expected = measure(&mut full, || w.recompute_all())?;
        if d.recomputed.len() != affected || w.derived() != expected {
            return Err(bench_error("Invalid measurement, graph mismatch"));
        }
    }
    let rate = iterations as f64 * 1_000_000_000.0 / update.iter().sum::<u64>().max(1) as f64;
    Ok(Sample {
        rows: n + 1,
        rules: n,
        affected,
        fan_in,
        compile_us: summarize(cp),
        startup_us: summarize(create),
        query_us: summarize(query),
        simulation_us: summarize(sim),
        update_us: summarize(update),
        full_reference_us: summarize(full),
        update_per_second: rate,
    })
}
pub fn run(iterations: usize) -> Result<Timings> {
    if !(10..=2000).contains(&iterations) {
        return Err(bench_error("Use 10 to 2000 iterations"));
    }
    let now = Moment::parse(assistant::INITIAL)?;
    let mut graphs = vec![];
    for (size, affected, fan_in) in [
        (8, 1, 1),
        (64, 1, 1),
        (256, 1, 1),
        (256, 64, 1),
        (256, 256, 1),
        (256, 64, 4),
    ] {
        graphs.push(graph(iterations, size, affected, fan_in, now)?);
    }
    let dir = tempfile::tempdir().map_err(bench_error)?;
    let db = dir.path().join("perf.sqlite");
    let mut w = World::create(
        &db,
        compile(assistant::SOURCE, Access::ReadOnly)?,
        now,
        Access::ReadOnly,
    )?;
    let mut durable = vec![];
    let mut reopen = vec![];
    for i in 1..=iterations {
        let at = now
            .plus(i as i64)
            .ok_or_else(|| bench_error("Clock overflow"))?;
        let o = Observation::new("sample", at, at).set("revenue.expected", Value::Instant(at));
        measure(&mut durable, || w.observe(o))?;
    }
    for _ in 0..iterations {
        let recovered = measure(&mut reopen, || World::open(&db, Access::ReadOnly))?;
        if w.derived() != recovered.derived() {
            return Err(bench_error("Recovery mismatch"));
        }
    }
    Ok(Timings {
        iterations,
        release: !cfg!(debug_assertions),
        graphs,
        durable_write_us: summarize(durable),
        reopen_us: summarize(reopen),
        journal_bytes: db.metadata().map_err(bench_error)?.len(),
    })
}
