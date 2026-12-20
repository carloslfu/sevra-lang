use super::lexer::{Kind, Token, lex};
use crate::{Location, Result, Value, diagnostic::error};

const MAX_DEPTH: usize = 32;

#[derive(Debug)]
pub(crate) struct Raw {
    pub at: Location,
    pub op: Form,
    height: usize,
}

#[derive(Debug)]
pub(crate) enum Form {
    Literal(Value),
    Name(String),
    Field(Box<Raw>, Token),
    Call(String, Vec<Raw>),
    Count(Token, Token, Box<Raw>),
}

pub(crate) struct Row {
    pub name: Token,
    pub kind: Token,
    pub fields: Vec<(Token, Raw)>,
}
pub(crate) struct Definition {
    pub name: Token,
    pub expr: Raw,
    pub artifact: bool,
    pub guard: Option<Raw>,
}
pub(crate) struct Schema {
    pub name: Token,
    pub fields: Vec<(Token, Token, bool)>,
}

#[derive(Debug)]
pub(crate) enum Command {
    Query(Raw),
    Select(Token, Token, Option<Raw>, Vec<Raw>),
    Explain(Raw),
    Simulate(Vec<(Token, Token, Raw)>, Vec<Self>),
    Build(Token),
    Commit(Raw),
}
#[derive(Default)]
pub(crate) struct Module {
    pub schemas: Vec<Schema>,
    pub rows: Vec<Row>,
    pub defs: Vec<Definition>,
    pub watches: Vec<(Token, String)>,
    pub actions: Vec<(Token, Raw)>,
    pub commands: Vec<Command>,
}
impl Module {
    pub fn has_declarations(&self) -> bool {
        !self.schemas.is_empty()
            || !self.rows.is_empty()
            || !self.defs.is_empty()
            || !self.watches.is_empty()
            || !self.actions.is_empty()
    }
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
}

