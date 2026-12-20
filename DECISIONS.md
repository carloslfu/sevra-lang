# Engineering decisions

December 20, 2026 · Source preview 0.1

The initial unit of work is a decision that can expire between planning and execution. The counterexample to every design is an assistant that can read v13 perfectly and still send a draft written from v12. The [design](ARCHITECTURE.md) and [measurements](BENCHMARKS.md) describe what is implemented. Each decision below has a reason to revisit it.

## 1. One small Rust library with optional adapters

Use one package with internal modules until separate crates have distinct consumers. The library is `sevra`, the package and CLI are `sevra-lang`, and source files use `.world`. A distinct executable avoids collisions with existing tools named Sevra. Rust 1.89 is the tested floor. The memory library works without default features. CLI, SQLite and WebAssembly are separable. The binding and native CLI invoke the same interpreter.

A service, an async runtime, a provider SDK and a distributed execution framework would complicate offline embedding. Split out the host integrations if downstream users need them independently. Keep the core free of provider-specific semantics.

## 2. Use stable IDs and ordinary fields

Name records explicitly. Type each reference with its target schema. Use ordered maps for predictable scans, diagnostics and event output. Follow relationships through normal field access. A changing recipient is one observation. A changing name on that recipient is another. Both can invalidate the same draft.

The initial model assumes the host resolved identities correctly. It supports insertion and withdrawal of field values. It has no entity deletion, schema migration, automatic resolution of aliases or generalized temporal joins. Add those with historical identity tests when a second real workload needs them.

## 3. Keep assumptions provisional

Store a value, effective time, observed time, source and revision. Preserve ties as disputes and late arrivals as history. A later equal observation still changes provenance. A fallback contaminates calculations that actually consume it, including simulated assignments. The domain declares which fields require evidence. Explicitly labeled estimates let the assistant plan before a report arrives.

This policy can invalidate more drafts than strictly necessary. A disjoint change to one element of a large property still invalidates that property. The policy also cannot catch missing reads. Measure both false blocks and missed changes before relaxing validation. Confidence scores require calibration and a domain-specific combination rule.

## 4. Check structure early and revalidate at use

Compile a whole module to typed, bounded instructions. Allow much shorter requests against its catalog. Use a handwritten parser and an interpreter so errors can point to a source location and every operation can be metered. There are no user-defined loops or recursive rules. Named actions encode eligible shapes. The host issues actual approvals.

The compiler can reject a bare draft. It cannot prove an approval will still be current after another writer runs. Check program identity, authority, lineage, expiry and generation at commit. A correct type is also silent about factual truth. General typestate, probabilistic inference, native extensions and a JIT would need evidence of a specific limitation.

## 5. Order statically and track reads dynamically

Topologically sort all potential dependencies. Record actual reads as the evaluator runs. Use one ordered queue per transaction. Maintain reverse edges for changed predicates, references, membership and clock access. Recompute formulas eagerly, keep reviewed documents frozen and preserve the first stale cause.

The first implementation rebuilt index entries even when only the versions moved. Reusing unchanged read sets reduced the one-of-256 update median from 44.917 to 29.542 microseconds in a [paired measurement](BENCHMARKS.md#engine-performance). Candidate map structure still costs time. Benchmark deeper graphs and bursty writes before considering a specialized persistent index. Datalog or differential operators become attractive for recursive queries or high-cardinality joins.

## 6. Prefer a replayable local journal for this scale

The durable backend uses bundled SQLite through rusqlite. Rust owns the model, evaluator and validation. SQLite supplies atomic appends under competing writers. Keep the module and accepted events sufficient to reconstruct derived values, drafts and mock receipts. Refuse a stale writer even when its particular edit appears unrelated. This coarse policy is easy to test.

A host must reopen and revalidate on a head mismatch. Recovery grows with history. Consider snapshots plus replay checksums after measuring realistic histories. Use a service database or existing workflow host if multiple independent writers are essential. External once-only delivery cannot follow from the local transaction alone.

## 7. Make the simulation disposable

Use the normal evaluator over a candidate snapshot. Compute every edit against the same base and return the assumptions and consequences. Do not merge the branch or enqueue effects. A successful preview can be obsolete immediately. A later real edit requires the normal host path. Explicit calendar windows handle gaps and weekends. The host is responsible for constructing correct offsets, holidays and time-zone transitions.

## 8. Keep a structured path to test the value of syntax

Direct `inspect` and `action` requests are supported alongside source. A capable SQL policy matched the runtime on all local histories. That result narrows the case for a new language to composition, maintenance, portability, feedback and measurable agent outcomes. Use the direct tools for fixed requests if they work better. Continue to test conventional implementations with the same information.

## 9. Keep inference optional and visible

The default provider is a deterministic fixture. The optional local adapter targets one specific model through a supported client interface with explicit user activation. It has no silent API fallback. The model proposes requests. A trusted evaluator grades them. No model-generated fact or plan is implicitly authorized. Use independent trials for performance claims, retain failed attempts in the denominator and distinguish tokens, quota, currency and latency. [Protocol and limits](BENCHMARKS.md#planning-study)

## 10. Publish a source preview

Use the MIT license for the source and a pinned lockfile for repeatable checks. Dataset licenses and upstream protocols remain separate. Keep demonstrations synthetic and source-controlled. WebAssembly is a build artifact. A stable package API, durable-format compatibility and any production connector are separate release decisions.
