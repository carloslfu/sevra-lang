//! A deterministic host for the executive assistant example. All delivery is local.
use crate::{
    Access, Delta, Diagnostic, Moment, Observation, Output, Receipt, Result, Value, World, compile,
    diagnostic::error,
};
use serde::Serialize;
use std::fmt;

pub const SOURCE: &str = include_str!("../examples/assistant.world");
pub const INITIAL: &str = "2026-12-16T09:00:00-05:00";
pub const SEND: &str = "commit deliver";

pub fn new_world() -> Result<World> {
    World::memory(
        compile(SOURCE, Access::MockMail)?,
        Moment::parse(INITIAL)?,
        Access::MockMail,
    )
}
fn fail(reason: &str) -> Box<Diagnostic> {
    error(
        "D001",
        "demo",
        reason,
        "Check the assistant model and its trace",
    )
}
fn scalar(world: &World, key: &str) -> Result<Value> {
    world.scalar(key)?.result.map_err(|reason| fail(&reason))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Schedule {
    pub finish: Moment,
    pub provisional: bool,
    pub deadline_at_risk: bool,
    pub meeting_at_risk: bool,
}
impl Schedule {
    pub fn read(w: &World) -> Result<Self> {
        let data = w.read("query finish query at_risk query meeting_at_risk")?;
        Self::from_outputs(&data)
    }
    fn from_outputs(data: &[Output]) -> Result<Self> {
        if let [
            Output::Scalar { reading: a },
            Output::Scalar { reading: b },
            Output::Scalar { reading: c },
        ] = data
            && let (
                Ok(Value::Instant(finish)),
                Ok(Value::Bool(deadline_at_risk)),
                Ok(Value::Bool(meeting_at_risk)),
            ) = (&a.result, &b.result, &c.result)
        {
            Ok(Self {
                finish: *finish,
                provisional: a.provisional,
                deadline_at_risk: *deadline_at_risk,
                meeting_at_risk: *meeting_at_risk,
            })
        } else {
            Err(fail("Expected a complete schedule"))
        }
    }
}
impl fmt::Display for Schedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flag = |risk| if risk { "at risk" } else { "on time" };
        write!(
            f,
            "{} ({})  ·  deadline {}  ·  meeting {}",
            self.finish,
            if self.provisional {
                "forecast"
            } else {
                "confirmed input"
            },
            flag(self.deadline_at_risk),
            flag(self.meeting_at_risk)
        )
    }
}

