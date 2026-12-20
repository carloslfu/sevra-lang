# How Sevra works

A Sevra world is a typed set of records, a graph of calculations and frozen drafts, and a sequence of accepted host events. The host owns the world. An agent submits a small request against that world. The same evaluator handles a structured Rust request, a program and a hypothetical branch.

```mermaid
flowchart LR
    A[Module] --> C[Compiler]
    B[Agent request] --> C
    C --> Q[Checked instructions]
    H[Trusted host] -->|Observations, clock, review| T[Candidate state]
    Q -->|Read| W[Live snapshot]
    Q -->|Simulate| S[Disposable snapshot]
    W --> S
    W --> T
    Q -->|Host selects one effect| T
    T --> V[Recompute and validate]
    V -->|Accepted event| J[(Journal)]
    J -->|Publish or replay| W
    S --> O[Values, reasons and changes]
    W --> O
```

## Getting started in Rust

```sh
cargo run --no-default-features --example embed
cargo doc --no-deps --all-features --open
```

The [embedding example](examples/embed.rs) loads inventory, tests a smaller shipment, accepts a count from a receiving desk and simulates an approved notification. Replace [the module](examples/inventory.world) and the trusted observations to use a different domain. No daemon or async runtime is required.

| Host operation | API |
| --- | --- |
| Check a complete module | `compile(source, access)` returns an opaque `Program` |
| Initialize a world | `World::memory` or `World::create` with explicit time and a fresh grant |
| Open a saved world | `World::open` for a writer or `World::snapshot` for a detached view |
| Discover a world | `catalog` for names, types, current time and revision |
| Check and read requests | `check` then `execute`, or `read` in one step |
| Avoid source generation | `inspect` for existing derived names and optional field changes, `action` for an existing action |
| Change the world | `observe` an atomic batch, `insert` one typed row, `advance` the clock |
| Review a change | `Delta` for changed keys, recomputation, invalidation paths and rising-edge proposals |
| Look back | `events`, `read_at(revision, source)` and `as_of(key, effective, known_revision)` |
| Mock delivery | `build`, inspect the body and generation, `approve`, `prepare`, `commit` |

Check both layers of a scalar result. An outer `Err(Diagnostic)` is a rejected operation. A successful read can contain `reading.result.Err` for a temporarily unavailable calculation. A successful value can carry `provisional = true`. A consumer that drops either field loses useful safety information.

## Compilation

[Lexing](src/language/lexer.rs) and a [Pratt parser](src/language/syntax.rs) preserve locations. [Checking](src/language/check.rs) resolves schemas, declares stable, typed entity IDs, checks constant rows and validates the graph of rules, guards and drafts. A topological order covers every potential dependency, including both sides of a conditional. A cycle produces an error with a path. Self-references between records are fine if the program follows a finite path.

Checked expressions carry types and resolved operations. Built-ins have [explicit signatures and evaluation rules](src/language/functions.rs). There is no dynamic code loader. The program is immutable. A request is checked against the current scope, including inserted rows. It retains the loaded program's identity, so passing it to another world or a reopened instance fails. The [language guide](LANGUAGE.md) gives examples and phase boundaries.

## What a fact means

`revenue.version` is a key. Its value might be 12, but its **revision** could be 4. Never compare the report number to a journal revision. A fact also records a source, effective instant and observation instant. The host assigns the initial instant and supplies a nondecreasing logical clock. Effective time may lag observation time. Facts about a future deadline can be learned today.

[Merge policy](src/engine/transaction.rs) for a single property follows these rules.

1. The latest effective instant wins. A delayed observation with an earlier effective instant stays in the journal. It can still change what we know about an earlier date.
2. At the same effective instant, the revision-zero initializer may be replaced. After that, equal values leave the head unchanged. Contradictory values create a dispute. A newer effective observation resolves it.
3. A retraction supplies `null` for the property. Its value becomes unknown. A later confirmation replaces it. The original assertion remains in history.
4. Even an equal value at a later effective instant is a new basis for a decision. Going from A to B and back to A cannot revive an old approval.

An accepted event advances the journal even if no field head changes. Advancing observed time can also affect rules that read `now()`. `read_at` asks what a query returned at a journal prefix. `as_of` separately controls the effective instant of a single fact and the last event the caller could know about. Neither operation predicts the future.

## Reactive evaluation

The [interpreter](src/engine/evaluate.rs) returns the value or failure, a provisional flag and the versions of **actual** immediate reads. Following a reference records the relationship and the remote property. Branches and boolean operators short circuit. A scan reads `#Type` for membership even when empty, plus the properties its predicate inspects. The clock is keyed by `$now`. Failed calculations retain the reads taken on their way to failure so subsequent observations can repair them.

Each materialized cell stores that reading. A [reverse index](src/engine/reactive.rs) maps keys to dependent rule indices. One event can change several roots. A sorted set of pending indices coalesces paths through a diamond. The lowest index runs first, so all changed parents are settled before a child runs. When a conditional switches sides, the old edges disappear and the new ones take effect. When only versions change, snapshots share the same reverse index.