pub(crate) fn parse(input: &str) -> Result<Module> {
    let mut parser = Parser {
        tokens: lex(input)?,
        index: 0,
    };
    let mut m = Module::default();
    while !parser.is("") {
        match parser.peek().text.as_str() {
            "entity" => {
                parser.take();
                let name = parser.ident()?;
                parser.need("{")?;
                let mut fields = vec![];
                while !parser.eat("}") {
                    let field = parser.ident()?;
                    parser.need(":")?;
                    let evidence = parser.eat("Evidence");
                    if evidence {
                        parser.need("<")?
                    }
                    let ty = parser.ident()?;
                    if evidence {
                        parser.need(">")?
                    }
                    fields.push((field, ty, evidence));
                    parser.eat(",");
                }
                m.schemas.push(Schema { name, fields });
            }
            "let" => {
                parser.take();
                let name = parser.ident()?;
                parser.need("=")?;
                let kind = parser.ident()?;
                parser.need("{")?;
                let mut fields = vec![];
                while !parser.eat("}") {
                    let field = parser.ident()?;
                    parser.need(":")?;
                    fields.push((field, parser.expr()?));
                    if !parser.eat(",") && !parser.is("}") {
                        return parser.expected("a comma or }");
                    }
                }
                m.rows.push(Row { name, kind, fields });
            }
            "derive" | "artifact" => {
                let artifact = parser.take().text == "artifact";
                let name = parser.ident()?;
                parser.need("=")?;
                let expr = parser.expr()?;
                let guard = if artifact && parser.eat("when") {
                    Some(parser.expr()?)
                } else {
                    None
                };
                m.defs.push(Definition {
                    name,
                    expr,
                    artifact,
                    guard,
                });
            }
            "watch" => {
                parser.take();
                parser.need("rising")?;
                parser.need("(")?;
                let name = parser.ident()?;
                parser.need(")")?;
                parser.need("propose")?;
                let text = parser.string()?;
                m.watches.push((name, text));
            }
            "action" => {
                parser.take();
                let name = parser.ident()?;
                parser.need("=")?;
                m.actions.push((name, parser.expr()?));
            }
            _ => m.commands.push(parser.command(false)?),
        }
        parser.eat(";");
    }
    if !m.has_declarations() && m.commands.is_empty() {
        return parser.expected("a declaration or command");
    }
    Ok(m)
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.index]
    }
    fn is(&self, s: &str) -> bool {
        self.peek().text == s
    }
    fn take(&mut self) -> Token {
        let t = self.peek().clone();
        if t.kind != Kind::Eof {
            self.index += 1;
        }
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.is(s) {
            self.take();
            true
        } else {
            false
        }
    }
    fn expected<T>(&self, s: &str) -> Result<T> {
        let found = if self.is("") {
            "end of input"
        } else {
            &self.peek().text
        };
        Err(error(
            "E002",
            "parse",
            format!("Expected {s}, found {found:?}"),
            "Check the syntax at this position",
        )
        .at(self.peek().at))
    }
    fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            self.expected(s)
        }
    }
    fn ident(&mut self) -> Result<Token> {
        if self.peek().kind == Kind::Word
            && !matches!(
                self.peek().text.as_str(),
                "true"
                    | "false"
                    | "unknown"
                    | "and"
                    | "or"
                    | "not"
                    | "as"
                    | "where"
                    | "select"
                    | "when"
                    | "mail"
                    | "entity"
                    | "let"
                    | "derive"
                    | "artifact"
                    | "watch"
                    | "action"
                    | "commit"
                    | "build"
                    | "query"
                    | "simulate"
                    | "explain"
                    | "set"
            )
        {
            Ok(self.take())
        } else {
            self.expected("an identifier")
        }
    }
    fn string(&mut self) -> Result<String> {
        if self.peek().kind != Kind::Text {
            return self.expected("a quoted string");
        }
        let t = self.take();
        serde_json::from_str(&t.text).map_err(|_| {
            error(
                "E002",
                "parse",
                "Invalid string escape",
                "Use JSON string syntax",
            )
            .at(t.at)
        })
    }
    fn command(&mut self, simulation: bool) -> Result<Command> {
        if self.eat("query") {
            if self
                .tokens
                .get(self.index + 1)
                .is_some_and(|t| t.text == "as")
            {
                let kind = self.ident()?;
                self.need("as")?;
                let alias = self.ident()?;
                let filter = if self.eat("where") {
                    Some(self.expr()?)
                } else {
                    None
                };
                self.need("select")?;
                let mut fields = vec![self.expr()?];
                while self.eat(",") {
                    fields.push(self.expr()?);
                }
                return Ok(Command::Select(kind, alias, filter, fields));
            }
            return Ok(Command::Query(self.expr()?));
        }
        if self.eat("explain") {
            return Ok(Command::Explain(self.expr()?));
        }
        if self.eat("commit") {
            return Ok(Command::Commit(self.expr()?));
        }
        if self.eat("build") {
            return Ok(Command::Build(self.ident()?));
        }
        if !simulation && self.eat("simulate") {
            self.need("{")?;
            let mut edits = vec![];
            while self.eat("set") {
                let name = self.ident()?;
                self.need(".")?;
                let field = self.ident()?;
                self.need("=")?;
                edits.push((name, field, self.expr()?));
                self.eat(";");
            }
            let mut cmds = vec![];
            while !self.eat("}") {
                cmds.push(self.command(true)?);
                self.eat(";");
            }
            return Ok(Command::Simulate(edits, cmds));
        }
        self.expected("query, explain, simulate, build or commit")
    }

    fn expr(&mut self) -> Result<Raw> {
        self.parse_bp(0, 0)
    }
    fn parse_bp(&mut self, min: u8, depth: usize) -> Result<Raw> {
        let t = self.peek().clone();
        let limit = || {
            error(
                "E090",
                "parse",
                "Expression nesting exceeds 32",
                "Split the expression into named derivations",
            )
            .at(t.at)
        };
        if depth >= MAX_DEPTH {
            return Err(limit());
        }
        let mut height = 1;
        let op = match t.kind {
            Kind::Text => Form::Literal(Value::Text(self.string()?)),
            Kind::Number => {
                self.take();
                let bad = || {
                    error(
                        "E003",
                        "parse",
                        "Integer is out of range",
                        "Use a signed 64-bit value",
                    )
                    .at(t.at)
                };
                let n = t
                    .text
                    .trim_end_matches(['h', 'm'])
                    .parse::<i64>()
                    .map_err(|_| bad())?;
                Form::Literal(if t.text.ends_with('h') {
                    Value::Duration(n.checked_mul(60).ok_or_else(bad)?)
                } else if t.text.ends_with('m') {
                    Value::Duration(n)
                } else {
                    Value::Int(n)
                })
            }
            _ if self.eat("(") => {
                let inner = self.parse_bp(0, depth + 1)?;
                self.need(")")?;
                height = inner.height;
                inner.op
            }
            _ if self.eat("-") || self.eat("not") => {
                let arg = self.parse_bp(6, depth + 1)?;
                height += arg.height;
                Form::Call(if t.text == "-" { "neg".into() } else { t.text }, vec![arg])
            }
            Kind::Word => {
                self.take();
                match t.text.as_str() {
                    "true" | "false" => Form::Literal(Value::Bool(t.text == "true")),
                    "unknown" => Form::Literal(Value::Unknown),
                    "count" if self.eat("(") => {
                        let kind = self.ident()?;
                        self.need("as")?;
                        let alias = self.ident()?;
                        self.need("where")?;
                        let cond = self.parse_bp(0, depth + 1)?;
                        self.need(")")?;
                        height += cond.height;
                        Form::Count(kind, alias, Box::new(cond))
                    }
                    _ if self.eat("(") => {
                        let mut args = vec![];
                        if !self.eat(")") {
                            loop {
                                let arg = self.parse_bp(0, depth + 1)?;
                                height = height.max(arg.height + 1);
                                args.push(arg);
                                if self.eat(")") {
                                    break;
                                }
                                self.need(",")?;
                            }
                        }
                        Form::Call(t.text, args)
                    }
                    _ => Form::Name(t.text),
                }
            }
            _ => return self.expected("an expression"),
        };
        let mut left = Raw {
            at: t.at,
            op,
            height,
        };
        loop {
            if left.height > MAX_DEPTH {
                return Err(limit());
            }
            if self.eat(".") {
                let field = self.ident()?;
                left = Raw {
                    at: field.at,
                    height: left.height + 1,
                    op: Form::Field(Box::new(left), field),
                };
                continue;
            }
            let bp = match self.peek().text.as_str() {
                "or" => 1,
                "and" => 2,
                "==" | "!=" | "<" | "<=" | ">" | ">=" => 3,
                "+" | "-" => 4,
                "*" | "/" => 5,
                _ => break,
            };
            if bp < min {
                break;
            }
            let operator = self.take();
            let right = self.parse_bp(bp + 1, depth + 1)?;
            left = Raw {
                at: operator.at,
                height: left.height.max(right.height) + 1,
                op: Form::Call(operator.text, vec![left, right]),
            };
        }
        Ok(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expressions_and_commands() {
        let m=parse("entity T { n: Int } let first = T {n: 1} derive v = 2 + first.n * 4 query T as x where x.n > 0 select x.id, v").unwrap();
        assert_eq!(m.rows.len(), 1);
        assert!(
            matches!(&m.defs[0].expr.op,Form::Call(op,args) if op=="+" && matches!(&args[1].op, Form::Call(m,_) if m=="*"))
        );
        assert_eq!(m.commands.len(), 1);
    }
    #[test]
    fn invalid_or_huge_programs() {
        for s in [
            "",
            "let a =",
            "query (3",
            "simulate { simulate {} }",
            "entity Person { name Text }",
            "derive a = ?",
        ] {
            assert!(parse(s).is_err(), "{s}");
        }
        for s in ["(".repeat(2500), "1+".repeat(5000)] {
            assert_eq!(parse(&format!("query {s}1")).err().unwrap().code, "E090");
        }
    }
}
