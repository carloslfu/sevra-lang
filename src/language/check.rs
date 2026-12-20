use super::{
    Access, Expr, Instruction, Op, Program, Record, Rule, Scope,
    functions::call,
    lexer::Token,
    syntax::{self, Command, Definition, Form, Raw, Row},
};
use crate::{Location, Result, Value, diagnostic::error, value::Type};
use std::collections::{BTreeMap, BTreeSet};

fn unique(names: &mut BTreeSet<String>, t: &Token) -> Result<()> {
    if !names.insert(t.text.clone()) {
        return Err(error(
            "E004",
            "resolve",
            format!("Duplicate name {}", t.text),
            "Choose a distinct identifier",
        )
        .at(t.at));
    }
    Ok(())
}
fn unknown(at: Location, s: &str) -> Box<crate::Diagnostic> {
    error(
        "E005",
        "resolve",
        format!("Unknown name {s}"),
        "Use an identifier declared in the current world",
    )
    .at(at)
}
fn expect(expr: &Expr, ty: &Type) -> Result<()> {
    if expr.ty != *ty {
        return Err(error(
            "E010",
            "type_check",
            "Incompatible value",
            "Use a value of the declared type",
        )
        .at(expr.at)
        .types(ty, &expr.ty));
    }
    Ok(())
}
fn limit() -> Box<crate::Diagnostic> {
    error(
        "E090",
        "type_check",
        "Module exceeds the execution limits",
        "Split the module into smaller worlds or queries",
    )
}

/// Compile a self-contained module, checking all requests before any can run.
pub fn compile(source: &str, access: Access) -> Result<Program> {
    let m = syntax::parse(source)?;
    if m.schemas.len() > 64
        || m.defs.len() > 512
        || m.rows.len() > 2048
        || m.watches.len() > 256
        || m.commands.len() > 128
    {
        return Err(limit());
    }
    let mut names = BTreeSet::new();
    let mut scope = Scope::default();
    for schema in &m.schemas {
        unique(&mut names, &schema.name)?;
        if matches!(
            schema.name.text.as_str(),
            "Int"
                | "Bool"
                | "Duration"
                | "Instant"
                | "Calendar"
                | "Text"
                | "Evidence"
                | "Draft"
                | "ApprovedDraft"
        ) {
            return Err(error(
                "E004",
                "resolve",
                "Reserved type name",
                "Rename this entity",
            )
            .at(schema.name.at));
        }
        scope
            .schemas
            .insert(schema.name.text.clone(), BTreeMap::new());
    }
    for schema in &m.schemas {
        let mut fields = BTreeMap::new();
        let mut seen = BTreeSet::from(["id".into()]);
        if schema.fields.len() > 128 {
            return Err(limit());
        }
        for (field, t, uncertain) in &schema.fields {
            unique(&mut seen, field)?;
            let ty = match t.text.as_str() {
                "Int" => Type::Int,
                "Bool" => Type::Bool,
                "Text" => Type::Text,
                "Instant" => Type::Instant,
                "Duration" => Type::Duration,
                "Calendar" => Type::Calendar,
                _ => match t.text.strip_suffix("Id") {
                    Some(id) if scope.schemas.contains_key(id) => Type::Id(id.into()),
                    _ => return Err(unknown(t.at, &t.text)),
                },
            };
            fields.insert(
                field.text.clone(),
                if *uncertain {
                    Type::Evidence(Box::new(ty))
                } else {
                    ty
                },
            );
        }
        scope.schemas.insert(schema.name.text.clone(), fields);
    }
    for r in &m.rows {
        unique(&mut names, &r.name)?;
        scope.require_schema(&r.kind)?;
        scope.entities.insert(r.name.text.clone());
        scope
            .symbols
            .insert(r.name.text.clone(), Type::Id(r.kind.text.clone()));
    }
    let initial = m
        .rows
        .iter()
        .map(|r| scope.row(r))
        .collect::<Result<Vec<_>>>()?;
    let mut by_name = BTreeMap::new();
    for rule in &m.defs {
        unique(&mut names, &rule.name)?;
        by_name.insert(rule.name.text.as_str(), rule);
    }
    let mut rules = vec![];
    let mut visiting = vec![];
    for rule in &m.defs {
        check_definition(rule, &mut visiting, &by_name, &mut scope, &mut rules)?;
    }
    let mut watches = vec![];
    for (target, msg) in m.watches {
        if scope.symbols.get(&target.text) != Some(&Type::Bool) {
            return Err(error(
                "E015",
                "type_check",
                "A watch needs a named Bool derivation",
                "Derive a Bool and watch its rising edge",
            )
            .at(target.at));
        }
        if !watches.contains(&(target.text.clone(), msg.clone())) {
            watches.push((target.text, msg))
        }
    }
    for (name, raw) in m.actions {
        unique(&mut names, &name)?;
        let target = scope.send_target(&raw)?;
        scope.actions.insert(name.text, target);
    }
    let commands = scope.instructions(&m.commands, access, false)?;
    Ok(Program {
        source: source.into(),
        scope,
        initial,
        rules,
        watches,
        commands,
    })
}