Ordinary derivations recompute eagerly. A rising boolean can propose text. Drafts freeze at build time. A later change marks the affected draft stale, propagates the first cause and reports affected approvals. A stale draft never refreshes itself. Old approvals stay available for validation and history. A successful rebuild always has a new generation. A returned explanation contains actual dependencies and the current facts, together with any stored stale path. Consult the journal for prior values.

The work depends on reachable rules, their read costs and index maintenance. The candidate still copies ordered map structure, while sharing immutable values with `Arc`. A collection predicate scans rows. A single changed key can fan out to every rule. The [measurements](BENCHMARKS.md#engine-performance) quantify some of those costs.

## Simulation

All right-hand sides see the original snapshot. Sevra records the assumptions, applies changes together to a private copy, then uses the same propagation logic. The result includes the base revision, a delta and the requested outputs. A provisional value copied into a field stays provisional. No branch can create evidence, approve, insert, commit or write a journal. Dropping the branch discards it. Results describe consequences **under the encoded rules**. They carry no claim about causal effects outside those rules.

## Delivery protocol

1. The host chooses `Access::MockMail`. A checked declaration such as `action deliver = send(mail, approved(investor_email))` describes the contract. A bare draft fails the checker.
2. `build` evaluates the guard and body, records their versions and refuses failed or provisional input. The [assistant host](src/assistant.rs) also checks that the two working hours have elapsed. This is a scheduling policy of the example.
3. The reviewer sees the body and generation. The host supplies the reviewed generation, reviewer label and an expiry strictly after the current instant. A reviewer label alone has no authority.
4. `prepare` binds the draft, approval revision, generation, program and idempotency key. An agent cannot supply a serialized grant. Preparation is allowed to race a change.
5. `commit` rechecks the program and access. An identical completed request returns its recorded receipt. A collision with a different request fails. Fresh deliveries require an unexpired matching approval, current generation, a successful walk of all transitive input versions and no previous delivery for that generation.
6. The accepted event records one simulated outbox entry. Retrying after reopening requires preparing again against the same reviewed generation and key. A receipt acknowledges a historical delivery. It gives no permission for another.

For the [executive example](examples/assistant.world), the v13 change can follow `revenue.version → financials → presentation → investor_email → approval(investor_email)`. The agenda only reads the meeting time. A real mail provider would require its own authorization, outbox worker, reconciliation and duplicate handling. The preview has no such connector.

## Persistence and concurrent hosts

[World](src/engine/world.rs) validates a private candidate, then appends the accepted event, then publishes the candidate. A failure drops the candidate. Memory and SQLite use the same event semantics. The [SQLite format](src/engine/journal.rs) has one format-1 module and genesis instant, and a table of ordered JSON events with contiguous sequence numbers. SQLite uses `synchronous=FULL` and an immediate write transaction. A writer compares the persisted sequence head with its loaded prefix inside that transaction. A mismatch returns `R031`. Reopen, recheck inputs and obtain a fresh decision before trying again. Existing handles do not automatically refresh.

Recovery recompiles the saved module and replays the prefix, including prior simulated deliveries, without performing external work. The caller supplies access afresh. `snapshot` opens SQLite read-only and closes it after reading. Replay currently scales with the history. There is no snapshot compaction, cross-version migration guarantee or distributed coordination. A durable journal is sensitive trusted data. See [Security](SECURITY.md).

## Connect an MCP client

Build once with `cargo build --locked --release`. Point a local stdio client at the absolute binary path. A minimal client configuration looks like this.

```json
{
  "mcpServers": {
    "sevra": {
      "command": "/absolute/path/to/sevra-lang/target/release/sevra-lang",
      "args": ["mcp"]
    }
  }
}
```

The default uses the assistant at revision zero. For a saved world use `["mcp", "--db", "/absolute/path/plans.sqlite"]`. For a module supply `--file` and `--now`. The host chooses a single visible world at launch. Restart to refresh.

| Tool | Example arguments |
| --- | --- |
| `world_schema` | `{}` |
| `world_check` | `{"source":"query finish"}` |
| `world_read` | `{"source":"simulate { set projections.effort = 1h query finish }"}` |

The [server](src/mcp.rs) supports a bounded subset of newline-delimited JSON-RPC over [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio). It handles [2025-11-25 initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) and [2026-07-28 per-request metadata](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) with [discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover). Tools return structured content and a text equivalent. No tool accepts a database path or grants effects. The [protocol tests](tests/mcp.rs) exercise both forms.

## Browser

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.126 --locked
scripts/web.sh
node --experimental-default-type=module scripts/test-web.mjs
```

Use Node 22 and Cargo's default target directory. The build emits `pkg/sevra.js` and `pkg/sevra_bg.wasm`. Initialize the JS module, call `playground(mode, source)` and parse the returned JSON. Preserve 64-bit integers when displaying the result. The [binding](src/playground.rs) creates a fresh in-memory world per call. `program` runs a read-only module. `schedule` accepts assistant requests. `approved`, `stale` and `renewed` supply three fixed review states. The hosted [playground](https://www.sevrahq.com/#playground) runs the module in a worker. The build excludes CLI, SQLite and model integrations.
