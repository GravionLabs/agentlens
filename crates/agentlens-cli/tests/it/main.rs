//! The integration tests of `agentlens-cli`, in one binary (every file directly under `tests/`
//! would be a binary of its own that links the whole crate).

mod budget;
mod cli;
mod docs;
mod process;
mod report;
mod status;
mod zone;

#[path = "../../../agentlens-core/build_version.rs"]
mod build_version;
