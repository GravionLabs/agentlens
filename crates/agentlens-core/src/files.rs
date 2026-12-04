//! The file a tool call reads or writes.
//!
//! Adapters pass the name and the input of a tool call; the full path and whether the call writes
//! it leave this module as an [`EventKind::FileTouched`]. The file content is never read. A tool
//! that is not listed (a shell command, a search) yields nothing.

use serde_json::Value;

use crate::model::{EventKind, Source};

/// The path a tool call of `source` names and whether the call writes it. `None` for every tool
/// that is not a plain file read or write, and for an empty path.
pub fn touched(source: Source, tool: &str, input: &Value) -> Option<(String, bool)> {
    let (key, write) = match (source, tool) {
        (Source::ClaudeCode, "Edit" | "Write" | "MultiEdit") => ("file_path", true),
        (Source::ClaudeCode, "NotebookEdit") => ("notebook_path", true),
        (Source::ClaudeCode, "Read") => ("file_path", false),
        (Source::OpenCode, "edit" | "write") => ("filePath", true),
        (Source::OpenCode, "read") => ("filePath", false),
        (Source::CopilotCli, "edit" | "create") => ("path", true),
        (Source::CopilotCli, "view") => ("path", false),
        _ => return None,
    };
    let path = input.get(key)?.as_str()?.trim();
    (!path.is_empty()).then(|| (path.to_owned(), write))
}

/// The event for a tool call, estimated (read from the call, not from the client's own list).
pub fn event(source: Source, tool: &str, input: &Value) -> Option<EventKind> {
    touched(source, tool, input).map(|(path, write)| EventKind::FileTouched {
        path,
        write,
        measured: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_client_names_its_reading_and_writing_tools() {
        let t = touched;
        assert_eq!(
            t(Source::ClaudeCode, "Edit", &json!({"file_path": "/p/a.rs"})),
            Some(("/p/a.rs".into(), true))
        );
        assert_eq!(
            t(Source::ClaudeCode, "Read", &json!({"file_path": "/p/a.rs"})),
            Some(("/p/a.rs".into(), false))
        );
        assert_eq!(
            t(
                Source::ClaudeCode,
                "NotebookEdit",
                &json!({"notebook_path": "/p/n.ipynb"})
            ),
            Some(("/p/n.ipynb".into(), true))
        );
        assert_eq!(
            t(Source::OpenCode, "write", &json!({"filePath": "/p/b.rs"})),
            Some(("/p/b.rs".into(), true))
        );
        assert_eq!(
            t(Source::CopilotCli, "view", &json!({"path": "/p/c.rs"})),
            Some(("/p/c.rs".into(), false))
        );
        assert_eq!(
            t(Source::CopilotCli, "create", &json!({"path": "/p/c.rs"})),
            Some(("/p/c.rs".into(), true))
        );
    }

    #[test]
    fn other_tools_empty_paths_and_other_clients_yield_nothing() {
        assert_eq!(
            touched(Source::ClaudeCode, "Bash", &json!({"command": "ls"})),
            None
        );
        assert_eq!(
            touched(Source::ClaudeCode, "Read", &json!({"file_path": " "})),
            None
        );
        assert_eq!(touched(Source::ClaudeCode, "Read", &json!({})), None);
        assert_eq!(
            touched(Source::ClaudeCode, "Read", &json!({"file_path": 3})),
            None
        );
        // The tool name of another client does not match.
        assert_eq!(
            touched(Source::OpenCode, "Edit", &json!({"file_path": "/a"})),
            None
        );
        assert_eq!(
            touched(Source::VsCodeCopilot, "edit", &json!({"path": "/a"})),
            None
        );
    }

    #[test]
    fn paths_are_kept_whole() {
        let long = format!("/p/{}", "x".repeat(200));
        let (path, _) = touched(Source::ClaudeCode, "Read", &json!({"file_path": long})).unwrap();
        assert_eq!(path.len(), long.len());
    }
}
