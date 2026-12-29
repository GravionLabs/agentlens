//! The integration tests of `agentlens-core`, in one binary (every file directly under `tests/`
//! would be a binary of its own that links the whole crate).

mod adapter_properties;
mod agent_docs;
mod agent_runs;
mod budget;
mod claude_code;
mod copilot_cli;
mod generated_home;
mod inventory;
mod live;
mod opencode;
mod otel;
mod output_contract;
mod period;
mod period_rule;
mod poimen;
mod role_filter;
mod skills_report;
mod status;
mod support;
mod support_smoke;
mod version;
mod vscode_copilot;
