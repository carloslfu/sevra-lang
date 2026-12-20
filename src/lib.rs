//! Sevra compiles small world models into a bounded, deterministic interpreter.
//! The host owns time, evidence, approval and access. An agent supplies a
//! request to a world the host has already selected.
//!
//! ```rust
//! use sevra::{Access, Moment, Observation, Value, World, compile};
//!
//! # fn main() -> sevra::Result<()> {
//! let source = "entity Bin { units: Int } let bin = Bin { units: 7 }
//!               derive low = bin.units < 5";
//! let start = Moment::parse("2026-12-17T12:00:00Z")?;
//! let mut world = World::memory(compile(source, Access::ReadOnly)?, start, Access::ReadOnly)?;
//! world.read("simulate { set bin.units = 3 query low }")?;
//! assert_eq!(world.revision(), 0);
//! let event = Observation::new("count", start, start).set("bin.units", Value::Int(4));
//! let delta = world.observe(event)?;
//! assert_eq!(delta.recomputed, ["low"]);
//! assert_eq!(world.scalar("low")?.result, Ok(Value::Bool(true)));
//! # Ok(()) }
//! ```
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
