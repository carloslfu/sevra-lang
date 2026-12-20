use super::{
    evaluate::Budget,
    journal::Journal,
    transaction::{key_conflict, merge, no_approval},
    *,
};
use crate::{Access, Result, language::check_requests};
#[cfg(feature = "sqlite")]
use std::path::Path;

/// An embedding host owns the World. Give untrusted agents only a language
/// request interface. Observation, time, approval and privileges belong to the host.
pub struct World {
    program: Arc<Program>,
    state: State,
    access: Access,
    journal: Journal,
}
/// Requests and pending deliveries are opaque and bound to a loaded program.
#[derive(Debug)]
pub struct Request {
    program: Arc<Program>,
    commands: Vec<Instruction>,
}
#[derive(Debug)]
pub struct Prepared {
    program: Arc<Program>,
    key: String,
    draft: String,
    generation: u64,
    approval: u64,
}
impl World {
    pub fn memory(program: Program, now: Moment, access: Access) -> Result<Self> {
        Ok(Self {
            state: State::initialize(&program, now)?,
            program: Arc::new(program),
            access,
            journal: Journal::memory(now),
        })
    }
    #[cfg(feature = "sqlite")]
    pub fn create(
        path: impl AsRef<Path>,
        program: Program,
        now: Moment,
        access: Access,
    ) -> Result<Self> {
        let mut world = Self::memory(program, now, access)?;
        world.journal = Journal::create(path.as_ref(), world.program.source(), now)?;
        Ok(world)
    }
    #[cfg(feature = "sqlite")]
    pub fn open(path: impl AsRef<Path>, access: Access) -> Result<Self> {
        Self::recover(path.as_ref(), access, false)
    }
    /// Load a fixed snapshot using a read-only SQLite connection, then close
    /// the connection. Future host updates stay in this in-memory copy.
    #[cfg(feature = "sqlite")]
    pub fn snapshot(path: impl AsRef<Path>) -> Result<Self> {
        Self::recover(path.as_ref(), Access::ReadOnly, true)
    }
    #[cfg(feature = "sqlite")]
    fn recover(path: &Path, access: Access, detach: bool) -> Result<Self> {
        let (source, journal) = Journal::open(path, detach)?;
        // Recovery can replay past mock effects. It never issues a new one.
        let program = Arc::new(crate::compile(&source, Access::MockMail)?);
        let state = Self::replay(&program, journal.genesis, &journal.events)?;
        Ok(Self {
            state,
            program,
            journal,
            access,
        })
    }
    fn replay(p: &Program, genesis: Moment, events: &[Event]) -> Result<State> {
        let mut state = State::initialize(p, genesis)?;
        for event in events {
            state.apply(p, event)?;
        }
        Ok(state)
    }
    fn transact(&mut self, event: Event) -> Result<Delta> {
        let mut candidate = self.state.clone();
        let delta = candidate.apply(&self.program, &event)?;
        self.journal.append(event)?;
        self.state = candidate;
        Ok(delta)
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    pub fn now(&self) -> Moment {
        self.state.now
    }
    pub fn events(&self) -> &[Event] {
        &self.journal.events
    }
    pub fn source(&self) -> &str {
        self.program.source()
    }
    pub fn catalog(&self) -> Catalog {
        let s = &self.state.scope;
        let types = |k: &String| (k.clone(), s.symbols[k].to_string());
        Catalog {
            revision: self.revision(),
            now: self.now(),
            schemas: s
                .schemas
                .iter()
                .map(|(name, fields)| {
                    (
                        name.clone(),
                        fields
                            .iter()
                            .map(|(key, ty)| (key.clone(), ty.to_string()))
                            .collect(),
                    )
                })
                .collect(),
            entities: s.entities.iter().map(types).collect(),
            derivations: self
                .program
                .rules
                .iter()
                .filter(|r| !r.artifact)
                .map(|r| types(&r.name))
                .collect(),
            artifacts: self
                .program
                .rules
                .iter()
                .filter(|r| r.artifact)
                .map(|r| r.name.clone())
                .collect(),
        }
    }
    pub fn fact(&self, key: &str) -> Option<&Fact> {
        self.state.facts.get(key).map(AsRef::as_ref)
    }
    pub fn outbox(&self) -> impl ExactSizeIterator<Item = &Delivery> {
        self.state.outbox.values().map(AsRef::as_ref)
    }
    pub fn generation(&self, name: &str) -> Option<u64> {
        self.state.cells.get(name).map(|c| c.version)
    }
    pub fn stale(&self, name: &str) -> Option<&Cause> {
        self.state.cells.get(name)?.stale.as_ref()
    }
    pub fn set_access(&mut self, access: Access) {
        self.access = access;
    }
    fn require_mail(&self) -> Result<()> {
        if self.access != Access::MockMail {
            return Err(error(
                "R019",
                "validate",
                "MockMail capability is absent",
                "Ask the host to grant permission",
            ));
        }
        Ok(())
    }
    pub fn check(&self, source: &str) -> Result<Request> {
        Ok(Request {
            commands: check_requests(&self.state.scope, source, self.access)?,
            program: self.program.clone(),
        })
    }
    /// Direct structured alternative to a source request. Select existing
    /// derivations and optionally change scalar inputs in an isolated branch.
    /// All names and values are data. Nothing is interpolated into source.
    pub fn inspect(&self, fields: &[String], changes: &BTreeMap<String, Value>) -> Result<Request> {
        Ok(Request {
            commands: self.state.scope.inspect(fields, changes)?,
            program: self.program.clone(),
        })
    }
    /// Select a prechecked host-defined action without parsing a snippet.
    pub fn action(&self, name: &str) -> Result<Request> {
        self.require_mail()?;
        let target = self.state.scope.actions.get(name).ok_or_else(bad_request)?;
        Ok(Request {
            commands: vec![Instruction::Send(target.clone())],
            program: self.program.clone(),
        })
    }
    fn bound(&self, p: &Arc<Program>) -> Result<()> {
        if Arc::ptr_eq(&self.program, p) {
            Ok(())
        } else {
            Err(bad_request())
        }
    }
    /// Execute the read-only commands of the original module.
    pub fn run(&self) -> Result<Vec<Output>> {
        self.state.outputs(
            &self.program,
            &self.program.commands,
            &mut Budget::default(),
        )
    }
    pub fn execute(&self, request: &Request) -> Result<Vec<Output>> {
        self.bound(&request.program)?;
        self.state
            .outputs(&self.program, &request.commands, &mut Budget::default())
    }
    pub fn read(&self, source: &str) -> Result<Vec<Output>> {
        self.execute(&self.check(source)?)
    }
    pub fn scalar(&self, expression: &str) -> Result<Reading> {
        let mut outputs = self.read(&format!("query {expression}"))?;
        if outputs.len() == 1
            && let Some(Output::Scalar { reading }) = outputs.pop()
        {
            return Ok(reading);
        }
        Err(bad_request())
    }
    pub fn read_at(&self, revision: u64, source: &str) -> Result<Vec<Output>> {
        if revision > self.revision() {
            return Err(invalid("Unknown revision"));
        }
        let state = Self::replay(
            &self.program,
            self.journal.genesis,
            &self.events()[..revision as usize],
        )?;
        let commands = check_requests(&state.scope, source, Access::ReadOnly)?;
        state.outputs(&self.program, &commands, &mut Budget::default())
    }
    /// Resolve one property using effective time and a knowledge cutoff.
    pub fn as_of(&self, key: &str, effective: Moment, known_revision: u64) -> Result<Option<Fact>> {
        if known_revision > self.revision() {
            return Err(invalid("Unknown revision"));
        }
        let mut head = None;
        if effective >= self.journal.genesis {
            head = State::initialize(&self.program, self.journal.genesis)?
                .facts
                .get(key)
                .map(|f| (**f).clone());
        }
        let mut scope = None;
        for (idx, event) in self
            .events()
            .iter()
            .take(known_revision as usize)
            .enumerate()
        {
            let revision = idx as u64 + 1;
            match event {
                Event::Insert {
                    source,
                    at,
                    declaration,
                } if *at <= effective => {
                    let s = scope.get_or_insert_with(|| self.program.scope.clone());
                    let record = crate::language::check_insert(s, declaration)?;
                    s.entities.insert(record.name.clone());
                    s.symbols
                        .insert(record.name.clone(), crate::value::Type::Id(record.kind));
                    if let Some((id, field)) = key.split_once('.')
                        && id == record.name
                        && let Some(v) = record.fields.get(field)
                    {
                        head = Some(Fact {
                            revision,
                            effective: *at,
                            observed: *at,
                            source: source.clone(),
                            provisional: false,
                            value: v.clone(),
                        });
                    }
                }
                Event::Observe(o) if o.effective <= effective => {
                    if let Some(v) = o.changes.get(key)
                        && let Some(prev) = &head
                    {
                        let next = self.state.observed_fact(o, key, v, revision)?;
                        if let Some(f) = merge(prev, next) {
                            head = Some(f)
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(head)
    }

    /// Host-only ingestion. Effective time may precede an already learned fact.
    pub fn observe(&mut self, o: Observation) -> Result<Delta> {
        self.transact(Event::Observe(o))
    }
    pub fn advance(&mut self, to: Moment) -> Result<Delta> {
        self.transact(Event::Advance { to })
    }
    pub fn insert(&mut self, source: &str, at: Moment, declaration: &str) -> Result<Delta> {
        self.transact(Event::Insert {
            source: source.into(),
            at,
            declaration: declaration.into(),
        })
    }
    pub fn build(&mut self, request: &Request) -> Result<Delta> {
        self.bound(&request.program)?;
        self.require_mail()?;
        let [Instruction::Build(draft)] = request.commands.as_slice() else {
            return Err(bad_request());
        };
        self.transact(Event::Build {
            draft: draft.clone(),
        })
    }
    /// Bind an explicit host decision to the reviewed generation.
    pub fn approve(
        &mut self,
        draft: &str,
        generation: u64,
        reviewer: &str,
        expires: Moment,
    ) -> Result<Approval> {
        self.require_mail()?;
        let grant = Approval {
            draft: draft.into(),
            generation,
            reviewer: reviewer.into(),
            expires,
            revision: self.revision() + 1,
        };
        self.transact(Event::Approve(grant.clone()))?;
        Ok(grant)
    }
    pub fn prepare(&self, request: &Request, key: &str) -> Result<Prepared> {
        self.bound(&request.program)?;
        self.require_mail()?;
        let [Instruction::Send(draft)] = request.commands.as_slice() else {
            return Err(bad_request());
        };
        transaction::label(key)?;
        let grant = self.state.approvals.get(draft).ok_or_else(no_approval)?;
        Ok(Prepared {
            program: self.program.clone(),
            key: key.into(),
            draft: draft.clone(),
            generation: grant.generation,
            approval: grant.revision,
        })
    }
    pub fn commit(&mut self, request: &Prepared) -> Result<Receipt> {
        self.bound(&request.program)?;
        self.require_mail()?;
        if let Some(prior) = self.state.outbox.get(&request.key) {
            if prior.draft != request.draft
                || prior.approval.revision != request.approval
                || prior.approval.generation != request.generation
            {
                return Err(key_conflict());
            }
            return Ok(Receipt {
                delivery: (**prior).clone(),
                replayed: true,
            });
        }
        self.transact(Event::Deliver {
            key: request.key.clone(),
            draft: request.draft.clone(),
            approval: request.approval,
            generation: request.generation,
        })?;
        Ok(Receipt {
            delivery: (*self.state.outbox[&request.key]).clone(),
            replayed: false,
        })
    }
    /// A reference calculation for testing and profiling incremental updates.
    pub fn recompute_all(&self) -> Result<Map<Reading>> {
        self.state.full(&self.program)
    }
    pub fn derived(&self) -> Map<Reading> {
        self.program
            .rules
            .iter()
            .filter(|r| !r.artifact)
            .map(|r| (r.name.clone(), self.state.cells[&r.name].reading.clone()))
            .collect()
    }
}

impl Request {
    pub fn is_delivery(&self) -> bool {
        matches!(self.commands.as_slice(), [Instruction::Send(_)])
    }
}