pub(crate) fn check_requests(
    scope: &Scope,
    source: &str,
    access: Access,
) -> Result<Vec<Instruction>> {
    let m = syntax::parse(source)?;
    if m.has_declarations() {
        return Err(error(
            "E035",
            "effect_check",
            "A request cannot redefine its host world",
            "Use only queries, simulations, explanations or authorized actions",
        ));
    }
    scope.instructions(&m.commands, access, false)
}
pub(crate) fn check_insert(scope: &Scope, source: &str) -> Result<Record> {
    let m = syntax::parse(source)?;
    let syntax::Module { mut rows, .. } = m;
    if rows.len() != 1
        || !m.schemas.is_empty()
        || !m.defs.is_empty()
        || !m.watches.is_empty()
        || !m.actions.is_empty()
        || !m.commands.is_empty()
    {
        return Err(error(
            "E035",
            "effect_check",
            "Expected one new entity",
            "Supply one let declaration",
        ));
    }
    let row = rows.remove(0);
    if scope.symbols.contains_key(&row.name.text)
        || scope.schemas.contains_key(&row.name.text)
        || scope.actions.contains_key(&row.name.text)
    {
        return Err(error(
            "E004",
            "resolve",
            "Identifier already in use",
            "Choose a new entity name",
        )
        .at(row.name.at));
    }
    scope.row(&row)
}

// Sort the entire static graph, including untaken branches. Runtime reads
// narrow the graph for each snapshot, but can never introduce recursion.
fn check_definition<'a>(
    def: &'a Definition,
    stack: &mut Vec<&'a str>,
    all: &BTreeMap<&str, &'a Definition>,
    scope: &mut Scope,
    rules: &mut Vec<Rule>,
) -> Result<()> {
    let name = &def.name.text;
    if scope.symbols.contains_key(name) {
        return Ok(());
    }
    if let Some(start) = stack.iter().position(|s| *s == name) {
        let cycle = stack[start..]
            .iter()
            .map(|s| s.to_string())
            .chain([name.clone()])
            .collect();
        return Err(error(
            "E030",
            "dependency",
            "Cyclic derivation",
            "Remove the recursive reference",
        )
        .at(def.name.at)
        .via(cycle));
    }
    if stack.len() >= 64 {
        return Err(limit());
    }
    stack.push(name);
    let mut reads = BTreeSet::new();
    collect(&def.expr, &mut reads);
    if let Some(g) = &def.guard {
        collect(g, &mut reads)
    }
    for key in reads {
        if let Some(other) = all.get(key) {
            check_definition(other, stack, all, scope, rules)?;
        }
    }
    stack.pop();
    let expression = scope.expression(&def.expr, None)?;
    let guard = def
        .guard
        .as_ref()
        .map(|raw| scope.expression(raw, None))
        .transpose()?;
    if let Some(g) = &guard {
        expect(g, &Type::Bool)?
    }
    let ty = if def.artifact {
        expect(&expression, &Type::Text)?;
        Type::Draft
    } else {
        if expression.ty == Type::Draft {
            return Err(error(
                "E021",
                "type_check",
                "A draft cannot be aliased",
                "Read its contents with body(draft)",
            )
            .at(def.expr.at));
        }
        expression.ty.clone()
    };
    scope.symbols.insert(name.clone(), ty);
    rules.push(Rule {
        name: name.clone(),
        expression,
        artifact: def.artifact,
        guard,
    });
    Ok(())
}
fn collect<'a>(r: &'a Raw, names: &mut BTreeSet<&'a str>) {
    match &r.op {
        Form::Name(s) => {
            names.insert(s);
        }
        Form::Call(_, args) => {
            for arg in args {
                collect(arg, names)
            }
        }
        Form::Field(e, _) | Form::Count(_, _, e) => collect(e, names),
        _ => {}
    }
}

