use super::*;
use crate::{
    Result,
    language::{Expr, Function as F, Op, apply},
    value::Type,
};

/// Shared by all queries, recalculations and branches of one request.
pub(super) struct Budget {
    steps: usize,
    bytes: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            steps: 250_000,
            bytes: 2 * 1024 * 1024,
        }
    }
}
impl Budget {
    pub fn tick(&mut self) -> std::result::Result<(), String> {
        if self.steps == 0 {
            return Err("Step limit exceeded".into());
        }
        self.steps -= 1;
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        if self.steps == 0 {
            return Err(limit());
        }
        Ok(())
    }
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(bytes).ok_or_else(limit)?;
        Ok(())
    }
    pub(super) fn reserve_output(&mut self, value: &impl Serialize) -> Result<()> {
        self.charge(size(value)?)
    }
    // A loop repeatedly copying a large text value or scanning calendar
    // windows should not cost the same as a loop comparing two integers.
    fn payload(&mut self, value: &Value) -> std::result::Result<(), String> {
        let units = match value {
            Value::Text(text) => text.len() / 128,
            Value::Calendar(slots) => slots.len(),
            Value::Confirmed(inner) => return self.payload(inner),
            _ => 0,
        };
        self.steps = self.steps.saturating_sub(units);
        if self.steps == 0 {
            return Err("Step limit exceeded".into());
        }
        Ok(())
    }
}

struct Eval<'w, 'b> {
    world: &'w State,
    budget: &'b mut Budget,
    inputs: Reads,
    provisional: bool,
}
impl<'w, 'b> Eval<'w, 'b> {
    fn new(world: &'w State, budget: &'b mut Budget) -> Self {
        Self {
            world,
            budget,
            inputs: Reads::new(),
            provisional: false,
        }
    }
    fn finish(self, result: Answer) -> Reading {
        Reading {
            result,
            inputs: self.inputs,
            provisional: self.provisional,
        }
    }
    fn collection(&mut self, kind: &str) {
        self.inputs.insert(
            format!("#{kind}"),
            self.world.membership.get(kind).map_or(0, |c| c.version),
        );
    }
    fn expr(&mut self, expr: &Expr, local: Option<&str>) -> Answer {
        self.budget.tick()?;
        let value = self.evaluate(expr, local)?;
        self.budget.payload(&value)?;
        Ok(value)
    }
    fn required(&mut self, expr: &Expr, id: &str) -> Result<Value> {
        let value = self.expr(expr, Some(id));
        self.budget.check()?;
        value.map_err(invalid)
    }
    fn evaluate(&mut self, expr: &Expr, local: Option<&str>) -> Answer {
        match &expr.op {
            Op::Local => Ok(Value::Id(local.ok_or("Missing row binding")?.to_owned())),
            Op::Literal(v) => Ok(v.clone()),
            Op::Read(name) => {
                let entry = self.world.cells.get(name);
                self.inputs
                    .insert(name.clone(), entry.map_or(0, |c| c.version));
                let cell = entry.ok_or_else(|| format!("Build {name} first"))?;
                if cell.stale.is_some() {
                    return Err(format!("Stale draft {name}"));
                }
                self.provisional |= cell.reading.provisional;
                cell.reading.result.clone()
            }
            Op::Field(base, field) => {
                let Value::Id(row) = self.expr(base, local)? else {
                    return Err("Invalid row".into());
                };
                let key = format!("{row}.{field}");
                let fact = self
                    .world
                    .facts
                    .get(&key)
                    .ok_or_else(|| format!("Missing field {key}"))?;
                self.inputs.insert(key.clone(), fact.revision);
                self.provisional |= fact.provisional;
                match &fact.value {
                    Value::Unknown | Value::Disputed if !matches!(expr.ty, Type::Evidence(_)) => {
                        Err(format!("{key} is {}", fact.value))
                    }
                    v => Ok(v.clone()),
                }
            }
            Op::Call(F::Now, _) => {
                self.inputs.insert("$now".into(), self.world.clock_revision);
                Ok(Value::Instant(self.world.now))
            }
            Op::Call(F::If, args) => {
                let take = self.expr(&args[0], local)? == Value::Bool(true);
                self.expr(&args[if take { 1 } else { 2 }], local)
            }
            Op::Call(F::And | F::Or, args) => {
                let left = self.expr(&args[0], local)?;
                if left == Value::Bool(matches!(expr.op, Op::Call(F::Or, _))) {
                    Ok(left)
                } else {
                    self.expr(&args[1], local)
                }
            }
            Op::Call(F::Forecast, args) => {
                if let Value::Confirmed(v) = self.expr(&args[0], local)? {
                    Ok(*v)
                } else {
                    self.provisional = true;
                    self.expr(&args[1], local)
                }
            }
            Op::Call(f, args) => {
                let vals = args
                    .iter()
                    .map(|a| self.expr(a, local))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                apply(*f, &vals).map_err(|e| format!("{e} at {}:{}", expr.at.line, expr.at.column))
            }
            Op::Count(kind, pred) => {
                self.collection(kind);
                let mut count = 0;
                for id in self.world.members(kind) {
                    if self.expr(pred, Some(id))? == Value::Bool(true) {
                        count += 1;
                    }
                }
                Ok(Value::Int(count))
            }
        }
    }
}

