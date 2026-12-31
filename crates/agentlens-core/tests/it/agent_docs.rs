//! The size of the files that coding agents read: the `AGENTS.md` of the root and the `AGENTS.md`
//! of a folder. There are no reference files: `docs/agents-md-refs/` must not exist.

use std::path::Path;

const ROOT_BUDGET: usize = 8000;
const NESTED_BUDGET: usize = 2000;
const REFS_DIR: &str = "docs/agents-md-refs";

/// What is wrong below `root`, one message per problem.
fn problems(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    if root.join(REFS_DIR).exists() {
        found.push(format!(
            "{REFS_DIR}: reference files are not kept; delete the folder, a rule that must stay \
             goes into the AGENTS.md of the folder it holds for"
        ));
    }
    visit(root, root, &mut found);
    found.sort();
    found
}

/// Checks the `AGENTS.md` of `dir`, then those of its folders. Hidden folders (also `.agents` and
/// `.worktrees`), build output and the fixtures of tests are left out.
fn visit(root: &Path, dir: &Path, found: &mut Vec<String>) {
    if let Ok(text) = std::fs::read_to_string(dir.join("AGENTS.md")) {
        let file = dir.join("AGENTS.md");
        let file = file.strip_prefix(root).unwrap().to_string_lossy();
        let budget = if dir == root {
            ROOT_BUDGET
        } else {
            NESTED_BUDGET
        };
        found.extend(over_budget(&file.replace('\\', "/"), &text, budget));
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        let skip = name.starts_with('.')
            || ["node_modules", "target", "dist", "fixtures"].contains(&&*name);
        if entry.file_type().unwrap().is_dir() && !skip {
            visit(root, &entry.path(), found);
        }
    }
}

/// Characters, not bytes or lines; a checkout with CRLF line ends counts like one without.
fn over_budget(file: &str, text: &str, budget: usize) -> Option<String> {
    let characters = text.replace("\r\n", "\n").chars().count();
    (characters > budget).then(|| {
        format!(
            "{file}: {characters} characters, more than {budget}; drop what a check reports or \
             the code shows"
        )
    })
}

#[test]
fn every_agents_md_is_small_and_there_are_no_reference_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(root.join("AGENTS.md").is_file(), "no AGENTS.md at the root");
    let found = problems(&root);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_file_over_the_budget_fails_with_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // At the limit, counted in characters (`é` has two bytes) and without the `\r` of CRLF.
    write(
        root,
        "AGENTS.md",
        &format!("{}\r\n", "é".repeat(ROOT_BUDGET - 1)),
    );
    write(
        root,
        "sub/AGENTS.md",
        &format!("{}\r\n", "é".repeat(NESTED_BUDGET - 1)),
    );
    write(root, ".hidden/AGENTS.md", &"a".repeat(NESTED_BUDGET + 1));
    write(
        root,
        "tests/fixtures/AGENTS.md",
        &"a".repeat(NESTED_BUDGET + 1),
    );
    assert_eq!(problems(root), Vec::<String>::new());

    write(root, "AGENTS.md", &"a".repeat(ROOT_BUDGET + 1));
    write(root, "sub/AGENTS.md", &"a".repeat(NESTED_BUDGET + 1));
    let found = problems(root);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("AGENTS.md: 8001 characters, more than 8000"));
    assert!(found[1].starts_with("sub/AGENTS.md: 2001 characters, more than 2000"));
    assert!(
        found[1].contains("drop what a check reports"),
        "{}",
        found[1]
    );
}

#[test]
fn the_folder_of_reference_files_fails_with_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "AGENTS.md", "rules");
    write(root, "docs/agents-md-refs/x.md", "x");

    let found = problems(root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("docs/agents-md-refs: reference files are not kept"));
    assert!(found[0].contains("delete the folder"), "{}", found[0]);
}
