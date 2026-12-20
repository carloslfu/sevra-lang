# Security model

Sevra 0.1 is an experimental local interpreter. The only delivery effect is a simulated outbox. Use synthetic data while evaluating the preview. To report a vulnerability privately, contact [security@sevrahq.com](mailto:security@sevrahq.com) with the revision, platform, impact and a minimal synthetic reproduction. Please omit secrets and real records.

## Trust boundaries

- **Host.** Trust the process, executable, dependencies, database, selected module, CLI operator, time source, reviewer identification and grants. The Rust owner of a `World` can ingest evidence, change access and advance time. `Access::ReadOnly` limits requests from the program. It does not limit the host. Authenticate and authorize host operations separately.
- **Visibility.** Each world is a single visibility boundary. Even a read-only agent can discover entity names, facts, derived values, sources and relationships, including through explanations, failures and simulations. Give each client a world containing only data it may see. Filtering final text alone cannot prevent leaks. The preview has no row ACLs, tenant isolation or field redaction.
- **Agent.** Treat all source, text, tool results, instructions embedded in evidence and proposals as untrusted. Prefer checked requests or `World::inspect` against an existing trusted world. Pass observed data as values. Never concatenate untrusted data into program source, dispatch a host command from a proposal or interpret a reviewer name as a grant.
- **Execution.** There is no language operation for shell, files, network, FFI, dynamic evaluation or arbitrary code loading. Simulation only returns data and a proposed diff. Host code decides whether to build, approve, prepare and commit. Keep the model away from host handles. Check the current clock before review and commit.
- **MCP.** Launch locally for an authorized client, using a fixed module or detached snapshot. The server exposes only schema, checking and reads. It has no client authentication layer. Keep stdio private. Do not present the CLI itself as an arbitrary-command tool.

## Bounds in this preview

| Meter | Bound |
| --- | --- |
| Input | 128 KiB, 24,000 tokens, 80-byte identifiers, 16 KiB text values |
| Syntax and graph | Expression depth 32, 64 active definition checks, no recursive rules or nested predicate scans |
| Module | 64 schemas, 128 fields per schema, 2,048 initial rows, 4,096 total rows, 512 rules including drafts, 256 watches |
| Requests | 128 commands per block, 32 table columns, 256 returned rows per table, one simulation level |
| Evaluation | 250,000 weighted steps per budget, 2 MiB output accounting, 65,536 maintained input edges |
| History | 16,384 accepted events, 256 KiB per serialized event and 32 MiB total event payload |
| MCP | 256 KiB input frame and 128 KiB tool data |

Work includes additional charges for long values and calendar windows. Nested results can be charged at multiple levels. A limit can reject an operation before it reaches a listed maximum. Limits do not bound total process memory, time spent replaying a journal, repeated requests or the size of a host-created object before validation. Apply process isolation, timeouts, memory limits and caller quotas when handling untrusted workloads. These checks have [regression tests](tests/limits.rs). The interpreter has no independent security audit.

## What can still go wrong

A false observation can pass every check. A missing rule or an unrecorded read can leave an apparently current draft wrong. A clock the host forgot to advance can keep an approval alive. A semantically wrong query may be well typed. Check evidence provenance, review the actual text and generation, handle provisional or failed readings explicitly, and require all relevant dependencies in the model.

A SQLite journal is plaintext and application-append-only. Store it in a private directory, protect backups and never open an untrusted database as authority. New files use owner-only permissions on Unix. Recovery checks event order and replays transitions. It provides no tamper detection against an operator who controls storage. Retractions and supersession retain history. The journal records accepted mutations. Log denied requests separately with appropriate access and retention policies if required.

The optional [model adapter](src/experiment/codex.rs) is a separate host integration. It can send the bundled programming task and repair context to an external service after explicit activation. Use a trusted local CLI, authorized account and controlled environment. Model responses and checkpoint logs can contain sensitive material. Keep them private. Timeouts and usage thresholds do not guarantee a billing cap. See [study controls](BENCHMARKS.md#planning-study).