impl Scope {
    fn require_schema(&self, t: &Token) -> Result<()> {
        if !self.schemas.contains_key(&t.text) {
            return Err(unknown(t.at, &t.text));
        }
        Ok(())
    }
    fn row(&self, row: &Row) -> Result<Record> {
        self.require_schema(&row.kind)?;
        let schema = &self.schemas[&row.kind.text];
        let mut seen = BTreeSet::new();
        let mut fields = BTreeMap::new();
        for (key, raw) in &row.fields {
            unique(&mut seen, key)?;
            let ty = schema
                .get(&key.text)
                .ok_or_else(|| unknown(key.at, &key.text))?;
            let val = if matches!(ty, Type::Evidence(_)) {
                if !matches!(&raw.op, Form::Literal(Value::Unknown)) {
                    return Err(error(
                        "E022",
                        "type_check",
                        "Only a trusted observation can confirm evidence",
                        "Initialize the field with unknown",
                    )
                    .at(raw.at));
                }
                Value::Unknown
            } else {
                let e = self.expression(raw, None)?;
                expect(&e, ty)?;
                let Op::Literal(v) = e.op else {
                    return Err(error(
                        "E016",
                        "type_check",
                        "An initial field needs a constant",
                        "Use a literal or entity reference and put computations in derive",
                    )
                    .at(raw.at));
                };
                v
            };
            fields.insert(key.text.clone(), val);
        }
        if let Some(missing) = schema.keys().find(|k| !fields.contains_key(*k)) {
            return Err(error(
                "E011",
                "type_check",
                format!("Missing field {missing}"),
                "Initialize every field in the schema",
            )
            .at(row.name.at));
        }
        Ok(Record {
            name: row.name.text.clone(),
            kind: row.kind.text.clone(),
            fields,
        })
    }
    fn alias(&self, kind: &Token, alias: &Token) -> Result<()> {
        self.require_schema(kind)?;
        if self.symbols.contains_key(&alias.text) {
            return Err(error(
                "E004",
                "resolve",
                "A query alias shadows a world name",
                "Choose a fresh alias",
            )
            .at(alias.at));
        }
        Ok(())
    }
    fn expression(&self, raw: &Raw, local: Option<(&str, &str)>) -> Result<Expr> {
        let at = raw.at;
        let (ty, op) = match &raw.op {
            Form::Literal(v) => {
                let t = v.scalar_type().ok_or_else(|| {
                    error(
                        "E022",
                        "type_check",
                        "Untyped uncertainty",
                        "Use unknown only to initialize Evidence",
                    )
                    .at(at)
                })?;
                (t, Op::Literal(v.clone()))
            }
            Form::Name(key) => {
                if let Some((alias, kind)) = local
                    && key == alias
                {
                    (Type::Id(kind.into()), Op::Local)
                } else {
                    let ty = self.symbols.get(key).ok_or_else(|| unknown(at, key))?;
                    let op = if matches!(ty, Type::Id(_)) && self.entities.contains(key) {
                        Op::Literal(Value::Id(key.clone()))
                    } else {
                        Op::Read(key.clone())
                    };
                    (ty.clone(), op)
                }
            }
            Form::Field(obj, field) => {
                let base = self.expression(obj, local)?;
                let Type::Id(kind) = &base.ty else {
                    return Err(error(
                        "E006",
                        "type_check",
                        "Only an entity has properties",
                        "Use a typed entity identifier",
                    )
                    .at(at));
                };
                if field.text == "id" {
                    return Ok(base);
                }
                let ty = self.field(kind, &field.text).ok_or_else(|| {
                    error(
                        "E006",
                        "type_check",
                        format!("No field {} on {kind}", field.text),
                        "Check the entity schema",
                    )
                    .at(at)
                })?;
                (ty.clone(), Op::Field(Box::new(base), field.text.clone()))
            }
            Form::Call(name, arguments) => {
                let args = arguments
                    .iter()
                    .map(|arg| self.expression(arg, local))
                    .collect::<Result<Vec<_>>>()?;
                return call(at, name, args);
            }
            Form::Count(kind, alias, where_) => {
                if local.is_some() {
                    return Err(error(
                        "E090",
                        "type_check",
                        "Nested scans are forbidden",
                        "Lift the inner count into a named derivation",
                    )
                    .at(at));
                }
                self.alias(kind, alias)?;
                let predicate = self.expression(where_, Some((&alias.text, &kind.text)))?;
                expect(&predicate, &Type::Bool)?;
                (Type::Int, Op::Count(kind.text.clone(), Box::new(predicate)))
            }
        };
        Ok(Expr { at, ty, op })
    }
}
impl Scope {
    fn send_target(&self, raw: &Raw) -> Result<String> {
        let bad = || {
            error(
                "E020",
                "effect_check",
                "Expected a mail action with an explicit capability",
                "Use send(mail, approved(draft))",
            )
            .at(raw.at)
        };
        if let Form::Name(key) = &raw.op {
            return self
                .actions
                .get(key)
                .cloned()
                .ok_or_else(|| unknown(raw.at, key));
        }
        let Form::Call(name, args) = &raw.op else {
            return Err(bad());
        };
        if name != "send" || args.len() != 2 || !matches!(&args[0].op,Form::Name(m) if m=="mail") {
            return Err(bad());
        }
        let unapproved = || {
            error(
                "E021",
                "type_check",
                "Delivery requires an approved draft",
                "Request host approval and pass approved(draft)",
            )
            .at(args[1].at)
            .types("ApprovedDraft", "Draft or untrusted value")
        };
        let Form::Call(handle, inner) = &args[1].op else {
            return Err(unapproved());
        };
        if handle != "approved" || inner.len() != 1 {
            return Err(unapproved());
        }
        let Form::Name(draft) = &inner[0].op else {
            return Err(unapproved());
        };
        match self.symbols.get(draft) {
            Some(Type::Draft) => Ok(draft.clone()),
            Some(_) => Err(unapproved()),
            None => Err(unknown(inner[0].at, draft)),
        }
    }

