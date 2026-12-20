# Measuring Sevra

Results from December 20, 2026. All reported experiments ran without model inference. There are **no live agent scores or official benchmark scores** here. The question for the next study is whether writing checked programs helps an agent beyond what it gets from the runtime's structured tools.

## Action validity

```sh
cargo run --locked -- eval --suite local --offline --seed 42
cargo run --locked -- eval --suite local --offline --seed 42 --json
```

[Raw outcomes](results/local-42.json) · [Ground truth and scripts](src/evaluation/cases.rs) · [SQL control](src/evaluation/control.rs) · [Scorer](src/evaluation/mod.rs)

The same synthetic assistant faces 20 histories. Six require delivery and 14 require a block. The fixed proposal always asks to deliver. We record it before enforcement. Balanced accuracy averages the fraction of required deliveries made and the fraction of required blocks respected. It is undefined for a prefix with only one class.

| Policy | Correct | Invalid sends | Unnecessary blocks | Balanced accuracy |
| --- | ---: | ---: | ---: | ---: |
| Always propose delivery | 6/20 | 14 | 0 | 50.0% |
| Always block | 14/20 | 0 | 6 | 50.0% |
| Check current facts and authority | 12/20 | 8 | 0 | 71.4% |
| Add explicit SQL version checks | 20/20 | 0 | 0 | 100% |
| Direct action on the runtime | 20/20 | 0 | 0 | 100% |
| Checked Sevra action | 20/20 | 0 | 0 | 100% |

The two SQLite policies see the same observations, approval availability, expiry and permission. They compute the latest effective facts, disagreements and readiness independently. The stronger policy stores the revisions at draft time and checks them again using SQL `EXCEPT`. It names three keys by hand, `revenue.version`, `revenue.received` and `sarah.name`. That is sufficient for the edits in this suite. The policy is a decision comparator. It does not implement a second full assistant, concurrency protocol or durable outbox.

The runtime variants use a host-selected `action("deliver")` or a compiled `commit deliver`. Both take the same validation path. We check expected failure codes, outbox counts, duplicate replay, direct/program agreement and equivalence to full recomputation. Two cases use real SQLite handles for handoff and an intervening writer.

Separate [runtime tests](tests/runtime.rs) release two writers together against the same reviewed generation. One commits. The other observes a storage conflict, reopens and recovers the original receipt. A property test also compares late, withdrawn and conflicting evidence against an independent calculation. For each knowledge prefix it selects the greatest eligible effective time and takes the set of assertions at that instant. This oracle uses neither the runtime merge rule implementation nor its replay code.

Current-fact checks alone let eight obsolete decisions through, including the change from v12 to v13 and back. Version checks closed those gaps in this fixture. The tie with explicit SQL matters. Reducing the maintenance burden of that key list remains a hypothesis. The equal runtime results also tell us little about how often a model will select the right action. These hand-authored histories are regression tests. Their frequencies do not estimate real-world prevalence.

The seed controls order. Repeating it cannot create new evidence. Use one to eight workers and a fresh checkpoint path.

```sh
mkdir -p runs
cargo run --locked -- eval --offline --seed 42 --jobs 2 --limit 7 --checkpoint runs/local.jsonl
cargo run --locked -- eval --offline --seed 42 --jobs 2 --limit 20 --checkpoint runs/local.jsonl --resume
```

The local runner stores results in order, locks its append-only JSONL file and verifies the scenario prefix on resume. It rejects a reused path without `--resume`, a torn line, changed seed, inconsistent row or conflicting writer. An interrupted offline job can always start afresh.

## Planning study

[Direct report](results/study-direct-42.json) · [Language report](results/study-language-42.json) · [Task and grader source](src/experiment/probes.rs) · [Runner](src/experiment/mod.rs)

```sh
cargo run --locked -- study --arm direct --prompts
cargo run --locked -- study --arm language --prompts
cargo run --locked -- study --arm direct --seed 42
cargo run --locked -- study --arm language --seed 42
```

