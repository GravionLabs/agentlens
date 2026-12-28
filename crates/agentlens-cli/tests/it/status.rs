//! `agentlens status` on a temporary home with a git repository and a linked worktree: which session
//! it takes and what goes to which stream. The requests are of the moment of the run.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::process::agentlens;

struct Home {
    dir: TempDir,
}

impl Home {
    /// A repository `repo` with the linked worktree `repo/.worktrees/wt`, and the directory `plain`
    /// outside a repository. `priced-model` costs 1 USD per million input tokens.
    fn new() -> Home {
        let home = Home {
            dir: tempfile::tempdir().unwrap(),
        };
        let admin = home.path("repo/.git/worktrees/wt");
        fs::create_dir_all(&admin).unwrap();
        fs::create_dir_all(home.path("repo/src/deep")).unwrap();
        fs::create_dir_all(home.path("repo/.worktrees/wt/src")).unwrap();
        fs::create_dir_all(home.path("plain/sub")).unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        fs::write(
            home.path("repo/.worktrees/wt/.git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .unwrap();
        let config = home.path(".config/agentlens");
        fs::create_dir_all(&config).unwrap();
        fs::write(
            config.join("prices.json"),
            r#"{"priced-model": {"input": 1, "output": 1}}"#,
        )
        .unwrap();
        home
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    /// A session in the directory `cwd` with one request of `millions` million input tokens,
    /// `minutes` ago.
    fn session(&self, id: &str, cwd: &str, minutes: i64, millions: u64) {
        let projects = self.path(".claude/projects/-work-demo");
        fs::create_dir_all(&projects).unwrap();
        let at = Timestamp::now() - SignedDuration::from_mins(minutes);
        let line = json!({"sessionId": id, "cwd": self.path(cwd), "type": "assistant",
            "timestamp": at.to_string(), "requestId": id,
            "message": {"id": id, "role": "assistant", "model": "priced-model", "content": [],
                "usage": {"input_tokens": millions * 1_000_000, "output_tokens": 0}}});
        fs::write(projects.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
    }

    /// The exit status, standard output and standard error of `status` in the directory `cwd`.
    fn status(&self, cwd: &str, args: &[&str]) -> (i32, String, String) {
        let out = agentlens(self.dir.path())
            .current_dir(self.path(cwd))
            .arg("status")
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    /// The id of the session `status --format json` answers in `cwd`.
    fn id(&self, cwd: &str, args: &[&str]) -> Option<String> {
        let mut all = vec!["--format", "json"];
        all.extend(args);
        let (code, stdout, stderr) = self.status(cwd, &all);
        assert_eq!(code, 0, "{stderr}");
        let value: Value = serde_json::from_str(&stdout).unwrap();
        value["id"].as_str().map(str::to_owned)
    }
}

fn some(id: &str) -> Option<String> {
    Some(id.to_owned())
}

#[test]
fn prints_one_line_for_the_most_recent_session_of_the_directory() {
    let home = Home::new();
    home.session("older", "repo", 60, 3);
    home.session("newer", "repo", 5, 2);
    let (code, stdout, stderr) = home.status("repo", &[]);
    assert_eq!(code, 0, "{stderr}");
    // The model has no context window in the price table: no share.
    assert_eq!(stdout, "~$2.00 · 2.00 M tokens · context 2.00 M\n");
    assert_eq!(stderr, "");
}

#[test]
fn a_session_of_the_directory_or_above_it_up_to_the_root_of_the_working_tree_counts() {
    let home = Home::new();
    home.session("root", "repo", 30, 1);
    home.session("src", "repo/src", 20, 1);
    home.session("tree", "repo/.worktrees/wt", 10, 1);
    home.session("outside", "", 1, 1);
    home.session("plain", "plain", 1, 1);
    // Above, not below; the home above the repository does not count.
    assert_eq!(home.id("repo/src/deep", &[]), some("src"));
    assert_eq!(home.id("repo", &[]), some("root"));
    // A blank id is no id.
    assert_eq!(home.id("repo", &["--session", ""]), some("root"));
    // The linked worktree and the main repository do not see each other's sessions.
    assert_eq!(home.id("repo/.worktrees/wt/src", &[]), some("tree"));
    // Outside a repository only the directory itself counts.
    assert_eq!(home.id("plain", &[]), some("plain"));
    assert_eq!(home.id("plain/sub", &[]), None);
    // --project is used in place of the current directory.
    let src = home.path("repo/src");
    assert_eq!(
        home.id("plain", &["--project", src.to_str().unwrap()]),
        some("src")
    );
    assert_eq!(home.id("repo", &["--project", "src"]), some("src"));
}

#[cfg(unix)]
#[test]
fn a_directory_is_the_same_through_a_link() {
    let home = Home::new();
    std::os::unix::fs::symlink(home.path("repo"), home.path("link")).unwrap();
    home.session("linked", "link/src", 5, 1);
    assert_eq!(home.id("repo/src", &[]), some("linked"));
}

#[test]
fn without_a_session_nothing_is_printed_and_json_prints_null() {
    let home = Home::new();
    home.session("yesterday", "repo", 25 * 60, 1);
    let (code, stdout, stderr) = home.status("repo", &[]);
    assert_eq!((code, stdout.as_str()), (0, ""), "{stderr}");
    let (code, stdout, _) = home.status("repo", &["--format", "json"]);
    assert_eq!((code, stdout.as_str()), (0, "null\n"));
    assert_eq!(home.id("repo", &["--since", "3d"]), some("yesterday"));
}

#[test]
fn an_id_takes_that_session_whatever_its_directory_or_age() {
    let home = Home::new();
    home.session("old", "plain", 30 * 24 * 60, 4);
    let (code, stdout, stderr) = home.status("repo", &["--session", "old"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("~$4.00 · 4.00 M tokens"), "{stdout}");
    assert_eq!(home.id("repo", &["--session", "nope"]), None);
}

#[test]
fn an_id_of_several_sources_is_an_error_that_names_them() {
    let home = Home::new();
    home.session("cp-1", "repo", 5, 1);
    let copilot = home.path(".copilot/session-state/cp-1");
    fs::create_dir_all(&copilot).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../agentlens-core/tests/fixtures/copilot_cli/with_store.jsonl");
    fs::copy(fixture, copilot.join("events.jsonl")).unwrap();
    let (code, stdout, stderr) = home.status("repo", &["--session", "cp-1"]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert!(stderr.contains("claude-code, copilot-cli"), "{stderr}");
    assert_eq!(
        home.id("repo", &["--session", "cp-1", "--source", "claude-code"]),
        some("cp-1")
    );
}

#[test]
fn until_is_named_as_ignored_and_csv_points_to_json() {
    let home = Home::new();
    home.session("s", "repo", 5, 1);
    // Even a value the other commands reject.
    let (code, stdout, stderr) = home.status("repo", &["--until", "3000d"]);
    assert_eq!((code, stdout.lines().count()), (0, 1), "{stderr}");
    assert!(stderr.contains("--until is ignored"), "{stderr}");
    let (code, stdout, stderr) = home.status("repo", &["--format", "csv"]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert!(stderr.contains("--format json"), "{stderr}");
}

#[test]
fn warnings_about_reading_go_to_stderr() {
    let home = Home::new();
    home.session("s", "repo", 5, 1);
    let file = home.path(".claude/projects/-work-demo/s.jsonl");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}not json\n")).unwrap();
    let (code, stdout, stderr) = home.status("repo", &[]);
    assert_eq!((code, stdout.lines().count()), (0, 1), "{stderr}");
    assert!(stderr.contains("warnings while reading"), "{stderr}");
}