impl State {
    fn members(&self, kind: &str) -> impl Iterator<Item = &str> {
        self.membership
            .get(kind)
            .into_iter()
            .flat_map(|members| members.rows.iter())
            .map(String::as_str)
    }
    pub(super) fn read(
        &self,
        expr: &Expr,
        guard: Option<&Expr>,
        budget: &mut Budget,
    ) -> Result<Reading> {
        let mut eval = Eval::new(self, budget);
        let result = (|| {
            if let Some(g) = guard
                && eval.expr(g, None)? != Value::Bool(true)
            {
                return Err("Artifact precondition is false".to_owned());
            }
            eval.expr(expr, None)
        })();
        let reading = eval.finish(result);
        budget.check()?;
        Ok(reading)
    }
    fn trace(&self, inputs: &Reads, budget: &mut Budget) -> Result<Map<Dependency>> {
        let mut queue: Vec<_> = inputs.keys().collect();
        let mut dependencies = Map::new();
        while let Some(name) = queue.pop() {
            if dependencies.contains_key(name) {
                continue;
            }
            budget.tick().map_err(|_| limit())?;
            let cell = self.cells.get(name);
            if let Some(c) = cell {
                budget.charge(c.reading.inputs.len() * 128)?;
                queue.extend(c.reading.inputs.keys());
            }
            let fact = self.facts.get(name).map(|v| v.as_ref().clone());
            if let Some(fact) = &fact {
                budget.charge(size(fact)?)?
            }
            dependencies.insert(
                name.clone(),
                Dependency {
                    revision: self.version(name),
                    inputs: cell.map(|c| c.reading.inputs.clone()).unwrap_or_default(),
                    fact,
                    invalidation: cell.and_then(|c| c.stale.clone()),
                },
            );
        }
        Ok(dependencies)
    }
    pub(super) fn outputs(
        &self,
        p: &Program,
        cmds: &[Instruction],
        b: &mut Budget,
    ) -> Result<Vec<Output>> {
        let mut outputs = vec![];
        for cmd in cmds {
            let result = match cmd {
                Instruction::Query(e) => Output::Scalar {
                    reading: self.read(e, None, b)?,
                },
                Instruction::Explain(e) => {
                    let reading = self.read(e, None, b)?;
                    let dependencies = self.trace(&reading.inputs, b)?;
                    Output::Explanation {
                        reading,
                        dependencies,
                    }
                }
                Instruction::Select {
                    kind,
                    filter,
                    fields,
                } => {
                    let mut eval = Eval::new(self, b);
                    eval.collection(kind);
                    let mut rows = vec![];
                    for id in self.members(kind) {
                        if let Some(cond) = filter
                            && eval.required(cond, id)? != Value::Bool(true)
                        {
                            continue;
                        }
                        if rows.len() >= 256 {
                            return Err(limit());
                        }
                        let row = fields
                            .iter()
                            .map(|f| eval.required(f, id))
                            .collect::<Result<Vec<_>>>()?;
                        eval.budget.charge(size(&row)?)?;
                        rows.push(row);
                    }
                    Output::Table {
                        rows,
                        inputs: eval.inputs,
                        provisional: eval.provisional,
                    }
                }
                Instruction::Simulate { edits, queries } => {
                    let mut branch = self.clone();
                    let (changes, assumptions) = branch.simulate(p, edits, b)?;
                    let outputs = branch.outputs(p, queries, b)?;
                    Output::Simulation {
                        base: self.revision,
                        assumptions,
                        changes,
                        outputs,
                    }
                }
                Instruction::Build(_) | Instruction::Send(_) => return Err(bad_request()),
            };
            b.check()?;
            b.charge(size(&result)?)?;
            outputs.push(result);
        }
        Ok(outputs)
    }
}
fn size(t: &impl Serialize) -> Result<usize> {
    serde_json::to_vec(t)
        .map(|s| s.len())
        .map_err(|e| invalid(e.to_string()))
}
