mod check;
mod functions;
mod lexer;
mod syntax;
use crate::{Location, Value, value::Type};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub use check::compile;
pub(crate) use check::{check_insert, check_requests};
pub(crate) use functions::apply;

/// Assigned by the embedding host. The language cannot create capabilities.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    #[default]
    ReadOnly,
    /// Can build drafts and request delivery to a local simulated outbox.
    MockMail,
}

/// Opaque checked module. The source is recompiled on recovery.
#[derive(Debug)]
pub struct Program {
    pub(crate) source: Arc<str>,
    pub(crate) scope: Scope,
    pub(crate) initial: Vec<Record>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) watches: Vec<(String, String)>,
    pub(crate) commands: Vec<Instruction>,
}
impl Program {
    pub fn source(&self) -> &str {
        &self.source
    }
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Scope {
    pub schemas: BTreeMap<String, BTreeMap<String, Type>>,
    pub entities: BTreeSet<String>,
    pub symbols: BTreeMap<String, Type>,
    pub actions: BTreeMap<String, String>,
}
#[derive(Debug)]
pub(crate) struct Record {
    pub name: String,
    pub kind: String,
    pub fields: BTreeMap<String, Value>,
}
#[derive(Debug)]
pub(crate) struct Rule {
    pub name: String,
    pub expression: Expr,
    pub artifact: bool,
    pub guard: Option<Expr>,
}
#[derive(Debug)]
pub(crate) enum Instruction {
    Query(Expr),
    Select {
        kind: String,
        filter: Option<Expr>,
        fields: Vec<Expr>,
    },
    Explain(Expr),
    Simulate {
        edits: Vec<(String, Expr)>,
        queries: Vec<Instruction>,
    },
    Build(String),
    Send(String),
}
#[derive(Debug)]
pub(crate) struct Expr {
    pub at: Location,
    pub ty: Type,
    pub op: Op,
}
#[derive(Debug)]
pub(crate) enum Op {
    Literal(Value),
    Local,
    Read(String),
    Field(Box<Expr>, String),
    Call(Function, Vec<Expr>),
    Count(String, Box<Expr>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Function {
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Not,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    If,
    Show,
    Forecast,
    Confirmed,
    Require,
    Body,
    Finish,
    Now,
}

impl Scope {
    pub fn field(&self, kind: &str, name: &str) -> Option<&Type> {
        self.schemas.get(kind)?.get(name)
    }
}
