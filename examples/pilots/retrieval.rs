//! Offline context coverage. This never scores an answer. The ranker sees
//! only the question and unmarked turn content, including assistant turns.
use super::{
    BTreeMap, BTreeSet, BufRead, Deserialize, LME, Path, Result, SET_A, SET_B, Split, verified,
};
use serde::{
    Deserializer,
    de::{SeqAccess, Visitor},
};
use serde_json::{Value, json};
use std::fmt;

fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

// BM25 on one history at a time. Query term frequency is binary. In a tie,
// prefer the more recent session. There is no global index or IDF leakage.
fn rank(question: &str, sessions: &[String]) -> Vec<usize> {
    let q: BTreeSet<_> = tokens(question).collect();
    let mut lengths = vec![];
    let mut counts = vec![];
    let mut df = BTreeMap::new();
    for doc in sessions {
        let mut terms = BTreeMap::new();
        let mut n = 0;
        for t in tokens(doc) {
            n += 1;
            if q.contains(&t) {
                *terms.entry(t).or_insert(0usize) += 1;
            }
        }
        for t in terms.keys() {
            *df.entry(t.clone()).or_insert(0usize) += 1;
        }
        lengths.push(n);
        counts.push(terms);
    }
    let n = sessions.len() as f64;
    let mean = lengths.iter().sum::<usize>().max(1) as f64 / n;
    let mut scores = vec![];
    for (i, doc) in counts.iter().enumerate() {
        let mut score = 0.;
        for (term, &count) in doc {
            let d = df[term] as f64;
            let tf = count as f64;
            let weight = (1. + (n - d + 0.5) / (d + 0.5)).ln();
            score += weight * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * lengths[i] as f64 / mean));
        }
        scores.push((score, i))
    }
    scores.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    scores.into_iter().map(|(_, i)| i).collect()
}

#[derive(Default)]
struct Metric {
    recall: f64,
    all: usize,
}
impl Metric {
    fn accumulate(&mut self, order: &[usize], k: usize, labels: &BTreeSet<usize>) {
        let hits = order
            .iter()
            .take(k)
            .filter(|idx| labels.contains(idx))
            .count();
        self.recall += hits as f64 / labels.len() as f64;
        self.all += usize::from(hits == labels.len());
    }
    fn report(&self, count: usize) -> Value {
        json!({"mean_recall":(count>0).then(||self.recall/count as f64),"full_coverage":self.all})
    }
}
#[derive(Default)]
struct Table {
    probes: usize,
    labeled: usize,
    recent: [Metric; 2],
    lexical: [Metric; 2],
}
impl Table {
    fn score(&mut self, q: &str, sessions: &[String], labels: BTreeSet<usize>) -> Result<()> {
        self.probes += 1;
        if labels.is_empty() {
            return Ok(());
        }
        if !labels.iter().all(|i| *i < sessions.len()) {
            return Err("Invalid session label".into());
        }
        let recent: Vec<_> = (0..sessions.len()).rev().collect();
        let lexical = rank(q, sessions);
        self.labeled += 1;
        for (idx, k) in [5, 10].into_iter().enumerate() {
            self.recent[idx].accumulate(&recent, k, &labels);
            self.lexical[idx].accumulate(&lexical, k, &labels);
        }
        Ok(())
    }
    fn finish(&self, split: &Split) -> Result<Value> {
        if self.probes != split.selected.iter().map(|u| u.probes).sum::<usize>() {
            return Err("Incomplete retrieval sample".into());
        }
        Ok(
            json!({"split":split.name,"probes":self.probes,"labeled":self.labeled,
            "recent_5":self.recent[0].report(self.labeled),"bm25_5":self.lexical[0].report(self.labeled),
            "recent_10":self.recent[1].report(self.labeled),"bm25_10":self.lexical[1].report(self.labeled)}),
        )
    }
}
#[derive(Deserialize)]
struct Turn {
    turn: String,
    content: String,
}
#[derive(Deserialize)]
struct StateProbe {
    scenario: String,
    question: String,
    transcript: Vec<Turn>,
    event_sessions: Vec<usize>,
    n_sessions: usize,
}
fn state(dir: &Path, split: &Split, file: (&str, &str)) -> Result<Value> {
    let mut table = Table::default();
    for row in verified(dir, file)?.lines() {
        let r: StateProbe = serde_json::from_str(&row?)?;
        if !split.selected.iter().any(|u| u.id == r.scenario) {
            continue;
        }
        let mut docs = vec![String::new(); r.n_sessions];
        for turn in r.transcript {
            let (session, _) = turn.turn.split_once('.').ok_or("Invalid turn index")?;
            let index = session
                .parse::<usize>()?
                .checked_sub(1)
                .ok_or("Invalid session")?;
            let doc = docs.get_mut(index).ok_or("Missing session")?;
            doc.push_str(&turn.content);
            doc.push('\n');
        }
        let labels = r
            .event_sessions
            .into_iter()
            .map(|n| n.checked_sub(1).ok_or("Bad event index"))
            .collect::<std::result::Result<_, _>>()?;
        table.score(&r.question, &docs, labels)?;
    }
    table.finish(split)
}

