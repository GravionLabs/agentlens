//! The generator of the benchmark homes writes what it says, in the format the adapter reads.

use std::fs;
use std::path::Path;

use crate::support::TempHome;
use crate::support::generate::{HomeSpec, write_claude_home};
use agentlens_core::adapter::{Adapter, SessionFilter};
use agentlens_core::adapters::claude_code::ClaudeCodeAdapter;
use agentlens_core::model::EventKind;

fn size_of(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| {
            if p.is_dir() {
                size_of(&p)
            } else {
                fs::metadata(p).unwrap().len()
            }
        })
        .sum()
}

#[test]
fn the_generated_home_has_the_requested_size() {
    for subagents in [0, 2] {
        let home = TempHome::new();
        let spec = HomeSpec {
            sessions: 3,
            requests: 4,
            subagents,
        };
        let bytes = write_claude_home(home.path(), spec).unwrap();
        assert_eq!(bytes, size_of(home.path()));

        let env = home.env();
        let sessions: Vec<_> = ClaudeCodeAdapter
            .sessions(&env, &SessionFilter::default())
            .map(Result::unwrap)
            .collect();
        assert_eq!(sessions.len(), 3);
        for se in sessions {
            assert!(se.warnings.is_empty(), "{:?}", se.warnings);
            let count = |f: fn(&EventKind) -> bool| se.events.iter().filter(|e| f(&e.kind)).count();
            assert_eq!(
                count(|k| matches!(k, EventKind::Usage(_))),
                4 * (1 + subagents)
            );
            assert_eq!(
                count(|k| matches!(k, EventKind::AgentRun { .. })),
                subagents
            );
        }
    }
}
