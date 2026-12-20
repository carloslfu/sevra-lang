//! Browser entry point. Every run gets a fresh world with no filesystem,
//! network or wall clock. The only effect is a simulated delivery.
use crate::{Access, Moment, Result, World, assistant, compile, diagnostic::error};
use serde_json::{Value, json};

fn run(mode: &str, source: &str) -> Result<Value> {
    if mode == "program" {
        let w = World::memory(
            compile(source, Access::ReadOnly)?,
            Moment::parse(assistant::INITIAL)?,
            Access::ReadOnly,
        )?;
        return Ok(json!({"outputs":w.run()?}));
    }
    let mut w = assistant::new_world()?;
    if mode == "schedule" {
        return Ok(json!({"outputs":w.read(source)?}));
    }
    if !matches!(mode, "approved" | "stale" | "renewed") {
        return Err(error(
            "P001",
            "playground",
            "Unknown example",
            "Choose a supported example",
        ));
    }
    let expiry = Moment::parse("2026-12-18T17:00:00-05:00")?;
    assistant::receive(&mut w, 12, Moment::parse("2026-12-18T10:00:00-05:00")?)?;
    w.advance(assistant::Schedule::read(&w)?.finish)?;
    assistant::generate(&mut w)?;
    assistant::review(&mut w, expiry)?;
    if mode != "approved" {
        assistant::receive(&mut w, 13, Moment::parse("2026-12-18T12:30:00-05:00")?)?;
    }
    if mode == "renewed" {
        w.advance(assistant::Schedule::read(&w)?.finish)?;
        assistant::generate(&mut w)?;
        assistant::review(&mut w, expiry)?;
    }
    let request = w.check(source)?;
    if request.is_delivery() {
        let pending = w.prepare(&request, "preview")?;
        let receipt = w.commit(&pending)?;
        return Ok(json!({"receipt":receipt,"outbox":w.outbox().len()}));
    }
    Ok(json!({"outputs":w.execute(&request)?}))
}

/// Return serialized, structured output or a diagnostic for a sandboxed browser worker.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
pub fn playground(mode: &str, source: &str) -> String {
    match run(mode, source) {
        Ok(output) => output.to_string(),
        Err(e) => json!({"error":e}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web_examples_run_the_real_checker_and_transaction() {
        let eval = |m: &str, s: &str| serde_json::from_str::<Value>(&playground(m, s)).unwrap();
        assert_eq!(
            eval("approved", "commit send(mail, investor_email)")["error"]["code"],
            "E021"
        );
        assert_eq!(eval("approved", "commit deliver")["outbox"], 1);
        assert_eq!(eval("stale", "commit deliver")["error"]["code"], "R021");
        assert!(
            eval("renewed", "commit deliver")["receipt"]["delivery"]["body"]
                .as_str()
                .unwrap()
                .contains("v13")
        );
        assert_eq!(
            eval("program", "derive a = 2 * 3 query a")["outputs"][0]["reading"]["result"]["Ok"]["value"],
            6
        );
        assert!(
            eval(
                "schedule",
                "simulate { set projections.effort = 1h query finish }"
            )["outputs"]
                .is_array()
        );
    }
}
