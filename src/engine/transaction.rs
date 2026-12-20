use super::{evaluate::Budget, *};
use crate::{
    Result,
    language::{Expr, check_insert},
    value::Type,
};

pub(super) fn label(s: &str) -> Result<()> {
    if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
        return Err(invalid(
            "Expected a nonempty identifier of at most 256 bytes",
        ));
    }
    Ok(())
}

// Ties are a dispute, never a last-arrival-wins override. A module initializer
// is the baseline at revision zero and may be superseded at the same instant.
pub(super) fn merge(current: &Fact, mut next: Fact) -> Option<Fact> {
    if next.effective < current.effective {
        return None;
    }
    if next.effective == current.effective && current.revision != 0 {
        if current.value == next.value || current.value == Value::Disputed {
            return None;
        }
        next.value = Value::Disputed;
        next.source = "conflicting observations".into();
    }
    Some(next)
}

impl State {
    fn clock(&mut self, time: Moment, roots: &mut Map<Cause>) -> Result<()> {
        if time < self.now {
            return Err(invalid("Observation time moved backwards"));
        }
        if time > self.now {
            roots.insert(
                "$now".into(),
                Cause::root("$now", self.clock_revision, self.revision),
            );
            self.clock_revision = self.revision;
            self.now = time;
        }
        Ok(())
    }
    pub(super) fn observed_fact(
        &self,
        o: &Observation,
        key: &str,
        value: &Option<Value>,
        revision: u64,
    ) -> Result<Fact> {
        let ty = key
            .split_once('.')
            .and_then(|(id, field)| {
                if !self.scope.entities.contains(id) {
                    return None;
                }
                let Type::Id(kind) = self.scope.symbols.get(id)? else {
                    return None;
                };
                self.scope.field(kind, field)
            })
            .ok_or_else(|| invalid(format!("Unknown property {key}")))?;
        let value = match value {
            None => Value::Unknown,
            Some(v) => {
                let found = match v {
                    Value::Id(id) if self.scope.entities.contains(id) => {
                        self.scope.symbols.get(id).cloned()
                    }
                    v => v.scalar_type(),
                };
                let target = if let Type::Evidence(inner) = ty {
                    inner.as_ref()
                } else {
                    ty
                };
                if !v.valid() || found.as_ref() != Some(target) {
                    return Err(invalid(format!("Expected a valid {target} for {key}")));
                }
                if matches!(ty, Type::Evidence(_)) {
                    Value::Confirmed(Box::new(v.clone()))
                } else {
                    v.clone()
                }
            }
        };
        Ok(Fact {
            revision,
            effective: o.effective,
            observed: o.observed,
            source: o.source.clone(),
            provisional: false,
            value,
        })
    }
    fn observe(&mut self, o: &Observation, roots: &mut Map<Cause>) -> Result<()> {
        label(&o.source)?;
        if o.effective > o.observed || o.changes.is_empty() {
            return Err(invalid(
                "Observation requires changes and a nonfuture effective time",
            ));
        }
        self.clock(o.observed, roots)?;
        for (key, value) in &o.changes {
            let next = self.observed_fact(o, key, value, self.revision)?;
            let current = self.facts.get(key).ok_or_else(bad_request)?;
            if let Some(fact) = merge(current, next) {
                roots.insert(
                    key.clone(),
                    Cause::root(key, current.revision, self.revision),
                );
                self.facts.insert(key.clone(), Arc::new(fact));
            }
        }
        Ok(())
    }

