# Research log

December 20, 2026 · [What ran locally](BENCHMARKS.md) · [Design choices](DECISIONS.md) · [Experiments to run next](ROADMAP.md)

**Working hypothesis.** An agent can make better decisions when it can inspect the assumptions behind its work and test alternatives before acting. Three mechanisms could produce an apparent gain. The agent might propose a better plan, the runtime might do more of the calculation, or a guard might prevent a bad plan from taking effect. We need a separate measurement of each.

The smallest useful comparison is an approved draft, an update, an unrelated draft and a retry. Feed identical events to a conventional SQL policy and to the runtime. The [first results](BENCHMARKS.md#action-validity) show a tie when both remember the versions that mattered. That makes SQL with a small typed application layer the strongest inexpensive alternative for a stable workflow.

## Reading and checking Uni-MapX

[Sun et al., Uni-MapX v3](https://arxiv.org/html/2612.22483v3) describe a robot that builds a metric representation from moving wrist cameras. Its controller records surface measurements with recency and precision, removes contradicted points and limits queries to trusted measurements by default. Unseen space lacks measurements. A coarse inferred bound stays separate. The planner can ask for measurements, inspect views and preview moves. Motion primitives use the same representation for checks. The model still receives demonstration information and substantial task-independent engineering support.

The useful analogy is **one shared representation for prediction and execution**. For the assistant, a forecasted arrival is enough to explore dates. A confirmed arrival is needed to build the draft. The evaluator that predicts the schedule reads the same relationships and availability as the live plan. A corporate policy has no universal distance function, sensor error model or conservation law. A source can lie, a contract can be ambiguous and an undeclared dependency can be decisive. Treat these as modeling and measurement problems.

### Independent arithmetic check

I read v3 including the evaluation appendices and recalculated the scores from the authors' [released rows](https://github.com/zhaolin-Sun-AI/Uni-MapX/blob/ad7551c2030f05ca5ae5a8827f85a12f4ba6cfbc/evaluation/scored.csv). [The script](scripts/check-research.py) verifies a fixed digest, unique task/layout keys, 230 rows per planner and five scores per task. It averages layout scores within tasks, tasks within strata and the two generalization strata together, then weights generalization, precision, long horizon and memory equally. Binary success is a separate column.

| Local simulation panel | Clean generalization | Randomized | Precision | Long horizon | Memory | Macro / 100 | Binary successes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| GPT-6.3 Astra, High | 100.00 | 98.67 | 95.00 | 100.00 | 100.00 | 98.5833 | 227/230 |
| Gemini 4 Neon, High | 84.33 | 82.83 | 97.50 | 88.375 | 100.00 | 92.3646 | 198/230 |

The [recount](results/research-audit.json) matches the headline rounding. Among 229 shared task/layout pairs, Astra scored higher on 30, tied on 197 and lower on two. Neon had a higher precision stratum. The panels differ by one layout because some simulated layouts were skipped. The paper reports four Astra reruns after a perception-service outage.

The study uses one prescribed seed, the first five valid layouts for 46 tasks, fresh maps per episode and local simulation. Open tasks are excluded. The mixed leaderboard comparison includes 18 of 24 entries flagged for rule differences. The paper leaves isolating the map, motion primitives and demonstrations to later work. A recount checks aggregation, leaving the simulator, raw perception, rerun selection, physical transfer and causal contribution of each component unverified. It gives no effect size for abstract work. [Evaluation and appendices](https://arxiv.org/html/2612.22483v3)

## Evidence that changes the design

| Source | Observation and limitation | Consequence for Sevra |
| --- | --- | --- |
| [Fan, Liu et al., StateMemBench](https://arxiv.org/abs/2608.19652) and [StateMem](https://github.com/emmatliu/statemem) | Synthetic histories make revisions and dependent state scorable. A closed answer pool distinguishes obsolete answers from other misses. Matched-length controls help separate an organized state from simply supplying more context. Explicit generated dependencies and grading choices limit transfer. | Keep state updates separate from recall. Compare with the authors' state wrapper, an equal-token control and a full-context reader. Measure extraction errors separately. |
| [Chen et al., Fresh Memory, Stale Plans](https://arxiv.org/abs/2609.03340) | With the validator fixed, carrying inherited input versions changes detection from 0/30 to 30/30 in a controlled handoff experiment. PlanFence checks the recorded dependency frontier with owners. Applications supply links and scope. | Capture actual interpreter reads automatically and check again at commit. Test what happens when a required semantic input was never read. Our local single-writer protocol gives no distributed freshness guarantee. |
| [Agent-Native by Design](https://arxiv.org/abs/2611.21298) | Jac integrates model operations and graph structure. The paper measures code and builder effort across five applications. Expert implementations and builder choices affect those numbers. | Compare rule changes, developer time and defects. Measure the cost of learning syntax, including time spent fixing compiler errors. |
| [DataFlow-Harness](https://arxiv.org/abs/2607.16617) | Typed operations incrementally construct editable platform graphs. The evaluation covers 12 platform-specific tasks and one model family. Observed savings alone cannot establish equal task quality. | Provide a direct structured alternative to source. Charge every repair and failed attempt. Measure semantic correctness after validation. |
| [Concord, When Agent Context Goes Stale](https://arxiv.org/abs/2610.05281) | It links observations to changing file sources and refreshes or annotates stale context. Its 40 constructed HotpotQA-derived races give the evaluator control of a restoration. | Refresh the underlying evidence, then test whether prior decisions still hold. A refreshed source alone cannot repair a frozen email. |
| [Wang et al., CodeAct](https://arxiv.org/abs/2402.01030) | Executable Python lets models compose actions and inspect failures. The reported gains vary with model and task. | Include Python with typed helpers, SQL and validation. Compare the usability and permission surface of a restricted language with those of an isolated general-purpose environment. |
| [Wu et al., LongMemEval](https://arxiv.org/abs/2410.10813) and [evaluation instructions](https://github.com/xiaowu0162/LongMemEval) | The 500 questions cover extraction, updates, time, multi-session reasoning and abstention. Oracle, S and M offer different retrieval burdens. The original answer protocol uses an LLM judge. | Split retrieval coverage from answer accuracy. Keep the cleaned data version, judge, prompt and token budget explicit. Reserve independent results for changes to the grading protocol. |

These are readings of published experiments. The [fixture verification, retrieval pilot and banking inventory](BENCHMARKS.md#public-pilots) are the external-data checks actually run for Sevra.

## Closest alternatives

This is a source and documentation review. The systems below did not participate in a live head-to-head run. A production comparison should pin versions and verify the supported behavior of each integration.

| System | What to reuse or compare |
| --- | --- |
| [Agentlang](https://docs.fractl.io/) | Persistent entities, relationships, events, reactive workflows and agents already share a declarative application model. Implement the same cancellation and approval change there before claiming novelty in syntax. |
| [Jac](https://jaclang.org/) | Graph traversal, persistence and model operations in a Python-compatible environment are a strong alternative for full applications. Sevra concentrates on the narrower checked request boundary. |
| [LemmaLog](https://github.com/JordyZomer/lemmalog) | A Rust engine with stratified Datalog, incremental derivation, provenance, retractions and MCP. Benchmark its recursive and relational workloads before building a second inference engine. Test frozen artifacts separately from maintained views. |
| [Palantir Ontology](https://www.palantir.com/docs/foundry/ontology/overview), [actions](https://www.palantir.com/docs/foundry/action-types/permissions) and [scenarios](https://www.palantir.com/docs/foundry/ontology/overview-ontology-scenario) | Closest operational comparison for linked business objects, permissions, decisions and what-if work. Sevra lacks the enterprise governance, integration and scenario lifecycle needed to replace an existing deployment. Test whether applications benefit from an embedded local component. |
| [Graphiti by Zep](https://github.com/getzep/graphiti) | Episodes, entity resolution, temporal facts, invalidation and hybrid retrieval address messy incoming evidence. Evaluate it as a memory baseline and as a candidate upstream extractor. Keep its model calls, index updates and retrieval cost in the totals. |
| [Hindsight](https://github.com/hindsightai/hindsight) | Its current model distinguishes world facts, experiences, evidence-backed observations and mental models. Retain, recall and reflect are separate operations. A synthesized belief should enter Sevra as a claim with provenance. It cannot grant approval. |
| [AgentC](https://github.com/jasonnyberg/agentc) | Persistent graph memory, the Edict language, checkpoint rollback and sandboxed native compilation make an interesting comparison for speculative execution. The initial Sevra evaluator deliberately omits native extensions. |
| [Salesforce Agent Script](https://github.com/salesforce/agentscript) | Deterministic conditions and state changes around reasoning offer a practical control for policy-heavy flows. Compare the consequences of rule edits and stale review, holding model prompts fixed. |

### Adjacent infrastructure

- [LangGraph persistence](https://docs.langchain.com/oss/python/langgraph/persistence), [Temporal workflow execution](https://docs.temporal.io/workflow-execution), [Restate durable steps](https://docs.restate.dev/develop/python/durable-steps) and [DBOS](https://docs.dbos.dev/architecture) address continuity and recovery. A resumed workflow can still depend on an obsolete input. Embed a version check at the action boundary in each baseline. Leave durable remote orchestration to an established system.
- [Mem0](https://docs.mem0.ai/core-concepts/memory-operations/add) and [Letta](https://docs.letta.com/v1-sdk/concepts/stateful-agents) provide memory controls. [DSPy](https://dspy.ai/) makes prompt and program optimization an explicit treatment. Tune baselines under the same budget as the candidate. [Neo4j](https://neo4j.com/docs/getting-started/appendix/graphdb-concepts/) is a natural storage comparator for traversal-heavy entity graphs.
- [Salsa](https://salsa-rs.github.io/salsa/overview.html) motivates tracking actual reads. [Differential Dataflow](https://github.com/TimelyDataflow/differential-dataflow) and [Materialize](https://materialize.com/docs/fundamentals/concepts/views/) maintain results as inputs change. [Soufflé](https://souffle-lang.github.io/) and [Datafrog](https://github.com/rust-lang/datafrog) address rule evaluation and fixed points. Sevra currently has a finite acyclic graph, eager recomputation and version-sensitive review. Avoiding recomputation on equal values must still preserve changed provenance.
- [SQLite isolation](https://www.sqlite.org/isolation.html) and [rusqlite](https://github.com/rusqlite/rusqlite) supply an embedded transaction boundary. [redb](https://github.com/cberner/redb) is a pure-Rust alternative if packaging dominates. [RocksDB transactions](https://github.com/meta/rocksdb/wiki/Transactions) merit a write-heavy storage comparison. [PostgreSQL MVCC](https://www.postgresql.org/docs/current/mvcc-intro.html) is the natural starting point for a multi-client service. None of these choices alone identifies which business dependencies mattered to a specific decision.

### Earlier ideas

[Doyle's truth maintenance system](https://dspace.mit.edu/entities/publication/14dfeadf-3859-460b-8723-7d966fd58ff6) treats justifications as explicit objects. Our first-cause invalidation paths and disputed inputs are a much narrower mechanism. Multiple independent supports and belief revision remain open problems. [Belief, desire and intention architectures](https://cdn.aaai.org/ICMAS/1995/ICMAS95-042.pdf) distinguish a belief from a commitment. [PDDL](https://planning.wiki/_citedpapers/pddl1998.pdf) describes action preconditions and effects. Sevra keeps proposals separate from authorization and evaluates proposed edits. It does not synthesize a plan by searching a state space.

[Object capabilities](https://static.usenix.org/events/hotsec07/tech/full_papers/miller/miller_html/), [typestate](https://doi.org/10.1109/TSE.1986.6312929), [Koka effect types](https://arxiv.org/abs/1406.2061) and [liquid types](https://patrickrondon.com/research/papers/liquid-types-pldi08.pdf) suggest different ways to make illegal operations harder to express. The preview checks a small closed set of effects and keeps grants in the host. The checker requires the shape of an approval request. Its validity at execution still depends on time, identity and current evidence. There is no general proof system.

## A falsifiable claim

Automatic read capture should reduce defects when a workflow gains a dependency. Change the assistant so delivery also depends on the recipient's role, delegation and a distribution list. Give both implementations the same updated specification. Record maintenance time and errors under undisclosed edits to roles, list membership and irrelevant data. If the SQL version stays as simple and reliable, prefer it for that workflow. If direct requests match source on quality and cost, keep the Rust runtime useful without requiring agents to generate a language.
