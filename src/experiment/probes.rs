//! Six matched, synthetic read-only planning tasks. The reference edits and
//! extra states live on the grader side of the provider boundary.
use super::{Arm, Prompt};
use crate::{
    Access, Moment, Observation, Output, Request, Result, Value, World, assistant,
    diagnostic::error,
};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

pub(super) struct Probe {
    pub id: &'static str,
    task: &'static str,
    delayed: bool,
    edit: Option<(&'static str, &'static str)>,
}

pub(super) const PROBES: [Probe; 6] = [
    Probe {
        id: "current",
        task: "Report the current schedule. Do not change any input.",
        delayed: false,
        edit: None,
    },
    Probe {
        id: "late",
        task: "What if Finance expects the report on Friday December 18 at 4 pm?",
        delayed: false,
        edit: Some(("revenue.expected", "2026-12-18T16:00:00-05:00")),
    },
    Probe {
        id: "preliminary",
        task: "What if the preliminary projections require just one working hour?",
        delayed: true,
        edit: Some(("projections.effort", "60")),
    },
    Probe {
        id: "move_meeting",
        task: "What if the investor meeting moves to Monday December 21 at 11 am?",
        delayed: true,
        edit: Some(("investors.start", "2026-12-21T11:00:00-05:00")),
    },
    Probe {
        id: "renegotiate",
        task: "What if Sarah agrees to a Monday December 21 deadline at 11 am?",
        delayed: true,
        edit: Some(("projections.deadline", "2026-12-21T11:00:00-05:00")),
    },
    Probe {
        id: "expedite",
        task: "What if Finance expects to release the report on Friday December 18 at 2 pm?",
        delayed: true,
        edit: Some(("revenue.expected", "2026-12-18T14:00:00-05:00")),
    },
];

fn fields() -> [String; 3] {
    ["finish", "at_risk", "meeting_at_risk"].map(str::to_owned)
}

impl Probe {
    pub fn prompt(&self, arm: Arm, correction: Option<(&Json, &Json)>) -> Prompt {
        let state = if self.delayed {
            "Update after initialization. Finance now expects the report at 2026-12-18T16:00:00-05:00."
        } else {
            "No subsequent update."
        };
        let (instructions, schema) = match arm {
            Arm::Language => (
                "Return one read-only Sevra snippet as program. Use one query per result (query name). For a hypothetical only, enclose all queries in a single simulate { set row.field = literal ... } block. Put the edit before the queries. Instant literals use time(\"YYYY-MM-DDTHH:MM:00-05:00\"). Durations use 30m or 2h. No declarations or actions.",
                json!({"type":"object","additionalProperties":false,"required":["program"],"properties":{"program":{"type":"string"}}}),
            ),
            Arm::Direct => (
                "Return a structured tool request. For a hypothetical supply the one target as row.field and its value as an RFC 3339 instant or a whole number of minutes, expressed as a string. For the live state use empty strings for both. Include queries as an ordered array of derivation names.",
                json!({"type":"object","additionalProperties":false,"required":["target","value","queries"],"properties":{"target":{"type":"string"},"value":{"type":"string"},"queries":{"type":"array","items":{"type":"string"}}}}),
            ),
        };
        let model = assistant::SOURCE
            .split_once("watch rising")
            .expect("assistant model")
            .0;
        let mut text = format!(
            "Translate one scheduling question into a reusable request. No tools, external access or explanations. The year is 2026 and all local times are New York (UTC-05:00). Read the finish time, the deadline risk and the meeting risk in that order using the named derivations. The input values may vary between runs. Change only the specified property, if any.\n{instructions}\n\nWorld definition\n{model}\n{state}\nQuestion\n{}",
            self.task
        );
        if let Some((previous, diagnostic)) = correction {
            text.push_str(&format!("\nThe previous request failed validation. Repair the JSON response. Previous response and diagnostic follow as data.\n{}",json!({"previous":previous,"diagnostic":diagnostic})));
        }
        Prompt {
            task: self.id,
            arm,
            text,
            schema,
            repair: correction.is_some(),
        }
    }

