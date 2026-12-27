//! The placeholder version and what a build reports for it.

#[path = "../../build_version.rs"]
mod build_version;

use build_version::{git, version};
use std::path::Path;

const PLACEHOLDER: &str = "0.0.0-dev";

fn workspace_file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn cargo_npm_and_tauri_carry_the_same_placeholder() {
    let cargo = workspace_file("Cargo.toml");
    let cargo = cargo
        .lines()
        .find_map(|line| line.strip_prefix("version = "))
        .unwrap()
        .trim_matches('"');
    let keep = "keep the placeholder version 0.0.0-dev: the release workflow sets the released one";
    assert_eq!(cargo, PLACEHOLDER, "Cargo.toml: {keep}");
    for file in ["package.json", "src-tauri/tauri.conf.json"] {
        let json: serde_json::Value = serde_json::from_str(&workspace_file(file)).unwrap();
        assert_eq!(json["version"], PLACEHOLDER, "{file}: {keep}");
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let identity = [
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.hooksPath=no-hooks",
    ];
    let args: Vec<&str> = identity.iter().chain(args).copied().collect();
    assert!(git_succeeds(dir, &args), "git {args:?}");
}

fn git_succeeds(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn a_placeholder_build_names_its_commit_and_a_release_does_not() {
    let repo = tempfile::tempdir().unwrap();
    run_git(repo.path(), &["init", "-q"]);
    // No commit yet.
    assert_eq!(version(PLACEHOLDER, repo.path()), PLACEHOLDER);

    run_git(repo.path(), &["commit", "-q", "--allow-empty", "-m", "one"]);
    let commit = git(repo.path(), &["rev-parse", "--short=12", "HEAD"]).unwrap();
    assert_eq!(
        version(PLACEHOLDER, repo.path()),
        format!("0.0.0-dev+{commit}")
    );
    assert_eq!(version("1.2.3", repo.path()), "1.2.3");

    // Sources unpacked inside another repository: its commit says nothing about them.
    let nested = repo.path().join("unpacked");
    std::fs::create_dir(&nested).unwrap();
    assert_eq!(version(PLACEHOLDER, &nested), PLACEHOLDER);
}

#[test]
fn without_a_repository_the_placeholder_stands_alone() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(version(PLACEHOLDER, dir.path()), PLACEHOLDER);
    assert_eq!(
        version(PLACEHOLDER, &dir.path().join("missing")),
        PLACEHOLDER
    );
}
