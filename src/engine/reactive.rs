use super::{evaluate::Budget, *};
use crate::{Result, language::Record, value::Type};

impl Cause {
    pub(super) fn root(name: &str, from: u64, to: u64) -> Self {
        Self {
            from,
            to,
            path: vec![name.into()],
        }
    }
}
impl State {
    pub(super) fn initialize(p: &Program, now: Moment) -> Result<Self> {
        let mut s = Self {
            revision: 0,
            now,
            clock_revision: 0,
            scope: Arc::new(p.scope.clone()),
            membership: Map::new(),
            facts: Map::new(),
            cells: Map::new(),
            reverse: Arc::default(),
            edges: 0,
            approvals: Map::new(),
            outbox: Map::new(),
        };
        for row in &p.initial {
            s.install(row, "module");
        }
        let mut budget = Budget::default();
        for (i, r) in p.rules.iter().enumerate().filter(|(_, r)| !r.artifact) {
            let reading = s.read(&r.expression, None, &mut budget)?;
            s.store_cell(i, &r.name, reading)?;
        }
        Ok(s)
    }
    pub(super) fn install(&mut self, row: &Record, source: &str) {
        let collection = self.membership.entry(row.kind.clone()).or_default();
        collection.version = self.revision;
        Arc::make_mut(&mut collection.rows).insert(row.name.clone());
        for (field, value) in &row.fields {
            let fact = Fact {
                revision: self.revision,
                effective: self.now,
                observed: self.now,
                source: source.into(),
                provisional: false,
                value: value.clone(),
            };
            self.facts
                .insert(format!("{}.{field}", row.name), Arc::new(fact));
        }
    }
    pub(super) fn register(&mut self, row: &Record, source: &str) -> Result<()> {
        if self.scope.entities.len() >= 4096 {
            return Err(limit());
        }
        let scope = Arc::make_mut(&mut self.scope);
        scope
            .symbols
            .insert(row.name.clone(), Type::Id(row.kind.clone()));
        scope.entities.insert(row.name.clone());
        self.install(row, source);
        Ok(())
    }
    pub(super) fn version(&self, name: &str) -> u64 {
        if name == "$now" {
            self.clock_revision
        } else if let Some(kind) = name.strip_prefix('#') {
            self.membership.get(kind).map_or(0, |c| c.version)
        } else if let Some(fact) = self.facts.get(name) {
            fact.revision
        } else {
            self.cells.get(name).map_or(0, |cell| cell.version)
        }
    }
    fn store_cell(&mut self, index: usize, name: &str, reading: Reading) -> Result<()> {
        // Version changes alone do not alter the reverse index. Share it
        // across snapshots until a branch changes the set of actual reads.
        if let Some(old) = self.cells.get_mut(name) {
            if old.reading.inputs.keys().eq(reading.inputs.keys()) {
                *old = Arc::new(Cell {
                    reading,
                    version: self.revision,
                    stale: None,
                });
                return Ok(());
            }
            let reverse = Arc::make_mut(&mut self.reverse);
            self.edges -= old.reading.inputs.len();
            for input in old.reading.inputs.keys() {
                if let Some(children) = reverse.get_mut(input) {
                    Arc::make_mut(children).remove(&index);
                    if children.is_empty() {
                        reverse.remove(input);
                    }
                }
            }
        }
        self.edges += reading.inputs.len();
        if self.edges > 65_536 {
            return Err(limit());
        }
        for input in reading.inputs.keys() {
            Arc::make_mut(
                Arc::make_mut(&mut self.reverse)
                    .entry(input.clone())
                    .or_default(),
            )
            .insert(index);
        }
        self.cells.insert(
            name.into(),
            Arc::new(Cell {
                reading,
                version: self.revision,
                stale: None,
            }),
        );
        Ok(())
    }

