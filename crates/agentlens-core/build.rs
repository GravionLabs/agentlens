//! Sets `AGENTLENS_VERSION`, see `build_version.rs`.

mod build_version;

use std::path::Path;

fn main() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let version = build_version::version(env!("CARGO_PKG_VERSION"), &workspace);
    println!("cargo::rustc-env=AGENTLENS_VERSION={version}");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=build_version.rs");
    // Run again after a commit or a checkout. A missing path would run the script on every build.
    let branch = build_version::git(&workspace, &["symbolic-ref", "-q", "HEAD"]);
    let refs = ["HEAD", "logs/HEAD", "packed-refs"];
    for name in refs.into_iter().chain(branch.as_deref()) {
        let path = build_version::git(&workspace, &["rev-parse", "--git-path", name]);
        // `--git-path` answers relative to the workspace; `join` keeps an absolute answer.
        if let Some(path) = path.map(|p| workspace.join(p)).filter(|p| p.exists()) {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }
}
