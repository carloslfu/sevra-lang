use super::{Expr, Function, Op};
use crate::{
    Location, Result, Value,
    diagnostic::error,
    value::{MAX_TEXT, Type, work_finish},
};

pub(super) fn call(at: Location, name: &str, args: Vec<Expr>) -> Result<Expr> {
    use Function::*;
    use Type::*;
    let types: Vec<_> = args.iter().map(|arg| &arg.ty).collect();
    let invalid = || {
        error(
            "E013",
            "type_check",
            format!(
                "Invalid arguments to {name} ({})",
                types
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "Check the argument types in the language reference",
        )
        .at(at)
    };
    let literal = |v: Value, ty: Type| {
        Ok(Expr {
            at,
            ty,
            op: Op::Literal(v),
        })
    };
    let (f, ty) = match (name, types.as_slice()) {
        ("time", [Text]) => {
            let Op::Literal(Value::Text(raw)) = &args[0].op else {
                return Err(invalid());
            };
            return literal(Value::instant(raw).map_err(|e| e.at(at))?, Instant);
        }
        ("calendar", args_ty)
            if !args_ty.is_empty() && args_ty.len() <= 256 && args_ty.len() % 2 == 0 =>
        {
            let mut slots = vec![];
            for pair in args.as_chunks::<2>().0 {
                let (Op::Literal(Value::Instant(a)), Op::Literal(Value::Instant(b))) =
                    (&pair[0].op, &pair[1].op)
                else {
                    return Err(invalid());
                };
                slots.push((*a, *b));
            }
            let value = Value::Calendar(slots);
            if !value.valid() {
                return Err(error(
                    "E014",
                    "type_check",
                    "Invalid calendar windows",
                    "List increasing, non-overlapping pairs of time literals",
                )
                .at(at));
            }
            return literal(value, Calendar);
        }
        ("now", []) => (Now, Instant),
        ("work_finish", [Instant, Duration, Calendar]) => (Finish, Instant),
        ("confirmed", [Evidence(_)]) => (Confirmed, Bool),
        ("require", [Evidence(t)]) => (Require, *t.clone()),
        ("forecast", [Evidence(t), b]) if t.as_ref() == *b => (Forecast, *t.clone()),
        ("body", [Draft]) => (Body, Text),
        ("show", [Int | Bool | Text | Instant | Duration | Id(_)]) => (Show, Text),
        ("if", [Bool, a, b]) if a == b && !matches!(a, Draft) => (If, (*a).clone()),
        ("+", [Int, Int]) => (Add, Int),
        ("+", [Text, Text]) => (Add, Text),
        ("+", [Duration, Duration]) => (Add, Duration),
        ("+", [Instant, Duration]) => (Add, Instant),
        ("-", [Int, Int]) => (Sub, Int),
        ("-", [Instant, Instant]) => (Sub, Duration),
        ("-", [Duration, Duration]) => (Sub, Duration),
        ("-", [Instant, Duration]) => (Sub, Instant),
        ("*", [Int, Int]) => (Mul, Int),
        ("/", [Int, Int]) => (Div, Int),
        ("neg", [Int]) => (Neg, Int),
        ("neg", [Duration]) => (Neg, Duration),
        ("and", [Bool, Bool]) => (And, Bool),
        ("or", [Bool, Bool]) => (Or, Bool),
        ("not", [Bool]) => (Not, Bool),
        ("==" | "!=", [a, b]) if a == b && !matches!(a, Draft | Evidence(_)) => {
            (if name == "==" { Eq } else { Ne }, Bool)
        }
        ("<" | "<=" | ">" | ">=", [a, b])
            if a == b && matches!(a, Instant | Int | Duration | Text) =>
        {
            (
                match name {
                    "<" => Lt,
                    "<=" => Le,
                    ">" => Gt,
                    _ => Ge,
                },
                Bool,
            )
        }
        ("send" | "approved" | "approve" | "commit" | "observe", _) => {
            return Err(error(
                "E033",
                "effect_check",
                "A pure expression cannot perform this effect",
                "Keep authorization and mutation outside expressions",
            )
            .at(at));
        }
        _ if types.iter().any(|t| matches!(t, Evidence(_))) => {
            return Err(error(
                "E022",
                "type_check",
                "Evidence needs explicit handling",
                "Use confirmed, require or forecast",
            )
            .at(at));
        }
        _ => return Err(invalid()),
    };
    Ok(Expr {
        at,
        ty,
        op: Op::Call(f, args),
    })
}

pub(crate) fn apply(f: Function, args: &[Value]) -> std::result::Result<Value, &'static str> {
    use Function as F;
    use Value::*;
    let overflow = "Arithmetic overflow or division by zero";
    let bad = "Internal type mismatch";
    let v = match (f, args) {
        (F::Confirmed, [a]) => Bool(matches!(a, Confirmed(_))),
        (F::Require, [Confirmed(v)]) => *v.clone(),
        (F::Require, [Disputed]) => return Err("Conflicting evidence"),
        (F::Require, [Unknown]) => return Err("Missing evidence"),
        (F::Body, [Text(s)]) => Text(s.clone()),
        (F::Show, [v]) => Text(v.to_string()),
        (F::Finish, [Instant(start), Duration(effort), Calendar(slots)]) => Instant(
            work_finish(*start, *effort, slots).ok_or("Insufficient calendar availability")?,
        ),
        (F::Add, [Int(a), Int(b)]) => Int(a.checked_add(*b).ok_or(overflow)?),
        (F::Add, [Text(a), Text(b)]) if a.len() + b.len() <= MAX_TEXT => Text(format!("{a}{b}")),
        (F::Add, [Text(_), Text(_)]) => return Err("Text exceeds the 16 KiB limit"),
        (F::Add, [Instant(a), Duration(b)]) => Instant(a.plus(*b).ok_or(overflow)?),
        (F::Add, [Duration(a), Duration(b)]) => Duration(a.checked_add(*b).ok_or(overflow)?),
        (F::Sub, [Int(a), Int(b)]) => Int(a.checked_sub(*b).ok_or(overflow)?),
        (F::Sub, [Instant(a), Instant(b)]) => Duration(a.since(*b)),
        (F::Sub, [Instant(a), Duration(b)]) => {
            Instant(a.plus(b.checked_neg().ok_or(overflow)?).ok_or(overflow)?)
        }
        (F::Sub, [Duration(a), Duration(b)]) => Duration(a.checked_sub(*b).ok_or(overflow)?),
        (F::Mul, [Int(a), Int(b)]) => Int(a.checked_mul(*b).ok_or(overflow)?),
        (F::Div, [Int(a), Int(b)]) => Int(a.checked_div(*b).ok_or(overflow)?),
        (F::Neg, [Int(a)]) => Int(a.checked_neg().ok_or(overflow)?),
        (F::Neg, [Duration(a)]) => Duration(a.checked_neg().ok_or(overflow)?),
        (F::Not, [Bool(a)]) => Bool(!a),
        (F::Eq, [a, b]) => Bool(a == b),
        (F::Ne, [a, b]) => Bool(a != b),
        (F::Lt | F::Le | F::Gt | F::Ge, [a, b]) => {
            let ordering = match (a, b) {
                (Instant(x), Instant(y)) => x.cmp(y),
                (Duration(x), Duration(y)) | (Int(x), Int(y)) => x.cmp(y),
                (Text(x), Text(y)) => x.cmp(y),
                _ => return Err(bad),
            };
            Bool(match f {
                F::Lt => ordering.is_lt(),
                F::Le => ordering.is_le(),
                F::Gt => ordering.is_gt(),
                _ => ordering.is_ge(),
            })
        }
        _ => return Err(bad),
    };
    Ok(v)
}