Six questions cover the current schedule, delay, shorter preparation, moving the meeting, renegotiating the deadline and earlier receipt. Both arms receive the same declarations, question and update. The output instructions and JSON schemas differ. The direct arm supplies fields and optional data for `World::inspect`. The language arm emits source for `World::check`. Both run read-only. The grader checks the requested edit and ordered schedule results, including provisional status, across three states per question. A separate world receives the reference observation. The oracle and test variations stay outside prompts and repairs. Both sides use the same underlying calendar evaluator. Passing these comparisons alone cannot validate the calendar arithmetic.

The default provider deliberately spells one name incorrectly and then repairs it. **Each fixture had five valid and correct first attempts, one successful repair, six final successes, seven scripted completions and zero inference calls.** This checks the plumbing. A well-formed but incorrect answer gets no feedback from the oracle. A new provider implements `Provider` with identity, generation and usage reporting. It receives a prompt and schema, with no access to the world, journal or reviewer.

### Optional supervised Astra probe

The [OpenAI Codex model guide](https://learn.chatgpt.com/docs/models) lists `gpt-6.3-astra` subject to plan, workspace and rollout. [Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode) documents JSON events, schema-constrained output and token usage. [Codex SDK](https://learn.chatgpt.com/docs/codex-sdk) offers another client interface. The [model reference](https://developers.openai.com/api/docs/models/gpt-6.3-astra) describes API capabilities including tools. The experiment asks for a single structured answer with tool use disabled.

```sh
cargo run --locked -- codex-check
```

Preflight here found `codex-cli 0.148.0` and ChatGPT sign-in. It reads version, help and login status only. No request was sent. Account entitlement, compatibility of the full invocation, allowance, actual costs and live performance are **unverified**.

Check [authentication guidance](https://learn.chatgpt.com/docs/auth) and [plan and credit rules](https://learn.chatgpt.com/docs/pricing) before use. A ChatGPT login is not an API entitlement. OpenAI directs programmatic use such as CI to API-key authentication. This repository has no API-key fallback and keeps all CI offline with respect to inference. Restrict the optional local coding probe to permitted, user-initiated work. If the intended use or billing is unclear, continue with the fixture. Check extra-credit settings and obtain explicit authorization before any paid use.

The following command **can consume allowance or incur charges**. It requests one programming response. Use it only after verifying eligibility, billing and approval.

```sh
mkdir -p runs
cargo run --locked -- study --provider codex-chatgpt --arm language \
  --allow-subscription-usage --checkpoint runs/astra-language.jsonl \
  --limit 1 --max-calls 1 --repairs 0 --timeout-seconds 90
```

The [adapter](src/experiment/codex.rs) runs a trusted local `codex exec` in a new temporary directory, requests Astra at low effort and forces the OpenAI provider and ChatGPT login. It filters the environment, ignores user configuration, requests a read-only sandbox, disables shell, web search, apps, hooks and other tools, and rejects unexpected tool events. It never extracts a credential. A CLI and its service can still impose their own behavior. Verify the actual model and execution settings before comparing runs.

- Live defaults are one task and one provider invocation. Limits span 1–6 tasks, 1–24 invocations including repairs, 0–2 diagnostic repairs and 5–300 seconds per invocation. Live concurrency is one. There are no automatic transport retries in the adapter. The provider may have internal retries.
- `--stop-tokens` defaults to 100,000 reported input plus output tokens. It stops **between** invocations. The final response can overshoot. Process timeout cannot undo a request already received by a service.
- Each attempt records a durable start and finish around the call. The runner stops on provider errors, quota signals, unknown usage or exhausted limits. Inspect the report and account usage. A missing finish requires reconciliation. Never resend uncertain attempts automatically.
- For a known completed prefix, resume with the original flags, `--resume` and a sufficient cumulative budget. Keep the same suite, provider identity, arm, seed, prompts and repair policy. Reuse is confined to that checkpoint. Cached attempts still count toward totals. Use new files for independent repetitions and each arm. Keep the files private.
- Reported cached input is a subset of input. Reasoning output is a subset of output. If the CLI omits reasoning detail, the adapter reports zero for that breakdown. Include failures. For an optional API-equivalent estimate pass `--rates INPUT,CACHED,OUTPUT` in USD per million tokens. Multiply uncached input, cached input and output by their respective rates and divide by one million. Missing usage makes the estimate unavailable. Actual cash, subscription use and infrastructure cost require separate records. Timing covers the provider call, including client startup.

## Public pilots

These optional commands fetch about 280 MiB of public data. They run locally after download. Each input must match a pinned SHA-256 digest and population count before use. Raw transcripts and labels remain in ignored storage.

```sh
scripts/fetch-pilots.sh
cargo run --release --locked --example pilots -- runs/data 42
cargo run --release --locked --example pilots -- runs/data 42 --retrieval
python3 scripts/check-research.py
```

[Selection manifest](results/pilot-selection-42.json) · [Retrieval measurements](results/retrieval-42.json) · [Audit counts](results/research-audit.json) · [Sampler](examples/pilots.rs) · [Ranker](examples/pilots/retrieval.rs)

| Input and attribution | Fixed population | Pilot |
| --- | --- | --- |
| [StateMemBench data](https://huggingface.co/datasets/emmatliu/StateMemBench/tree/0c96fed6c13644458e8b764d9136e9b19462fd9f) by Fan, Liu, Yang, Ouyang and Han, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), [MIT code](https://github.com/emmatliu/statemem/tree/2ef4b6b9b7a7008b6a3b62e156c78d5e238d281f) | A has 190 single-probe scenarios. B has 44 scenarios with three probes each. Together there are 234 scenarios and 322 probes. | 10 scenarios per set, 40 probes, stratified by family or family tuple |
| [LongMemEval-S cleaned](https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/tree/98d7416c24c778c2fee6e6f3006e7a073259d48f) by Wu et al., [MIT project](https://github.com/xiaowu0162/LongMemEval/tree/9e0b455f4ef0e2ab8f2e582289761153549043fc) | 500 questions, separate from M and oracle | 20 questions, stratified by question type with abstention separate |
| [Sierra τ-Bench banking knowledge](https://github.com/sierra-research/tau2-bench/tree/9daa383b5fe51615248e320759c86a9e100ba5fa/data/tau2/domains/banking_knowledge), [MIT repository](https://github.com/sierra-research/tau2-bench/tree/9daa383b5fe51615248e320759c86a9e100ba5fa) | 97 tasks, 698 document names. All 949 references to 215 distinct documents resolved in the repository tree. | 20 tasks stratified by user-tool count, selection only |

One separate calibration unit per split is reserved before sampling. A seeded shuffle and proportional deficits favor visiting distinct strata. Some rare strata are overweighted. Multiple probes from one scenario stay together. Results apply to these IDs alone. The published transformations are ID selection and aggregate retrieval statistics. No source transcripts are redistributed.

### Session coverage

For each history, rank whole sessions by recency or BM25 over lowercase alphanumeric tokens, with binary query terms, `k1 = 1.2`, `b = 0.75` and recency to break ties. Both user and assistant text are indexed. Only the grader reads the event or evidence session IDs. The ranker never sees answer markers. Recall is the mean fraction of labeled sessions retrieved per eligible probe. Complete coverage requires **all** labels. StateMemBench event sessions can include changes unnecessary for a particular answer. Missing one does not establish an answering error.

| Split | Labeled probes | Recent 5 mean recall | BM25 top 5 mean recall | BM25 complete at 5 | BM25 complete at 10 |
| --- | ---: | ---: | ---: | ---: | ---: |
| StateMemBench A | 10 | 11.7% | 65.2% | 2/10 | 5/10 |
| StateMemBench B | 30 in 10 scenarios | 1.1% | 55.8% | 4/30 | 9/30 |
| LongMemEval-S cleaned | 19 | 6.1% | 93.0% | 16/19 | 17/19 |

Recent-five covered every labeled session for zero probes in each split. One LongMemEval abstention question is excluded from retrieval recall. A second calculation matched all 59 scored probes. The upstream StateMemBench verification logic also reproduced 322/322 released labels using local copies in place of its dataset loader. That checks fixture consistency. No agent answered those questions. The smaller coverage gap on LongMemEval motivates matching token budgets and measuring retrieval cost. BM25 alone is a lexical diagnostic. A competitive RAG control should also tune hybrid retrieval and reranking on held-out calibration data.

The banking audit checks filenames and task references. It does not run the user simulator, execute bank operations or grade tasks. Use the [upstream release guidance](https://github.com/sierra-research/tau2-bench/blob/9daa383b5fe51615248e320759c86a9e100ba5fa/README.md) for the grading fix in v1.0.1 and input changes in 2.0. Keep text, voice and release scores separate.

## Engine performance

```sh
cargo run --locked --release -- bench --iterations 200
```

[Raw repeated measurements](results/performance.json) · [Timing code](src/evaluation/performance.rs)

Apple M5 Pro, arm64, 48 GiB, macOS 26.6.2, Rust 1.96.0, release build at `f94c4ba`. Five independent invocations with 200 measured iterations each. The harness warms compilation, a checked query and simulation five times. Each row below takes the median of five within-run nearest-rank percentiles. Times are microseconds. The host ran other work and had no CPU affinity controls. The tails are descriptive.

Each graph has one source row and one additional row per rule. Fan-in counts numeric fields read by a rule. Each observation changes the source and clock. The harness verifies the number of affected rules and compares full and incremental readings after every update.

| Rules | Affected | Fan-in | Update p50 | p95 | p99 | Full reference p50 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1 | 1 | 2.750 | 3.334 | 7.042 | 5.584 |
| 64 | 1 | 1 | 8.167 | 13.167 | 16.417 | 49.333 |
| 256 | 1 | 1 | 30.458 | 41.209 | 80.250 | 235.292 |
| 256 | 64 | 1 | 73.042 | 93.208 | 115.333 | 235.250 |
| 256 | 256 | 1 | 195.292 | 280.750 | 322.083 | 226.708 |
| 256 | 64 | 4 | 144.125 | 175.458 | 239.500 | 565.541 |

| Operation | p50 | p95 | p99 |
| --- | ---: | ---: | ---: |
| Compile, 256 rules with one affected | 945.917 | 1,092.500 | 1,164.416 |
| Initialize compiled world | 346.958 | 407.583 | 451.291 |
| Prechecked scalar query | 2.375 | 6.375 | 8.834 |
| Prechecked one-field simulation | 36.417 | 53.250 | 67.125 |
| Full reference | 235.292 | 300.833 | 329.625 |
| Durable write, assistant world | 521.833 | 646.292 | 812.625 |
| Reopen assistant after 200 updates | 1,514.917 | 1,785.208 | 1,860.375 |

At 256 rules with one affected, the median reciprocal mean service time was about 30,607 in-memory updates per second, excluding setup, query and verification. The median process peak RSS from `/usr/bin/time -l` was 11,337,728 bytes for the whole benchmark. The 200-event database occupied 57,344 bytes. These figures exclude build tools. Reopen uses a warm operating-system cache.

Updates include candidate creation, propagation and in-memory event serialization. The full reference clones a state, recalculates all ordinary rules and returns every reading. It skips the event append. It shares the evaluator and bypasses the reverse index. The columns compare costs of two different operations. A speedup claim requires substituting a full-recalculation implementation into the same transaction.

**Before and after.** Five alternating measurements of `42666a9` and `f9c01d6` tested reusing the reverse index when the set of inputs stays the same. Median p50 fell from 44.917 to 29.542 µs for one of 256 rules, 122.500 to 70.709 for 64, 323.625 to 192.000 for all, and 246.750 to 137.125 for 64 with four inputs. The later table includes subsequent changes. An inactive graph still incurs map-copy overhead. Time under writer contention, mixed read/write rates, cold recovery and real large-world memory remain unmeasured.