    fn schedule(&self, name: &str, cause: Cause, pending: &mut BTreeMap<usize, Arc<Cause>>) {
        if let Some(next) = self.reverse.get(name) {
            let cause = Arc::new(cause);
            for &idx in next.iter() {
                pending.entry(idx).or_insert_with(|| cause.clone());
            }
        }
    }
    // The compiler assigns a topological order. A diamond appears once in
    // pending and runs only after both parents have been updated.
    pub(super) fn propagate(
        &mut self,
        p: &Program,
        roots: Map<Cause>,
        budget: &mut Budget,
    ) -> Result<Delta> {
        let mut delta = Delta::at(self.revision);
        let mut pending = BTreeMap::new();
        for (name, cause) in roots {
            self.schedule(&name, cause, &mut pending);
            delta.changed.push(name);
        }
        while let Some((index, cause)) = pending.pop_first() {
            let r = &p.rules[index];
            let name = &r.name;
            if r.artifact {
                let mut cause = Arc::unwrap_or_clone(cause);
                cause.path.push(name.clone());
                let Some(existing) = self.cells.get_mut(name) else {
                    continue;
                };
                if existing.stale.is_some() {
                    continue;
                }
                let cell = Arc::make_mut(existing);
                cell.stale = Some(cause.clone());
                delta.invalidated.insert(name.clone(), cause.clone());
                if self.approvals.contains_key(name) {
                    let mut approval_cause = cause.clone();
                    let key = format!("approval({name})");
                    approval_cause.path.push(key.clone());
                    delta.invalidated.insert(key, approval_cause);
                }
                self.schedule(name, cause, &mut pending);
            } else {
                let reading = self.read(&r.expression, None, budget)?;
                if reading.result == Ok(Value::Bool(true))
                    && self.cells[name].reading.result != Ok(Value::Bool(true))
                {
                    for (watched, message) in &p.watches {
                        if watched == name && !delta.proposals.contains(message) {
                            delta.proposals.push(message.clone());
                        }
                    }
                }
                self.store_cell(index, name, reading)?;
                delta.recomputed.push(name.clone());
                if self.reverse.contains_key(name) {
                    let mut cause = Arc::unwrap_or_clone(cause);
                    cause.path.push(name.clone());
                    self.schedule(name, cause, &mut pending);
                }
            }
        }
        Ok(delta)
    }
    pub(super) fn generate(
        &mut self,
        p: &Program,
        name: &str,
        budget: &mut Budget,
    ) -> Result<Delta> {
        let (i, rule) = p
            .rules
            .iter()
            .enumerate()
            .find(|(_, r)| r.name == name && r.artifact)
            .ok_or_else(bad_request)?;
        let reading = self.read(&rule.expression, rule.guard.as_ref(), budget)?;
        if let Err(reason) = &reading.result {
            return Err(error(
                "R010",
                "build",
                reason,
                "Resolve missing evidence, draft dependencies or the precondition first",
            ));
        }
        if reading.provisional {
            return Err(error(
                "R011",
                "build",
                "A forecast cannot establish a deliverable draft",
                "Provide confirmed evidence first",
            ));
        }
        let cause = Cause::root(name, self.version(name), self.revision);
        self.store_cell(i, name, reading)?;
        let mut delta = self.propagate(p, Map::from([(name.into(), cause.clone())]), budget)?;
        if self.approvals.contains_key(name) {
            let key = format!("approval({name})");
            let mut c = cause;
            c.path.push(key.clone());
            delta.invalidated.insert(key, c);
        }
        Ok(delta)
    }

    /// Deliberately bypass the reverse index. Frozen drafts remain snapshots.
    pub(super) fn full(&self, p: &Program) -> Result<Map<Reading>> {
        let mut rebuilt = self.clone();
        let mut budget = Budget::default();
        let mut all = Map::new();
        for r in p.rules.iter().filter(|r| !r.artifact) {
            let reading = rebuilt.read(&r.expression, None, &mut budget)?;
            let cell = rebuilt.cells.get_mut(&r.name).ok_or_else(bad_request)?;
            Arc::make_mut(cell).reading = reading.clone();
            all.insert(r.name.clone(), reading);
        }
        Ok(all)
    }
    pub(super) fn verify_lineage(&self, target: &str) -> Result<()> {
        let mut stack = vec![target];
        let mut seen = BTreeSet::new();
        while let Some(name) = stack.pop() {
            if !seen.insert(name) {
                continue;
            }
            if let Some(cell) = self.cells.get(name) {
                if let Some(c) = &cell.stale {
                    return Err(error(
                        "R021",
                        "validate",
                        format!(
                            "Stale draft {name}, input changed from revision {} to {}",
                            c.from, c.to
                        ),
                        "Rebuild the affected drafts and obtain fresh approval",
                    )
                    .via(c.path.clone()));
                }
                if cell.reading.provisional || cell.reading.result.is_err() {
                    return Err(invalid("An input is unavailable or provisional"));
                }
                for (key, version) in &cell.reading.inputs {
                    if self.version(key) != *version {
                        return Err(error(
                            "R021",
                            "validate",
                            format!("The version of {key} changed"),
                            "Rebuild and request approval again",
                        )
                        .via(vec![key.clone(), name.into()]));
                    }
                    stack.push(key);
                }
            }
        }
        Ok(())
    }
}
