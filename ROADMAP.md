# Roadmap

## What works in the source preview

- A checked Rust interpreter with source locations, typed records, relationships, uncertain inputs, derivations, bounded queries, proposals, disposable simulations and explanations.
- An in-memory world and a local SQLite journal with explicit time, late and conflicting observations, historical reads, actual dependency capture, transitive draft invalidation, expiring review and an idempotent mock outbox.
- The [assistant](examples/assistant.world) and [inventory](examples/inventory.world) domains. CLI, Rust library, a read-only MCP server and a WebAssembly [playground](https://www.sevrahq.com/#playground).
- [Local action checks, engine timings, public fixture selection and retrieval coverage](BENCHMARKS.md). Both proposal interfaces and the repair harness run on a fixture. A supervised Codex adapter has a login and compatibility preflight only. No live Astra comparison has run.

The next decision is whether a checked request language improves outcomes enough to justify its learning and integration costs. The answer can be different for an application developer and a model.

## Next experiment

1. **Change a policy.** Add delegated recipients, a role condition and list membership in a new set of assistant histories. Implement the same behavior with typed Python or Rust and SQL. Include a missing dependency, a changed reference, a late correction and an irrelevant edit. Keep acceptance cases hidden from both implementers until the comparison. Measure edit time, test burden, defects and false blocks.
2. **Calibrate the provider.** Under authorized conditions, run one disjoint, supervised programming probe per interface. Confirm the returned model identity if available, generation settings, schema behavior, token counts and actual billing. Stop on ambiguous usage. Redesign the measurement if the client cannot supply comparable settings. Preserve offline research when live capacity is unavailable.
3. **Compare proposals.** Freeze new questions beyond the six published plumbing checks. Randomize arm order within scenario, freeze a common evidence packet and issue equal permissions. Score the first plan, a bounded repair, the decision before any guard and the eventual effect separately. Add a prompt-only decision arm so the result of enforcement cannot be mistaken for reasoning.
4. **Verify on held-out changes.** Extend to a second workflow where the correct policy changes after deployment. Keep a competent baseline maintainer and equal access to time, feedback and tools. If a small conventional implementation maintains parity with less work, use that result to narrow the language.

## Comparative study design

These are proposed treatments. The current implementation covers only the controls and probes described in [Benchmarks](BENCHMARKS.md).

| Arm | Same acting model, different environment |
| --- | --- |
| A | Conventional prompt, context and ordinary tools |
| B | Hybrid lexical and semantic retrieval, reranking, tuned on disjoint data |
| C | Maintained structured memory such as Graphiti, Hindsight or StateMem, with all ingestion calls charged |
| D | Conventional programming environment with SQL, typed functions, manual dependency checks and durable state |
| E | Sevra runtime through direct structured operations |
| F | Same runtime with generated checked requests and diagnostic feedback |

Use GPT-6.3 Astra for the first matched acting-model comparison when access permits. Record the exact model, client version, reasoning setting, tool definitions, context and output limits, cache policy, simulator revision, timeouts, retry budget and grader. Keep those fixed wherever possible. Publish unavoidable asymmetries, such as the different response schemas. Cap both inference and total time. Randomize repeats in paired blocks and keep independent trial histories. Different acting models are a separate study.

Run a **controlled representation** track with equivalent extracted observations and a **raw evidence** track where each system pays to build and maintain its state. The second must include indexing, extraction, updates and correction. No arm receives a hidden label, richer calendar, manual cleanup, additional verifier or grader hints. Keep the official simulator and judge where the benchmark requires them. Blind any separate judge to the treatment and meter it independently.

### What to remove, one factor at a time

- Compare text, typed rows and relationships with the same evidence. Then remove supersession or provenance independently.
- Compare handwritten dependencies, captured reads and a full recomputation oracle. Vary update frequency, graph density, churn in conditional paths and the share of the graph affected.
- Disable invalidation and revalidation separately in an isolated grading harness. Count stale proposals, blocked errors and unnecessary blocks. Never turn off checks for a real effect.
- Compare preview access with no preview. Hold the available arithmetic tools and time budget constant.
- Compare direct tools with generated programs. Within the language arm compare structured and plain diagnostics and measure the checks that could also happen dynamically. Preserve complete logs of failed attempts.

### Reporting

Choose a primary outcome per experiment before inspecting held-out data. For action tasks report completion, consequential errors, correct abstention, stale execution, missing dependencies, unnecessary blocks and recovery. Count both the first proposal and the final state. Measure first-valid and first-correct separately, error code distribution, attempts to repair, correctness after successful compilation, tokens per valid request and per success.

For each arm report failures and timeouts, paired differences and uncertainty intervals resampling whole scenarios. Keep the three probes of each fused scenario together. Report all-runs-success reliability across repeated attempts when applicable. Show tokens by category, inference and tool counts, index and retrieval costs, elapsed time and p50/p95/p99 latencies. Divide **all** costs, including failures, by successes. With no successes the ratio is undefined. Keep subscription consumption, additional cash, API-equivalent estimates and infrastructure costs separate.

## Public benchmarks in priority order

1. **StateMemBench.** Run the released current-state and superseded-answer evaluation after calibration. Keep Set A and grouped Set B separate. Compare against StateMem, its wrapper, full context and equal-budget retrieval.
2. **LongMemEval.** Separate cleaned S, M and oracle. Measure answer quality, abstention, sessions read and tokens. Use the original evaluation protocol for comparable scores.
3. **Banking knowledge.** Pin the domain, user simulator, tools, document index and corrected grader. Separate retrieval improvements from safer policy application. Keep all effects simulated.

Start with the [reserved calibration units and exploratory manifest](results/pilot-selection-42.json). Keep tuning off the evaluation sample. Expand only once controls, cost and grading stability are understood. A simulated 90-day organization is a later generalization test. It should include interacting commitments, missing data, handoffs and changes with both positive and negative action labels.

## Engineering priorities

- Profile history growth, sustained contention, process memory, nested joins and update bursts. Check incremental results against an independent semantic reference, add crash injection and test migration before freezing the journal format.
- Design for accountable evidence ingestion and explicit unknown dependencies across model calls. Store a bounded manifest of which observations were exposed, inferred claims, model identity, review and validity. Keep model calls outside deterministic replay.
- Before any real connector, specify identity, policy enforcement, least privilege, redaction, safe retention, conflict recovery, idempotency and reconciliation with the external service. Keep the current preview simulated.
- Measure adoption through an independently implemented workflow and subsequent policy edits. The research targets are half as many consequential errors, 30% lower inference cost per success and twice the developer throughput at comparable completion. These are hypotheses. No current result establishes them.
