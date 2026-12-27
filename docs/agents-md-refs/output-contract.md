# Stable output

What the analyses print (the JSON of the CLI, the results of the MCP tools, the commands of the application) is a contract. `crates/agentlens-core/tests/it/output_contract.rs` has a snapshot of every analysis.

A change of one is a decision:

- Review the snapshot diff.
- Say in the pull request whether it is compatible (a field was added) or breaking (renamed, removed, retyped).
- For a breaking change raise `report::SCHEMA_VERSION`, name it in the changelog and update `src/app/core/types.ts` and the samples (`UPDATE_SAMPLES=1 cargo test -p agentlens-app`).