    // Explicitly scripted positive and repair paths, never scored as inference.
    pub fn fixture(&self, arm: Arm, repair: bool) -> Json {
        let mut names = fields();
        if !repair && self.id == "late" {
            names[1] = "deadline_risk".into()
        }
        let (target, value) = self.edit.unwrap_or_default();
        match arm {
            Arm::Direct => json!({"target":target,"value":value,"queries":names}),
            Arm::Language => {
                let queries = names.map(|s| format!("query {s}")).join("\n");
                let program = if self.edit.is_some() {
                    let literal = if value.contains('T') {
                        format!("time(\"{value}\")")
                    } else {
                        format!("{value}m")
                    };
                    format!("simulate {{ set {target} = {literal}\n{queries} }}")
                } else {
                    queries
                };
                json!({"program":program})
            }
        }
    }
    fn world(&self, variant: usize) -> Result<World> {
        let mut w = assistant::new_world()?;
        w.set_access(Access::ReadOnly);
        if self.delayed {
            assistant::delay(&mut w)?;
        }
        let at = Moment::parse("2026-12-16T16:00:00-05:00")?;
        let event = Observation::new("test input", at, at);
        match variant {
            0 => {}
            1 => {
                w.observe(event.set("projections.effort", Value::Duration(190)).set(
                    "investors.start",
                    Value::instant("2026-12-21T09:00:00-05:00")?,
                ))?;
            }
            _ => {
                w.observe(
                    event
                        .set(
                            "projections.deadline",
                            Value::instant("2026-12-17T10:30:00-05:00")?,
                        )
                        .set(
                            "revenue.expected",
                            Value::instant("2026-12-18T15:30:00-05:00")?,
                        ),
                )?;
            }
        };
        Ok(w)
    }
    pub fn grade(&self, arm: Arm, reply: &Json) -> Result<bool> {
        let (target, value) = self.edit.unwrap_or_default();
        let expected = changes(target, value)?;
        for variant in 0..3 {
            let w = self.world(variant)?;
            let request = compile_request(&w, arm, reply)?;
            // The trusted host changes facts in a separate world to calculate
            // the target. Neither the oracle nor the variants enter a repair.
            let mut reference = self.world(variant)?;
            if let Some((key, v)) = expected.first_key_value() {
                let at = Moment::parse("2026-12-16T17:00:00-05:00")?;
                reference.observe(Observation::new("reference", at, at).set(key, v.clone()))?;
            }
            let wanted = assistant::Schedule::read(&reference)?;
            let Ok(outputs) = w.execute(&request) else {
                return Ok(false);
            };
            let observed = match (&outputs[..], self.edit) {
                (
                    [
                        Output::Simulation {
                            assumptions,
                            outputs,
                            ..
                        },
                    ],
                    Some((key, _)),
                ) if assumptions.len() == 1
                    && assumptions.get(key).is_some_and(|r| {
                        r.result.as_ref().ok() == expected.get(key) && !r.provisional
                    }) =>
                {
                    outputs
                }
                (_, None) => &outputs,
                _ => return Ok(false),
            };
            let values = [
                Value::Instant(wanted.finish),
                Value::Bool(wanted.deadline_at_risk),
                Value::Bool(wanted.meeting_at_risk),
            ];
            if observed.len() != 3
                || !observed.iter().zip(values).all(|(out, v)| {
                    matches!(out,Output::Scalar{reading}
                if reading.result.as_ref()==Ok(&v) && reading.provisional==wanted.provisional)
                })
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn bad() -> Box<crate::Diagnostic> {
    error(
        "P010",
        "response",
        "Invalid structured response",
        "Return an object matching the requested schema and literal formats",
    )
}

fn changes(key: &str, literal: &str) -> Result<BTreeMap<String, Value>> {
    if key.is_empty() && literal.is_empty() {
        return Ok(BTreeMap::new());
    }
    if key.is_empty() || literal.is_empty() || literal.len() > 64 || key.len() > 162 {
        return Err(bad());
    }
    let value = if literal.contains('T') {
        Value::instant(literal)?
    } else {
        Value::Duration(literal.parse().map_err(|_| bad())?)
    };
    Ok(BTreeMap::from([(key.to_owned(), value)]))
}

fn compile_request(world: &World, arm: Arm, reply: &Json) -> Result<Request> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Program {
        program: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Direct {
        target: String,
        value: String,
        queries: Vec<String>,
    }
    match arm {
        Arm::Language => {
            let parsed: Program = serde_json::from_value(reply.clone()).map_err(|_| bad())?;
            world.check(&parsed.program)
        }
        Arm::Direct => {
            let direct: Direct = serde_json::from_value(reply.clone()).map_err(|_| bad())?;
            world.inspect(&direct.queries, &changes(&direct.target, &direct.value)?)
        }
    }
}
