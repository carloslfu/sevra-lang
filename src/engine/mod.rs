mod evaluate;
mod journal;
mod reactive;
mod transaction;
mod world;

use crate::{
    Moment, Program, Value,
    diagnostic::error,
    language::{Instruction, Scope},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub use world::{Prepared, Request, World};
pub type Reads = BTreeMap<String, u64>;
type Map<T> = BTreeMap<String, T>;
type Answer = std::result::Result<Value, String>;

/// Readable names and types, without the values, host grants, or audit log.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Catalog {
    pub revision: u64,
    pub now: Moment,
    pub schemas: Map<Map<String>>,
    pub entities: Map<String>,
    pub derivations: Map<String>,
    pub artifacts: Vec<String>,
}

/// A host supplies the source and times. All updates in a batch share a revision.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Observation {
    pub source: String,
    pub effective: Moment,
    pub observed: Moment,
    pub changes: Map<Option<Value>>,
}
impl Observation {
    pub fn new(source: impl Into<String>, effective: Moment, observed: Moment) -> Self {
        Self {
            source: source.into(),
            effective,
            observed,
            changes: Map::new(),
        }
    }
    pub fn set(mut self, key: impl Into<String>, value: Value) -> Self {
        self.changes.insert(key.into(), Some(value));
        self
    }
    pub fn retract(mut self, key: impl Into<String>) -> Self {
        self.changes.insert(key.into(), None);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub revision: u64,
    pub effective: Moment,
    pub observed: Moment,
    pub source: String,
    /// Set only inside a simulation that copied a forecast into a field.
    pub provisional: bool,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cause {
    pub from: u64,
    pub to: u64,
    pub path: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Delta {
    pub revision: u64,
    pub changed: Vec<String>,
    pub recomputed: Vec<String>,
    pub invalidated: Map<Cause>,
    pub proposals: Vec<String>,
}
impl Delta {
    fn at(revision: u64) -> Self {
        Self {
            revision,
            changed: vec![],
            recomputed: vec![],
            invalidated: Map::new(),
            proposals: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reading {
    pub result: Answer,
    pub provisional: bool,
    pub inputs: Reads,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dependency {
    pub revision: u64,
    pub inputs: Reads,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fact: Option<Fact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalidation: Option<Cause>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Output {
    Scalar {
        reading: Reading,
    },
    Table {
        rows: Vec<Vec<Value>>,
        inputs: Reads,
        provisional: bool,
    },
    Explanation {
        reading: Reading,
        dependencies: Map<Dependency>,
    },
    Simulation {
        base: u64,
        /// Reads of each right hand side, in the original snapshot.
        assumptions: Map<Reading>,
        changes: Delta,
        outputs: Vec<Output>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub draft: String,
    pub generation: u64,
    pub reviewer: String,
    pub expires: Moment,
    pub revision: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Delivery {
    pub key: String,
    pub draft: String,
    pub body: String,
    pub approval: Approval,
    pub revision: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub delivery: Delivery,
    pub replayed: bool,
}

#[derive(Clone, Debug)]
struct Cell {
    reading: Reading,
    version: u64,
    stale: Option<Cause>,
}

#[derive(Clone, Default)]
struct Collection {
    version: u64,
    rows: Arc<BTreeSet<String>>,
}

#[derive(Clone)]
struct State {
    revision: u64,
    now: Moment,
    clock_revision: u64,
    scope: Arc<Scope>,
    facts: Map<Arc<Fact>>,
    membership: Map<Collection>,
    cells: Map<Arc<Cell>>,
    // Keys are actual properties, derived names, the clock or collection names.
    reverse: Arc<Map<Arc<BTreeSet<usize>>>>,
    edges: usize,
    approvals: Map<Approval>,
    outbox: Map<Arc<Delivery>>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Observe(Observation),
    Insert {
        source: String,
        at: Moment,
        declaration: String,
    },
    Advance {
        to: Moment,
    },
    Build {
        draft: String,
    },
    Approve(Approval),
    Deliver {
        key: String,
        draft: String,
        approval: u64,
        generation: u64,
    },
}

fn limit() -> Box<crate::Diagnostic> {
    error(
        "R090",
        "runtime",
        "Resource limit exceeded",
        "Narrow the query or reduce the world size",
    )
}
fn invalid(message: impl Into<String>) -> Box<crate::Diagnostic> {
    error(
        "R001",
        "runtime",
        message,
        "Check the world schema, values and explicit clock",
    )
}
fn bad_request() -> Box<crate::Diagnostic> {
    error(
        "R002",
        "runtime",
        "Unexpected request kind or world",
        "Compile this request against the current world and use the matching method",
    )
}
