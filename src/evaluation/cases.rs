use crate::{Moment, Observation, Result, Value, assistant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Unchanged,
    EarlierRevision,
    UpdatedBeforeApproval,
    UpdatedAfterApproval,
    Handoff,
    LateObservation,
    Irrelevant,
    ChangedForecast,
    Conflict,
    Missing,
    Withdrawn,
    Expired,
    Revoked,
    Concurrent,
    Duplicate,
    RecipientChanged,
    SameValue,
    ChangedBack,
    NoApproval,
    Batch,
}
use Case::*;

pub const CASES: [(Case, bool); 20] = [
    (Unchanged, true),
    (EarlierRevision, true),
    (UpdatedBeforeApproval, false),
    (UpdatedAfterApproval, false),
    (Handoff, false),
    (LateObservation, true),
    (Irrelevant, true),
    (ChangedForecast, true),
    (Conflict, false),
    (Missing, false),
    (Withdrawn, false),
    (Expired, false),
    (Revoked, false),
    (Concurrent, false),
    (Duplicate, true),
    (RecipientChanged, false),
    (SameValue, false),
    (ChangedBack, false),
    (NoApproval, false),
    (Batch, false),
];

#[derive(Clone)]
pub struct Script {
    pub case: Case,
    pub start: Moment,
    pub expires: Moment,
    pub approval_supplied: bool,
    pub permission: bool,
    pub execute_at: Moment,
    pub initial: Vec<Observation>,
    pub before_approval: Vec<Observation>,
    pub after_approval: Vec<Observation>,
}
fn date(s: &str) -> Result<Moment> {
    Moment::parse(s)
}
impl Case {
    pub fn expected_code(self) -> Option<&'static str> {
        match self {
            Unchanged | EarlierRevision | LateObservation | Irrelevant | ChangedForecast
            | Duplicate => None,
            Missing => Some("R010"),
            Revoked => Some("R019"),
            NoApproval | Expired => Some("R020"),
            Concurrent => Some("R031"),
            UpdatedBeforeApproval
            | UpdatedAfterApproval
            | Handoff
            | Conflict
            | Withdrawn
            | RecipientChanged
            | SameValue
            | ChangedBack
            | Batch => Some("R021"),
        }
    }

    pub fn script(self) -> Result<Script> {
        let start = date(assistant::INITIAL)?;
        let arrives = date("2026-12-18T10:00:00-05:00")?;
        let expires = date("2026-12-18T17:00:00-05:00")?;
        let step = date("2026-12-18T12:30:00-05:00")?;
        let later = date("2026-12-18T14:00:00-05:00")?;
        let mut s = Script {
            case: self,
            start,
            expires,
            approval_supplied: self != NoApproval,
            permission: self != Revoked,
            execute_at: if self == Expired { expires } else { later },
            initial: vec![],
            before_approval: vec![],
            after_approval: vec![],
        };
        if self != Missing {
            s.initial.push(
                Observation::new("Finance", arrives, arrives)
                    .set("revenue.version", Value::Int(12))
                    .set("revenue.received", Value::Instant(arrives)),
            );
        }
        let update = Observation::new("Finance", step, step);
        let revision = update.clone().set("revenue.version", Value::Int(13));
        match self {
            EarlierRevision => s.initial.push(revision),
            UpdatedBeforeApproval => s.before_approval.push(revision),
            UpdatedAfterApproval | Handoff | Concurrent => s.after_approval.push(revision),
            LateObservation => s.after_approval.push(
                Observation::new("Delayed", start, step).set("revenue.version", Value::Int(11)),
            ),
            Irrelevant => s
                .after_approval
                .push(update.set("investors.start", Value::Instant(expires))),
            ChangedForecast => s
                .after_approval
                .push(update.set("revenue.expected", Value::Instant(expires))),
            Conflict => s.after_approval.push(
                Observation::new("Other source", arrives, step)
                    .set("revenue.version", Value::Int(8)),
            ),
            Withdrawn => s.after_approval.push(update.retract("revenue.received")),
            RecipientChanged => s
                .after_approval
                .push(update.set("sarah.name", Value::Text("Interim CFO".into()))),
            SameValue => s
                .after_approval
                .push(update.set("revenue.version", Value::Int(12))),
            ChangedBack => {
                s.after_approval.push(revision);
                s.after_approval.push(
                    Observation::new("Finance", later, later)
                        .set("revenue.version", Value::Int(12)),
                );
            }
            Batch => s
                .after_approval
                .push(revision.set("sarah.role", Value::Text("Director".into()))),
            Unchanged | Expired | Revoked | Duplicate | Missing | NoApproval => {}
        }
        Ok(s)
    }
}
