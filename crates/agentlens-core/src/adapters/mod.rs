//! One adapter per session data source, and the reader of the resource samples of
//! poimen ([`poimen`]), which yields no sessions of its own and is not registered.

pub mod claude_code;
pub mod copilot_cli;
pub mod opencode;
pub mod otel;
pub mod poimen;
pub mod vscode_copilot;

use std::fs::File;
use std::io::{self, BufRead, BufReader};

use crate::adapter::Registry;

/// The warning for a line of a JSON-lines file that is not valid UTF-8.
const INVALID_UTF8: &str = "line with invalid UTF-8 skipped";

/// The complete lines of a JSON-lines file, without their newline, each with its number. A last
/// line without a newline is still being written and is left out. The bytes are not decoded, so
/// that one bad line does not end the file.
fn complete_lines(file: File) -> impl Iterator<Item = io::Result<(u64, Vec<u8>)>> {
    let mut reader = BufReader::new(file);
    let mut number = 0;
    std::iter::from_fn(move || {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line) {
            Ok(_) if line.pop() == Some(b'\n') => {
                number += 1;
                Some(Ok((number, line)))
            }
            Ok(_) => None,
            Err(e) => Some(Err(e)),
        }
    })
}

/// A registry with every adapter that exists.
pub fn default_registry() -> Registry {
    registry_with_otel(Vec::new())
}

/// All adapters plus, if files are given, the OpenTelemetry import. The import
/// is registered last, so a session that exists locally wins over its export.
pub fn registry_with_otel(otel_files: Vec<std::path::PathBuf>) -> Registry {
    let mut r = Registry::new();
    r.register(Box::new(claude_code::ClaudeCodeAdapter));
    r.register(Box::new(opencode::OpenCodeAdapter));
    r.register(Box::new(copilot_cli::CopilotCliAdapter));
    r.register(Box::new(vscode_copilot::VsCodeCopilotAdapter));
    if !otel_files.is_empty() {
        r.register(Box::new(otel::OtelAdapter::new(otel_files)));
    }
    r
}
