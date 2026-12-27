//! The integration tests of `agentlens-mcp`, in one binary (every file directly under `tests/`
//! would be a binary of its own that links the whole crate).

mod privacy;
mod process;
mod server;

#[path = "../../../agentlens-core/build_version.rs"]
mod build_version;
