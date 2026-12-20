# The Sevra language

Sevra programs describe typed records and the calculations that depend on them. A host loads one module into a `World`. An agent can then send short **requests** against its names. All declarations and commands in the input must pass checking before evaluation starts.

[Run a program in your browser](https://www.sevrahq.com/#playground) · [Assistant](examples/assistant.world) · [Inventory](examples/inventory.world) · [Embedding](examples/embed.rs)

## A complete world

```text
entity Person { name: Text }
entity Report { owner: PersonId, version: Int, arrived: Evidence<Instant> }
let sarah = Person { name: "Sarah" }
let sales = Report { owner: sarah, version: 12, arrived: unknown }

derive received = confirmed(sales.arrived)
derive report_name = "Sales v" + show(sales.version)
watch rising(received) propose "Prepare a summary"

artifact note = report_name + " for " + sales.owner.name when received
action notify = send(mail, approved(note))

query Report as r where r.owner == sarah select r.id, r.version
query received
simulate {
    set sales.version = 13
    query report_name
}
explain report_name
```

The table contains `sales` and `12`. The report has no confirmed arrival yet, so `received` is false. The simulation returns `"Sales v13"`. The explanation reads version 12 from the original module. Only the host can report an arrival or approve the resulting note.

## Values and references

| Type | Literal or constructor | Meaning |
| --- | --- | --- |
| `Int` | `42`, `-5` | Signed 64-bit arithmetic. Overflow and division by zero produce evaluation errors. |
| `Bool` | `true`, `false` | Conditions require an actual boolean. |
| `Text` | `"Hello, 世界"` | UTF-8 with JSON escapes, capped at 16 KiB. |
| `Duration` | `30m`, `2h` | Signed whole minutes. Hours convert to minutes. |
| `Instant` | `time("2026-12-18T16:00:00-05:00")` | RFC 3339 with a required offset, aligned to a minute. Comparisons use UTC. |
| `Calendar` | `calendar(start, end, ...)` | One to 128 pairs of literal instants, ordered, nonempty and non-overlapping. |
| `PersonId` | `sarah` or `sarah.id` | The stable name of a `Person` entity. Every entity type has its own ID type. |
| `Evidence<T>` | `unknown` initially | A host may confirm a value of type `T`. It may later be disputed or withdrawn. |

Entity fields cover the scalar, calendar, ID and evidence types in the table. Evidence wrappers cannot nest. The compiler reserves the field `id`. All declared fields must appear exactly once in an initializer. Initial values are literals, literal constructors or references to concrete entities. A module may refer to an entity declared later in that module. Use `derive` for computations.

`Draft` is the type of a named `artifact`. `approved(note)` requests the host's current approval for that draft. The checker recognizes this form **only inside a send action**. The host retains the actual grant. Neither `Draft` nor `ApprovedDraft` is a field type or a value that a program can construct from text.

## Expressions

Operators are listed from tightest to loosest. Binary operators associate to the left.

| Operators | Arguments and result |
| --- | --- |
| `.` | Follow an ID to a field. `report.owner.name` reads both the relationship and the referenced name. |
| `-x`, `not x` | Negate an integer or duration, or invert a boolean. |
| `*`, `/` | Two integers. Division truncates toward zero. |
| `+`, `-` | Integer pairs or duration pairs. Add a duration to an instant or subtract it. Subtract two instants for elapsed duration. `+` also concatenates text. |
| `==`, `!=` | Same-type values except drafts and evidence. |
| `<`, `<=`, `>`, `>=` | Same-type text, integer, duration or instant. Same precedence as equality. |
| `and` | Two booleans. The right operand is skipped when the left is false. |
| `or` | Two booleans. The right operand is skipped when the left is true. |

| Built-in | Behavior |
| --- | --- |
| `if(test, yes, no)` | Checks both branches for the same non-draft type. Evaluates only the chosen branch. |
| `now()` | The host's logical clock. A read creates a clock dependency. |
| `work_finish(start, effort, calendar)` | Consume available minutes in half-open windows. Skip breaks and unavailable days. Finishing at the end of a window is valid. Negative effort or insufficient availability fails. |
| `confirmed(e)` | True only when the evidence is confirmed. |
| `require(e)` | Return the confirmed value. Missing and disputed evidence fail distinctly. |
| `forecast(e, fallback)` | Use confirmed evidence when present. Otherwise evaluate the fallback and mark the reading provisional. |
| `body(draft)` | Read a built, current draft. An absent or stale draft gives an evaluation error. |
| `show(x)` | Convert an integer, boolean, instant, duration, ID or text to text. |
| `count(T as row where condition)` | Count matching records, tracking collection membership and the fields inspected. |

A provisional value remains provisional through calculations, branching on that value and simulated assignments. A forecast cannot establish a deliverable artifact. `confirmed(e)` tests knowledge status. The host must still decide which facts require evidence. Plain estimates stored as ordinary facts have no automatic uncertainty label.

An input can be withdrawn even when its schema says `Int` or `Instant`. A subsequent ordinary read yields an error instead of a fabricated zero or date. Use `Evidence<T>` where an explicit missing-data branch is part of the model.

## Requests

A request cannot redeclare the host model, add permissions or introduce facts.

```text
query finish
query Commitment as c where c.owner == carlos select c.id, c.recipient.name
explain meeting_at_risk
```

These snippets run against [assistant.world](examples/assistant.world). A scalar result contains `result.Ok` or `result.Err`, a `provisional` flag and the immediate input versions. `explain` adds the transitive dependency map. For a stale draft, the stored invalidation path identifies the first observed cause. A table returns rows ordered by stable ID plus its read set. A failed filter or projection fails the table request.

```text
simulate {
    set revenue.expected = time("2026-12-18T16:00:00-05:00")
    set projections.effort = 1h
    query finish
    explain at_risk
}
```

A simulation evaluates **all assignment expressions against the same original snapshot**. It applies their values together, propagates changes and runs its reads. Results include the base revision, right-hand-side readings, changed keys, recomputed names, invalidations and proposals. The live world, journal, approvals and outbox remain unchanged. There is no promotion of a simulation to production.

Targets must be distinct fields on concrete entities. Evidence fields, nested simulations, building drafts and sending are forbidden inside the block. Actual observations and insertion use the host API.

## Drafts and effects

A draft freezes the text, guard and inputs read at build time. It stays stale until rebuilt. Build upstream drafts first. The example host supplies confirmed evidence, advances the clock for the required work, builds the artifacts and simulates review.

```text
build financials
build presentation
build investor_email
commit deliver
```

The host checks and handles each effect as a **separate request**. `World::run` and `World::read` execute read-only commands. A successful `check` for an effect only establishes eligibility. Use `World::build` or `World::prepare` followed by `World::commit` with a host-supplied idempotency key. `commit deliver` expands to `commit send(mail, approved(investor_email))`. An action declaration describes this contract and grants no permission.

| Situation | Outcome |
| --- | --- |
| `commit send(mail, investor_email)` under `MockMail` | Static `E021`. The expression lacks the approved handle. |
| A valid send under `ReadOnly` | Static `E020`. |
| A valid handle with no current approval | Dynamic `R020`. |
| Inputs changed since review | Dynamic `R021` with an invalidation path. |
| Another generation was built | Dynamic `R022` for the old prepared request. |
| Authorization removed after checking | Dynamic `R019`. |
| Same draft sent under a different key | Dynamic `R024`. |
| Same key used for a different request | Dynamic `R025`. |

The first two outcomes are compiler checks. The others rely on current host state. See the [transaction protocol](ARCHITECTURE.md#delivery-protocol).

## Grammar outline

```ebnf
module      = (declaration | command)+
request     = command+
declaration = "entity" Name "{" (Name ":" type ","?)* "}"
            | "let" Name "=" Name "{" fields? "}"
            | "derive" Name "=" expr
            | "watch" "rising" "(" Name ")" "propose" String
            | "artifact" Name "=" expr ("when" expr)?
            | "action" Name "=" send
fields      = Name ":" expr ("," Name ":" expr)* ","?
type        = base | "Evidence" "<" base ">"
base        = "Bool" | "Int" | "Text" | "Duration" | "Instant" | "Calendar" | EntityId
command     = read | "simulate" "{" edit* read* "}"
            | "build" Name | "commit" send
edit        = "set" Name "." Name "=" expr
read        = "query" expr | "explain" expr
            | "query" Name "as" Name ("where" expr)? "select" expr ("," expr)*
send        = Name | "send" "(" "mail" "," "approved" "(" Name ")" ")"
expr        = literal | Name | expr "." Name | "(" expr ")"
            | unary expr | expr binary expr | Name "(" arguments? ")"
            | "count" "(" Name "as" Name "where" expr ")"
arguments   = expr ("," expr)*
```

Whitespace and `//` line comments separate tokens. A semicolon is optional after a declaration, command or edit. Names match `[A-Za-z_][A-Za-z0-9_]*`, at most 80 bytes. Keywords such as `query`, `where`, `true`, `mail` and `unknown` are reserved. Integer literal magnitudes must fit in `i64` before negation. Predicates cannot nest scans. Derivations can refer forward, but the complete dependency graph, including untaken branches, must be acyclic.

## Repair an invalid program

```sh
cargo run -- check examples/unapproved.world --mock-mail --json
```

This command intentionally exits unsuccessfully. Read the diagnostic on standard error. It provides a stable code, phase, message, suggested repair and, where available, expected and actual types, dependency path and one-based source location. Columns count Unicode scalars. `E001–E003` cover lexical and parse errors, `E004–E006` names and fields, `E010–E016` values and schemas, `E020–E022` authority and uncertainty, `E030` cycles, and `E033–E035` forbidden effects and request forms. `E090` and `R090` report resource limits.

The [paired compiler tests](tests/compiler.rs) show a passing and failing input for each major guarantee. A type-correct program can still be wrong about the world.