// Stream the large JSON array. Deliberately omit answers and has_answer.
#[derive(Deserialize)]
struct Text {
    content: String,
}
#[derive(Deserialize)]
struct LongProbe {
    question_id: String,
    question: String,
    haystack_session_ids: Vec<String>,
    haystack_sessions: Vec<Vec<Text>>,
    answer_session_ids: Vec<String>,
}
struct LongVisitor<'a>(&'a Split);
impl<'de> Visitor<'de> for LongVisitor<'_> {
    type Value = Table;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a LongMemEval array")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Table, A::Error> {
        use serde::de::Error;
        let mut table = Table::default();
        while let Some(r) = seq.next_element::<LongProbe>()? {
            if !self.0.selected.iter().any(|u| u.id == r.question_id) {
                continue;
            }
            // The LongMemEval retrieval protocol excludes abstention items
            // even when the JSON still includes answer_session_ids.
            if r.question_id.ends_with("_abs") {
                table.probes += 1;
                continue;
            }
            if r.haystack_sessions.len() != r.haystack_session_ids.len() {
                return Err(A::Error::custom("Session count mismatch"));
            }
            let docs: Vec<_> = r
                .haystack_sessions
                .into_iter()
                .map(|s| {
                    s.into_iter()
                        .map(|t| t.content)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .collect();
            let labels = r
                .answer_session_ids
                .iter()
                .map(|id| {
                    r.haystack_session_ids
                        .iter()
                        .position(|s| s == id)
                        .ok_or_else(|| A::Error::custom("Unknown evidence session"))
                })
                .collect::<std::result::Result<_, _>>()?;
            table
                .score(&r.question, &docs, labels)
                .map_err(A::Error::custom)?;
        }
        Ok(table)
    }
}

pub(super) fn diagnose(dir: &Path, splits: &[Split], seed: u64) -> Result<Value> {
    let a = state(dir, &splits[0], SET_A)?;
    let b = state(dir, &splits[1], SET_B)?;
    let mut parser = serde_json::Deserializer::from_reader(verified(dir, LME)?);
    let lme = parser
        .deserialize_seq(LongVisitor(&splits[2]))?
        .finish(&splits[2])?;
    Ok(
        json!({"kind":"retrieval_diagnostic_only","seed":seed,"inference_calls":0,"splits":[a,b,lme]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_abstention_even_with_a_populated_label() {
        let split = super::super::select(
            "tiny",
            vec![("a_abs".into(), "x".into()), ("b_abs".into(), "x".into())],
            1,
            &mut super::super::Rng(1),
        )
        .unwrap();
        let data = json!([{"question_id":split.selected[0].id, "question":"missing",
            "haystack_sessions":[[{"content":"sample"}]],"haystack_session_ids":["S"],"answer_session_ids":["S"]}]);
        let t = data.deserialize_seq(LongVisitor(&split)).unwrap();
        assert_eq!(t.probes, 1);
        assert_eq!(t.labeled, 0);
    }
    #[test]
    fn recent_tie_break_and_non_contiguous_evidence() {
        let docs = ["first match", "a", "b", "MATCH", "c", "d", "e"].map(str::to_owned);
        let ordering = rank("match", &docs);
        assert_eq!(ordering, [3, 0, 6, 5, 4, 2, 1]);
        let mut t = Table::default();
        t.score("match", &docs, BTreeSet::from([0, 3])).unwrap();
        assert_eq!(t.recent[0].recall, 0.5);
        assert_eq!(t.lexical[0].all, 1);
        t.score("question", &docs, BTreeSet::new()).unwrap();
        assert_eq!(t.labeled, 1);
        assert_eq!(t.probes, 2);
    }
}
