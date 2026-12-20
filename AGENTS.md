# Working on Sevra

Sevra is a Rust programming language and an embeddable reactive world model. Keep the offline path useful on its own. Start with [README](README.md), [language](LANGUAGE.md), [architecture](ARCHITECTURE.md), [security](SECURITY.md) and [decisions](DECISIONS.md). [Roadmap](ROADMAP.md) separates proposed work from shipped behavior.

## Boundaries

- Keep a single checked semantics for the library, CLI, WebAssembly and MCP. The crate is `sevra`. Package and binary are `sevra-lang`. Preserve the independent `--no-default-features` core and Rust 1.89 compatibility.
- The host owns the schema, time, evidence, access grants and review. Treat model output, documents and tool results as untrusted. A world is one visibility boundary. Include no credentials, private records or real delivery integrations in examples or tests.
- All sends target a mock outbox. Preserve compile-time effect and uncertainty checks, opaque request binding, expiry and generation checks, commit-time lineage validation and idempotency. Failed transactions cannot publish partial state.
- Keep evaluation deterministic. Use logical time and ordered results. Record actual reads including failed expressions, dynamic references, membership and the clock. Test conditional edge replacement and equivalence to full recomputation. Rebuilding a draft requires fresh review even if its text stays the same.
- Evaluate every hypothetical assignment against the original snapshot. Preserve provisional status and input provenance. A branch cannot escape into the durable world.
- Keep parsing, interpretation, outputs, histories and provider use bounded. Treat existing journals as private. For a format change, provide replay tests and document compatibility.
- Model experiments are optional. Never extract authentication material, switch billing modes, spend an allowance without opt-in or run live inference in CI. Keep raw datasets, local SQLite files and checkpoints under ignored `runs/`. Publish only reviewed summaries with revision, seed and methodology.

## Change loop

Make small, reviewable commits. Add both accepted and rejected programs for new static guarantees. Check diagnostic locations. Add a regression test for each runtime fix and exercise the public path users will take. Update the guides and benchmark limitations with the implementation. Keep speculative abstractions out until there is a second concrete use.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --all-features --all-targets
cargo test --locked --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --all-features --no-deps
cargo run --locked -- check examples/assistant.world
cargo run --locked -- demo stale-plan --offline
cargo run --locked -- eval --suite local --offline --seed 42 --jobs 2
cargo run --locked -- study --arm direct
cargo run --locked -- study --arm language
cargo run --locked --no-default-features --example embed
```

For target changes run the [WebAssembly smoke test](ARCHITECTURE.md#browser) and inspect [.github/workflows/ci.yml](.github/workflows/ci.yml). Keep generated binaries out of this source repository. For performance changes, record before and after on the same host and check correctness independently. See [benchmarks](BENCHMARKS.md) for the comparison protocol. Separate a model's proposed decision from the result of runtime enforcement. Report what actually ran.
