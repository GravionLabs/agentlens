//! The version the build reports (`agentlens_core::VERSION`), shared by `build.rs` and its tests.
//!
//! The version in `Cargo.toml` is a placeholder ending in `-dev`; the release workflow replaces it with
//! the released version. A build with the placeholder appends the commit it was built from.

use std::path::Path;
use std::process::Command;

/// The version to report for a package of `package_version` whose workspace lies in `workspace`.
pub fn version(package_version: &str, workspace: &Path) -> String {
    if !package_version.ends_with("-dev") {
        return package_version.to_owned();
    }
    match commit(workspace) {
        Some(commit) => format!("{package_version}+{commit}"),
        None => package_version.to_owned(),
    }
}

/// Abbreviated commit of the checkout in `workspace`. `None` without git, without a commit, or when the
/// workspace is not the top of a repository (unpacked sources inside somebody else's repository).
fn commit(workspace: &Path) -> Option<String> {
    let top = git(workspace, &["rev-parse", "--show-toplevel"])?;
    if Path::new(&top).canonicalize().ok()? != workspace.canonicalize().ok()? {
        return None;
    }
    git(workspace, &["rev-parse", "--short=12", "--verify", "HEAD"])
}

/// The first line `git` prints in `dir`, if it succeeds.
pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        // Set in git hooks; they would point at another repository than `dir`.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    text.lines().next().map(str::to_owned)
}