    // All right sides see the same pre-edit snapshot. A simulation can only
    // produce data and a diff. Its State cannot leave this module.
    pub(super) fn simulate(
        &mut self,
        p: &Program,
        edits: &[(String, Expr)],
        b: &mut Budget,
    ) -> Result<(Delta, Map<Reading>)> {
        let mut assumptions = Map::new();
        for (key, expr) in edits {
            let reading = self.read(expr, None, b)?;
            b.reserve_output(&reading)?;
            assumptions.insert(key.clone(), reading);
        }
        self.revision += 1;
        let mut roots = Map::new();
        for (key, reading) in &assumptions {
            let value = reading.result.as_ref().map_err(|e| invalid(e.as_str()))?;
            let existing = self.facts.get(key).ok_or_else(bad_request)?;
            if &existing.value == value && existing.provisional == reading.provisional {
                continue;
            }
            let next = Fact {
                revision: self.revision,
                effective: self.now,
                observed: self.now,
                source: "simulation".into(),
                provisional: reading.provisional,
                value: value.clone(),
            };
            roots.insert(
                key.clone(),
                Cause::root(key, existing.revision, self.revision),
            );
            self.facts.insert(key.clone(), Arc::new(next));
        }
        Ok((self.propagate(p, roots, b)?, assumptions))
    }

    fn validate_draft(&self, name: &str, generation: u64) -> Result<&str> {
        let Some(Type::Draft) = self.scope.symbols.get(name) else {
            return Err(bad_request());
        };
        let draft = self
            .cells
            .get(name)
            .ok_or_else(|| invalid("Build the draft first"))?;
        self.verify_lineage(name)?;
        if draft.version != generation {
            return Err(error(
                "R022",
                "validate",
                "This approval refers to a different draft generation",
                "Review this exact version and approve again",
            ));
        }
        let Ok(Value::Text(body)) = &draft.reading.result else {
            return Err(bad_request());
        };
        if self
            .outbox
            .values()
            .any(|d| d.draft == name && d.approval.generation == generation)
        {
            return Err(error(
                "R024",
                "validate",
                "This draft was already sent",
                "Use the original idempotency key to retrieve the receipt",
            ));
        }
        Ok(body)
    }
    fn deliver(&mut self, key: &str, name: &str, grant: u64, generation: u64) -> Result<()> {
        label(key)?;
        if self.outbox.contains_key(key) {
            return Err(key_conflict());
        }
        let body = self.validate_draft(name, generation)?.to_owned();
        let approval = self.approvals.get(name).ok_or_else(no_approval)?;
        if approval.revision != grant
            || approval.generation != generation
            || self.now >= approval.expires
        {
            return Err(no_approval());
        }
        let delivery = Delivery {
            key: key.into(),
            draft: name.into(),
            body,
            approval: approval.clone(),
            revision: self.revision,
        };
        self.outbox.insert(key.to_owned(), Arc::new(delivery));
        Ok(())
    }

    // Runs on a private candidate. Only journal.append can publish it.
    pub(super) fn apply(&mut self, p: &Program, event: &Event) -> Result<Delta> {
        let mut b = Budget::default();
        let mut roots = Map::new();
        self.revision += 1;
        match event {
            Event::Observe(o) => self.observe(o, &mut roots)?,
            Event::Advance { to } => self.clock(*to, &mut roots)?,
            Event::Insert {
                source,
                at,
                declaration,
            } => {
                label(source)?;
                let row = check_insert(&self.scope, declaration)?;
                self.clock(*at, &mut roots)?;
                let key = format!("#{}", row.kind);
                roots.insert(
                    key.clone(),
                    Cause::root(&key, self.version(&key), self.revision),
                );
                self.register(&row, source)?;
            }
            Event::Build { draft } => return self.generate(p, draft, &mut b),
            Event::Approve(a) => {
                label(&a.reviewer)?;
                self.validate_draft(&a.draft, a.generation)?;
                if a.expires <= self.now || a.revision != self.revision {
                    return Err(no_approval());
                }
                self.approvals.insert(a.draft.clone(), a.clone());
            }
            Event::Deliver {
                key,
                draft,
                approval,
                generation,
            } => self.deliver(key, draft, *approval, *generation)?,
        }
        self.propagate(p, roots, &mut b)
    }
}
pub(super) fn key_conflict() -> Box<crate::Diagnostic> {
    error(
        "R025",
        "validate",
        "Idempotency key belongs to another request",
        "Use a distinct key for a different delivery",
    )
}
pub(super) fn no_approval() -> Box<crate::Diagnostic> {
    error(
        "R020",
        "validate",
        "No matching, current approval",
        "Obtain a fresh approval from the trusted host",
    )
}