    fn instructions(
        &self,
        cmds: &[Command],
        access: Access,
        sim: bool,
    ) -> Result<Vec<Instruction>> {
        if cmds.len() > 128 {
            return Err(limit());
        }
        let mut out = vec![];
        for cmd in cmds {
            let effect = |at| {
                if sim {
                    Err(error(
                        "E034",
                        "effect_check",
                        "A simulation cannot build or deliver a live artifact",
                        "Use a query to preview its inputs",
                    )
                    .at(at))
                } else if access != Access::MockMail {
                    Err(error(
                        "E020",
                        "effect_check",
                        "Host did not supply the MockMail capability",
                        "Request the capability from the host",
                    )
                    .at(at))
                } else {
                    Ok(())
                }
            };
            out.push(match cmd {
                Command::Query(e) => Instruction::Query(self.expression(e, None)?),
                Command::Explain(e) => Instruction::Explain(self.expression(e, None)?),
                Command::Select(kind, alias, filter, items) => {
                    if items.len() > 32 {
                        return Err(limit());
                    }
                    self.alias(kind, alias)?;
                    let local = Some((alias.text.as_str(), kind.text.as_str()));
                    let filter = filter
                        .as_ref()
                        .map(|e| self.expression(e, local))
                        .transpose()?;
                    if let Some(f) = &filter {
                        expect(f, &Type::Bool)?
                    }
                    let fields = items
                        .iter()
                        .map(|e| self.expression(e, local))
                        .collect::<Result<_>>()?;
                    Instruction::Select {
                        kind: kind.text.clone(),
                        filter,
                        fields,
                    }
                }
                Command::Simulate(changes, queries) => {
                    let mut edits = vec![];
                    let mut seen = BTreeSet::new();
                    for (row, field, rhs) in changes {
                        let Some(Type::Id(kind)) = self.symbols.get(&row.text) else {
                            return Err(unknown(row.at, &row.text));
                        };
                        if !self.entities.contains(&row.text) {
                            return Err(unknown(row.at, &row.text));
                        }
                        let key = format!("{}.{}", row.text, field.text);
                        let ty = self
                            .field(kind, &field.text)
                            .ok_or_else(|| unknown(field.at, &key))?;
                        if !seen.insert(key.clone()) {
                            return Err(error(
                                "E004",
                                "resolve",
                                "Duplicate simulated assignment",
                                "Set each property once",
                            )
                            .at(field.at));
                        }
                        if matches!(ty, Type::Evidence(_)) {
                            return Err(error(
                                "E022",
                                "type_check",
                                "Simulations cannot confirm evidence",
                                "Change an estimate instead",
                            )
                            .at(field.at));
                        }
                        let value = self.expression(rhs, None)?;
                        expect(&value, ty)?;
                        edits.push((key, value));
                    }
                    Instruction::Simulate {
                        edits,
                        queries: self.instructions(queries, access, true)?,
                    }
                }
                Command::Build(item) => {
                    effect(item.at)?;
                    if self.symbols.get(&item.text) != Some(&Type::Draft) {
                        return Err(error(
                            "E021",
                            "type_check",
                            "Expected a draft",
                            "Name an artifact to build",
                        )
                        .at(item.at));
                    }
                    Instruction::Build(item.text.clone())
                }
                Command::Commit(e) => {
                    effect(e.at)?;
                    Instruction::Send(self.send_target(e)?)
                }
            })
        }
        Ok(out)
    }
}
impl Scope {
    /// A small typed entry point for agents without language generation.
    pub(crate) fn inspect(
        &self,
        fields: &[String],
        changes: &BTreeMap<String, Value>,
    ) -> Result<Vec<Instruction>> {
        if fields.is_empty() || fields.len() > 32 || changes.len() > 32 {
            return Err(limit());
        }
        let invalid = |name: &str| {
            error(
                "E006",
                "type_check",
                format!(
                    "Invalid structured field {}",
                    name.chars().take(96).collect::<String>()
                ),
                "Query a named derivation and edit only a concrete scalar property",
            )
        };
        let at = Location { line: 1, column: 1 };
        let mut queries = vec![];
        for name in fields {
            let ty = self
                .symbols
                .get(name)
                .filter(|ty| **ty != Type::Draft && !self.entities.contains(name))
                .ok_or_else(|| invalid(name))?;
            queries.push(Instruction::Query(Expr {
                at,
                ty: ty.clone(),
                op: Op::Read(name.clone()),
            }));
        }
        if changes.is_empty() {
            return Ok(queries);
        }
        let mut edits = vec![];
        for (key, value) in changes {
            let (entity, field) = key.split_once('.').ok_or_else(|| invalid(key))?;
            let Some(Type::Id(kind)) = self.symbols.get(entity) else {
                return Err(invalid(key));
            };
            let ty = self.field(kind, field).ok_or_else(|| invalid(key))?;
            if !self.entities.contains(entity)
                || !value.valid()
                || value.scalar_type().as_ref() != Some(ty)
            {
                return Err(error(
                    "E010",
                    "type_check",
                    "Invalid simulated value",
                    "Use a literal matching the host schema, excluding evidence and references",
                )
                .types(
                    ty,
                    value
                        .scalar_type()
                        .map_or_else(|| "non-scalar".into(), |t| t.to_string()),
                ));
            }
            edits.push((
                key.clone(),
                Expr {
                    at,
                    ty: ty.clone(),
                    op: Op::Literal(value.clone()),
                },
            ));
        }
        Ok(vec![Instruction::Simulate { edits, queries }])
    }
}