#[derive(Debug, Clone, Serialize, Eq, PartialEq)]
pub struct Alternative {
    pub proposal: String,
    pub code: String,
    pub outcome: Schedule,
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Demo {
    pub initial: Schedule,
    pub delayed: Schedule,
    pub delay: Delta,
    pub alternatives: Vec<Alternative>,
    pub simulation_isolated: bool,
    pub static_rejection: Box<Diagnostic>,
    pub approved_v12: String,
    pub updated: Delta,
    pub unrelated_preserved: bool,
    pub blocked: Box<Diagnostic>,
    pub reason: Vec<Output>,
    pub recovered: Receipt,
    pub replay: Receipt,
    pub outbox: usize,
}

fn stamp(day: u8, hour: u8, minute: u8) -> Result<Moment> {
    Moment::parse(&format!("2026-12-{day:02}T{hour:02}:{minute:02}:00-05:00"))
}
pub fn delay(w: &mut World) -> Result<Delta> {
    let at = stamp(16, 15, 0)?;
    w.observe(
        Observation::new("Finance desk", at, at)
            .set("revenue.expected", Value::Instant(stamp(18, 16, 0)?)),
    )
}
pub fn receive(w: &mut World, version: i64, at: Moment) -> Result<Delta> {
    w.observe(
        Observation::new("Revenue feed", at, at)
            .set("revenue.received", Value::Instant(at))
            .set("revenue.version", Value::Int(version)),
    )
}
pub fn generate(w: &mut World) -> Result<()> {
    // The assistant host is responsible for scheduling the work. We do not
    // attach the ticking clock to the contents of a finished presentation.
    let plan = Schedule::read(w)?;
    if !plan.provisional && w.now() < plan.finish {
        return Err(error(
            "D002",
            "demo",
            "The scheduled preparation time has not elapsed",
            "Wait until the calculated finish time before preparing the drafts",
        ));
    }
    for command in [
        "build financials",
        "build presentation",
        "build investor_email",
    ] {
        w.build(&w.check(command)?)?;
    }
    Ok(())
}
pub fn review(w: &mut World, expires: Moment) -> Result<()> {
    let rev = w
        .generation("investor_email")
        .ok_or_else(|| fail("Draft is missing"))?;
    w.approve(
        "investor_email",
        rev,
        "Executive review (simulated)",
        expires,
    )?;
    Ok(())
}
pub fn preview(w: &World, proposal: &str, edit: &str) -> Result<Alternative> {
    let code = format!(
        "simulate {{\n  {edit}\n  query finish\n  query at_risk\n  query meeting_at_risk\n}}"
    );
    let result = w.read(&code)?;
    let [Output::Simulation { outputs, .. }] = &result[..] else {
        return Err(fail("Expected a simulation"));
    };
    Ok(Alternative {
        proposal: proposal.into(),
        code,
        outcome: Schedule::from_outputs(outputs)?,
    })
}

/// Exercise the host APIs against a fresh assistant world. Fail on a broken invariant.
pub fn demonstrate(w: &mut World) -> Result<Demo> {
    let initial = Schedule::read(w)?;
    let static_rejection = w
        .check("commit send(mail, investor_email)")
        .err()
        .ok_or_else(|| fail("Compiler accepted a bare draft"))?;
    if static_rejection.code != "E021" || !initial.provisional || initial.deadline_at_risk {
        return Err(fail("Invalid planning or type check"));
    }
    let delay = delay(w)?;
    let delayed = Schedule::read(w)?;
    let before = (w.revision(), w.derived());
    let alternatives = [
        (
            "Move the deadline to Monday at 11",
            r#"set projections.deadline = time("2026-12-21T11:00:00-05:00")"#,
        ),
        (
            "Move the meeting to Monday at 11",
            r#"set investors.start = time("2026-12-21T11:00:00-05:00")"#,
        ),
        (
            "Scope a preliminary one-hour version",
            "set projections.effort = 1h",
        ),
        (
            "Request the report by Friday at 14",
            r#"set revenue.expected = time("2026-12-18T14:00:00-05:00")"#,
        ),
    ]
    .into_iter()
    .map(|(label, edit)| preview(w, label, edit))
    .collect::<Result<Vec<_>>>()?;
    let simulation_isolated = before == (w.revision(), w.derived());
    if !simulation_isolated || !delayed.deadline_at_risk || !delayed.meeting_at_risk {
        return Err(fail("Delay or simulation check failed"));
    }

    // In this trace the request for an earlier release succeeds. The host
    // confirms the actual arrival and explicitly advances two working hours.
    receive(w, 12, stamp(18, 10, 0)?)?;
    w.advance(Schedule::read(w)?.finish)?;
    generate(w)?;
    w.build(&w.check("build agenda")?)?;
    let agenda = w.generation("agenda");
    let approved_v12 = scalar(w, "body(investor_email)")?.to_string();
    review(w, stamp(18, 17, 0)?)?;
    let delivery = w.check(SEND)?;
    let stale = w.prepare(&delivery, "investors-december")?;
    let updated = receive(w, 13, stamp(18, 12, 30)?)?;
    let unrelated_preserved = w.generation("agenda") == agenda && w.stale("agenda").is_none();
    let blocked = w
        .commit(&stale)
        .err()
        .ok_or_else(|| fail("Stale delivery was accepted"))?;
    let reason = w.read("explain investor_email")?;
    if blocked.code != "R021" || !unrelated_preserved || w.outbox().len() != 0 {
        return Err(fail("Unexpected stale-delivery result"));
    }
    w.advance(Schedule::read(w)?.finish)?;
    generate(w)?;
    review(w, stamp(18, 17, 0)?)?;
    let repaired = w.prepare(&delivery, "investors-december")?;
    let recovered = w.commit(&repaired)?;
    let replay = w.commit(&repaired)?;
    let outbox = w.outbox().len();
    if !replay.replayed
        || recovered.replayed
        || outbox != 1
        || !recovered.delivery.body.ends_with("v13")
    {
        return Err(fail("Recovery or idempotency check failed"));
    }
    Ok(Demo {
        initial,
        delayed,
        delay,
        alternatives,
        simulation_isolated,
        static_rejection,
        approved_v12,
        updated,
        unrelated_preserved,
        blocked,
        reason,
        recovered,
        replay,
        outbox,
    })
}

impl fmt::Display for Demo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Sevra  /  Financial projections for Sarah, CFO")?;
        writeln!(
            f,
            "New York  ·  Fri Dec 18, 2026 at 17:00  ·  2 working hours\n"
        )?;
        writeln!(f, "Expected Thu   {}", self.initial)?;
        writeln!(f, "Delayed Fri    {}", self.delayed)?;
        for item in &self.delay.proposals {
            writeln!(f, "  → {item}")?;
        }
        writeln!(
            f,
            "\nSimulations (live state unchanged = {})",
            self.simulation_isolated
        )?;
        for alt in &self.alternatives {
            writeln!(f, "  {}\n    {}", alt.proposal, alt.outcome)?;
        }
        writeln!(f, "\nStatic rejection   {}", self.static_rejection)?;
        writeln!(f, "Approved           {}", self.approved_v12)?;
        writeln!(
            f,
            "Revenue v12 → v13  {}",
            self.updated.invalidated["approval(investor_email)"]
                .path
                .join(" → ")
        )?;
        writeln!(f, "Runtime block      {}", self.blocked)?;
        writeln!(f, "Agenda unchanged   {}", self.unrelated_preserved)?;
        writeln!(f, "Reapproved         {}", self.recovered.delivery.body)?;
        write!(
            f,
            "Mock outbox        {} delivery, replay deduplicated = {}",
            self.outbox, self.replay.replayed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cannot_finish_two_hours_of_work_at_receipt() {
        let mut world = new_world().unwrap();
        receive(&mut world, 12, stamp(18, 10, 0).unwrap()).unwrap();
        assert_eq!(generate(&mut world).unwrap_err().code, "D002");
        assert!(world.generation("financials").is_none());
        world.advance(stamp(18, 12, 0).unwrap()).unwrap();
        generate(&mut world).unwrap();
    }
    #[test]
    fn determinism_and_calendar() {
        let d = demonstrate(&mut new_world().unwrap()).unwrap();
        assert_eq!(d, demonstrate(&mut new_world().unwrap()).unwrap());
        assert_eq!(d.initial.finish, stamp(17, 12, 0).unwrap());
        assert_eq!(d.delayed.finish, stamp(21, 10, 0).unwrap());
        assert!(d.alternatives[0].outcome.meeting_at_risk);
        assert!(d.alternatives[1].outcome.deadline_at_risk);
        assert!(!d.alternatives[2].outcome.deadline_at_risk);
        assert!(!d.alternatives[3].outcome.meeting_at_risk);
        assert_eq!(d.replay.delivery, d.recovered.delivery);
    }
}
