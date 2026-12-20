use serde::Serialize;
use std::fmt;

/// One-based line and Unicode scalar column in source.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub stage: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    pub suggested_repair: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
}

pub type Result<T> = std::result::Result<T, Box<Diagnostic>>;

pub(crate) fn error(
    code: &'static str,
    stage: &'static str,
    msg: impl Into<String>,
    repair: impl Into<String>,
) -> Box<Diagnostic> {
    Box::new(Diagnostic {
        code,
        stage,
        message: msg.into(),
        location: None,
        expected: None,
        actual: None,
        suggested_repair: repair.into(),
        path: vec![],
    })
}
impl Diagnostic {
    pub(crate) fn at(mut self: Box<Self>, loc: Location) -> Box<Self> {
        self.location = Some(loc);
        self
    }
    pub(crate) fn types(
        mut self: Box<Self>,
        expected: impl ToString,
        actual: impl ToString,
    ) -> Box<Self> {
        self.expected = Some(expected.to_string());
        self.actual = Some(actual.to_string());
        self
    }
    pub(crate) fn via(mut self: Box<Self>, path: Vec<String>) -> Box<Self> {
        self.path = path;
        self
    }
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}]", self.code, self.stage)?;
        if let Some(loc) = self.location {
            write!(f, " at {}:{}", loc.line, loc.column)?;
        }
        write!(f, " {}", self.message)?;
        if let (Some(e), Some(a)) = (&self.expected, &self.actual) {
            write!(f, " (expected {e}, got {a})")?;
        }
        if !self.path.is_empty() {
            write!(f, " [{}]", self.path.join(" → "))?;
        }
        write!(f, ". {}", self.suggested_repair)
    }
}
impl std::error::Error for Diagnostic {}
