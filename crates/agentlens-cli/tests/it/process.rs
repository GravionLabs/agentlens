//! The one way a test starts the binary: on a temporary home, without the variables of the sources
//! AgentLens reads or of a tool the tests may be run from.

use std::path::Path;

/// Variables the binary reads, besides the home directory and the search path.
const TOOL_VARS: &[&str] = &[
    "CLAUDE_CONFIG_DIR",
    "COPILOT_HOME",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "APPDATA",
    "LOCALAPPDATA",
    "APPIMAGE",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "TZDIR",
];

pub fn agentlens(home: &Path) -> assert_cmd::Command {
    let mut cmd = assert_cmd::cargo::cargo_bin_cmd!("agentlens");
    for var in TOOL_VARS {
        cmd.env_remove(var);
    }
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if ["AGENTLENS_", "POIMEN_", "HERDR_"]
            .iter()
            .any(|prefix| text.starts_with(prefix))
        {
            cmd.env_remove(&name);
        }
    }
    // The zone of the machine must not change a result; a test of the zone sets its own.
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env("TZ", "UTC");
    cmd
}
