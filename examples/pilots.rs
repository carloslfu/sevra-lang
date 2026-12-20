//! Verify public releases and choose held-out calibration and pilot IDs. No
//! model requests. No gold, simulator instructions or history in the manifest.
#[path = "pilots/retrieval.rs"]
mod retrieval;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SET_A: (&str, &str) = (
    "set_a.jsonl",
    "2cbb598864ce1b6f41c9366c142c9d06036b568c3054dbae139fbc90e8e3b592",
);
const SET_B: (&str, &str) = (
    "set_b.jsonl",
    "97721b1e73ec627ea5537f637174d772f51c9b27ab8dfb818dbf15be0a15bac1",
);
const LME: (&str, &str) = (
    "longmemeval_s_cleaned.json",
    "d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442",
);
const BANK: (&str, &str) = (
    "tasks.json",
    "213c7f3e6dc0420b1184ee271e39e38c6ece3c43edfa362db49a560828ebd543",
);

fn verified(dir: &Path, (file, expected): (&str, &str)) -> Result<BufReader<File>> {
    let mut f = File::open(dir.join(file))?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let mut digest = String::with_capacity(64);
    for byte in hash.finalize() {
        use std::fmt::Write;
        write!(digest, "{byte:02x}")?;
    }
    if digest != expected {
        return Err(format!("Release checksum mismatch for {file}").into());
    }
    f.rewind()?;
    Ok(BufReader::new(f))
}

#[derive(Deserialize)]
struct StateMem {
    scenario: String,
    scenario_families: Vec<String>,
}
#[derive(Deserialize)]
struct LongMem {
    question_id: String,
    question_type: String,
}
#[derive(Deserialize)]
struct Banking {
    id: String,
    user_tools: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
struct Unit {
    id: String,
    probes: usize,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct Split {
    name: String,
    total_units: usize,
    total_probes: usize,
    calibration: Unit,
    selected: Vec<Unit>,
}

struct Rng(u64);
impl Rng {
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            items.swap(i, ((self.0 >> 32) as usize) % (i + 1))
        }
    }
}

fn select(name: &str, rows: Vec<(String, String)>, n: usize, rng: &mut Rng) -> Result<Split> {
    let total_probes = rows.len();
    let mut units = BTreeMap::<String, (String, usize)>::new();
    for (id, stratum) in rows {
        let entry = units.entry(id).or_insert_with(|| (stratum.clone(), 0));
        if entry.0 != stratum {
            return Err("Inconsistent sampling unit".into());
        }
        entry.1 += 1;
    }
    let total_units = units.len();
    if n == 0 || n >= total_units {
        return Err("Insufficient units for calibration and pilot".into());
    }
    let mut rows: Vec<_> = units.into_iter().collect();
    rng.shuffle(&mut rows);
    // A disjoint dry run never contributes to the selected sample.
    let (id, (_, probes)) = rows.pop().unwrap();
    let calibration = Unit { id, probes };
    let mut groups = BTreeMap::<String, Vec<Unit>>::new();
    for (id, (stratum, probes)) in rows {
        groups.entry(stratum).or_default().push(Unit { id, probes })
    }
    // First visit every nonempty stratum, then sample the largest proportional
    // deficit. This intentionally favors coverage over an unbiased score.
    let mut bins: Vec<_> = groups.into_values().map(|v| (v.len(), v)).collect();
    rng.shuffle(&mut bins);
    let mut selected = vec![];
    for _ in 0..n {
        let (_, bucket) = bins
            .iter_mut()
            .filter(|(_, v)| !v.is_empty())
            .max_by_key(|(size, v)| {
                let drawn = size - v.len();
                (
                    drawn == 0,
                    (*size * n) as i64 - (drawn * (total_units - 1)) as i64,
                )
            })
            .unwrap();
        selected.push(bucket.pop().unwrap());
    }
    rng.shuffle(&mut selected);
    let ids = selected.iter().map(|v| &v.id).collect::<BTreeSet<_>>();
    if ids.len() != n || ids.contains(&calibration.id) {
        return Err("Overlapping samples".into());
    }
    Ok(Split {
        name: name.into(),
        total_units,
        total_probes,
        calibration,
        selected,
    })
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().unwrap_or_else(|| "runs/data".into()));
    let seed = args.next().map_or(Ok(42), |s| s.parse())?;
    let mut rng = Rng(seed);
    let mut splits = vec![];
    for (name, file) in [("StateMemBench A", SET_A), ("StateMemBench B", SET_B)] {
        let mut rows = vec![];
        for line in verified(&dir, file)?.lines() {
            let p: StateMem = serde_json::from_str(&line?)?;
            rows.push((p.scenario, p.scenario_families.join("+")));
        }
        splits.push(select(name, rows, 10, &mut rng)?);
    }
    let lme: Vec<LongMem> = serde_json::from_reader(verified(&dir, LME)?)?;
    let rows = lme
        .into_iter()
        .map(|p| {
            let bucket = if p.question_id.ends_with("_abs") {
                "abstention".into()
            } else {
                p.question_type
            };
            (p.question_id, bucket)
        })
        .collect();
    splits.push(select("LongMemEval-S cleaned", rows, 20, &mut rng)?);
    let tasks: Vec<Banking> = serde_json::from_reader(verified(&dir, BANK)?)?;
    let rows = tasks
        .into_iter()
        .map(|t| (t.id, t.user_tools.len().to_string()))
        .collect();
    splits.push(select("Banking knowledge", rows, 20, &mut rng)?);
    let counts = [(190, 190), (44, 132), (500, 500), (97, 97)];
    if !splits
        .iter()
        .map(|s| (s.total_units, s.total_probes))
        .eq(counts)
    {
        return Err("Unexpected population counts".into());
    }
    let manifest = match args.next().as_deref() {
        Some("--retrieval") => retrieval::diagnose(&dir, &splits, seed)?,
        None => serde_json::json!({"kind":"selection_only","seed":seed,"splits":splits}),
        _ => return Err("Expected optional --retrieval".into()),
    };
    println!("{}", serde_json::to_string_pretty(&manifest)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deterministic_grouping_without_mixing_calibration_and_pilot() {
        let rows = (0..16)
            .flat_map(|i| vec![(i.to_string(), (i % 3).to_string()); 3])
            .collect::<Vec<_>>();
        let sample = |seed| select("example", rows.clone(), 8, &mut Rng(seed)).unwrap();
        let split = sample(42);
        assert_eq!(split, sample(42));
        assert_ne!(split, sample(5));
        assert!(
            split
                .selected
                .iter()
                .all(|u| u.probes == 3 && u.id != split.calibration.id)
        );
        assert_eq!(
            split
                .selected
                .iter()
                .map(|u| u.id.parse::<usize>().unwrap() % 3)
                .collect::<BTreeSet<_>>()
                .len(),
            3
        );
        assert!(select("invalid", rows, 16, &mut Rng(0)).is_err());
    }
    #[test]
    fn rejects_a_changed_download() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SET_A.0), "{}\n").unwrap();
        assert!(verified(dir.path(), SET_A).is_err());
    }
}
