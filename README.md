<p align="center">
  <a href="https://www.sevrahq.com"><img src="docs/sevra.png" alt="Sevra — a world model for AI agents" width="840"></a>
</p>

# Sevra

[Try the playground](https://www.sevrahq.com/#playground) · [Language](LANGUAGE.md) · [Rust API](ARCHITECTURE.md) · [Research](RESEARCH.md) · [Benchmarks](BENCHMARKS.md)

Sevra is an open-source programming language and runtime for AI agents, written in Rust. Define a small world of typed facts, ask what would happen if something changed, and check that a decision still rests on current evidence.

Suppose an assistant drafts an email using revenue report v12. Someone approves the draft. Finance issues v13 before delivery. Reading the latest report tells the assistant what changed. **Can it still use the approval?** Sevra records the inputs read while building the draft, traces the change through the slides and email, and blocks the old request.

**Source preview 0.1.0** · The only delivery target is a simulated outbox. The core works offline without a model. You can also embed it in Rust, connect an MCP client or run the same interpreter in a browser.

## Try it

Install [Rust 1.89 or later](https://rustup.rs/) and Git. The first build downloads dependencies and compiles bundled SQLite.

```sh
git clone https://github.com/carloslfu/sevra-lang
cd sevra-lang
cargo run -- demo stale-plan --offline
```

The assistant needs two working hours to prepare projections for Sarah. A Friday 4 pm arrival pushes the finish to Monday 10 am, missing both the deadline and a meeting. The demo tries four alternatives without changing the schedule. In the next step, Finance delivers v12 early and issues v13 after review.

| Request | Result |
| --- | --- |
| Pass a bare draft to `send` | The compiler rejects it with `E021`. |
| Present an approval whose inputs changed | Commit stops with `R021` and a dependency path. |
| Regenerate the affected drafts and approve again | One local delivery. Retrying the same key returns its receipt. |

The meeting agenda remains valid. Run with `--json` for the complete trace or add `--db demo.sqlite` to create a new journal and verify recovery. Sevra refuses to replace an existing file.

To install just the CLI from the versioned source, run the following from any directory.

```sh
cargo install --locked --git https://github.com/carloslfu/sevra-lang --tag v0.1.0
sevra-lang demo stale-plan --offline
```

## A first program

Paste this into **Write a program** in the [playground](https://www.sevrahq.com/#playground) or save it as `stock.world` and run `cargo run -- run stock.world`.

```text
entity Stock { units: Int, reserved: Int }
let shelf = Stock { units: 12, reserved: 5 }

derive available = shelf.units - shelf.reserved
derive low = available < 4
watch rising(low) propose "Review the next shipment"

query available
simulate {
    set shelf.reserved = 10
    query available
    query low
}
explain available
```

The live shelf has seven units available. The simulation leaves two and proposes a review. The final explanation still shows seven, with the original inputs.

## Work with a saved world

```sh
cargo run -- check examples/assistant.world
cargo run -- init examples/assistant.world --db plans.sqlite --now 2026-12-16T09:00:00-05:00
cargo run -- observe --db plans.sqlite examples/delay.json
cargo run -- read --db plans.sqlite 'explain meeting_at_risk'
cargo run -- read --db plans.sqlite 'simulate { set projections.effort = 1h query finish }'
cargo run -- read --db plans.sqlite --revision 0 'query finish'
cargo run -- history --db plans.sqlite
```

The host supplies time, observations, permissions and approvals. Treat the CLI, journal and Rust owner of a `World` as trusted. Give an untrusted agent a **read-only request interface to an authorized world**. A world is one visibility boundary, including the facts in explanations.

## Embed or connect

The package is `sevra-lang`. The Rust library is `sevra` and the executable is `sevra-lang`. Add this dependency to your project's `Cargo.toml` for an in-memory world.

```toml
[dependencies]
sevra = { package = "sevra-lang", git = "https://github.com/carloslfu/sevra-lang", tag = "v0.1.0", default-features = false }
```

```rust
use sevra::{Access, Moment, Value, World, compile};

fn main() -> sevra::Result<()> {
    let program = compile("derive minutes = 2 * 60", Access::ReadOnly)?;
    let now = Moment::parse("2026-12-16T09:00:00-05:00")?;
    let world = World::memory(program, now, Access::ReadOnly)?;
    assert_eq!(world.scalar("minutes")?.result, Ok(Value::Int(120)));
    Ok(())
}
```

- [Full embedding example](examples/embed.rs) runs with `cargo run --no-default-features --example embed`. It handles stock, uncertain deliveries and review. Add `features = ["sqlite"]` for durable storage.
- [MCP over stdio](ARCHITECTURE.md#connect-an-mcp-client) exposes three read-only tools. Start with `cargo run --quiet -- mcp` for the bundled example.
- [Browser build](ARCHITECTURE.md#browser) uses the same compiler and evaluator. Each run starts from a fresh world.
- [Model experiments](BENCHMARKS.md#planning-study) compare direct structured requests and source programs. `cargo run -- study` uses an offline fixture. External inference requires explicit opt-in.

## What the tests establish

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --locked --all-features --all-targets
cargo run -- eval --suite local --offline --seed 42
cargo run --release -- bench --iterations 200
```

On the [20 synthetic action checks](results/local-42.json), explicit SQL version checks, direct Rust actions and checked Sevra actions each made 20 correct decisions. A control checking current facts and permissions without comparing versions made 12. This supports tracking the basis of a decision. The language still has to earn its cost in a matched agent study.

This preview has bounded worlds, full replay on open, an explicit minute clock, a fixed-offset calendar and a small expression language. It cannot discover missing business rules, verify the truth of a source, isolate tenants inside a world or deliver real mail. [Security and limits](SECURITY.md) · [Decisions](DECISIONS.md) · [Roadmap](ROADMAP.md)

## Contributing

Read [AGENTS.md](AGENTS.md) for the invariants, tests and release checks. A small reproducible example is particularly helpful for unexpected invalidation, misleading diagnostics or disagreements with full recomputation.

[MIT license](LICENSE) · [Sevra website](https://www.sevrahq.com)
