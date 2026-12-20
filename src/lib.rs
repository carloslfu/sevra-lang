//! Sevra compiles small world models into a bounded, deterministic interpreter.
mod diagnostic;
mod language;
mod value;
pub use diagnostic::{Diagnostic, Location, Result};
pub use language::{Access, Program, compile};
pub use value::{Moment, Value};
mod engine;
pub use engine::*;
pub mod assistant;
#[cfg(feature = "cli")]
pub mod evaluation;
#[cfg(feature = "cli")]
pub mod experiment;
#[cfg(feature = "cli")]
pub mod mcp;
#[cfg(feature = "web")]
pub mod playground;
