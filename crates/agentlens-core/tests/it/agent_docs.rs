//! The size of the files that coding agents read: every `AGENTS.md` and every reference file under
//! `docs/agents-md-refs/`, and that the `AGENTS.md` beside them names each reference file.

use std::path::Path;

const BUDGET: usize = 8000;
const REFS_DIR: &str = "docs/agents-md-refs";

/// What is wrong below `root`, one message per problem.
fn problems(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    visit(root, root, &mut found);
    found.sort();
    found
}

/// Checks the `AGENTS.md` and the reference files of `dir`, then those of its folders. Hidden
/// folders (also `.worktrees`) and build output are left out.
fn visit(root: &Path, dir: &Path, found: &mut Vec<String>) {
    let agents = std::fs::read_to_string(dir.join("AGENTS.md")).ok();
    let relative = |path: &Path| {
        let path = path.strip_prefix(root).unwrap().to_string_lossy();
        path.replace('\\', "/")
    };
    if let Some(text) = &agents {
        let file = relative(&dir.join("AGENTS.md"));
        let advice = format!(
            "move what only some tasks need to {REFS_DIR}/<topic>.md and name it there with \
             \"Before changing X, read ...\""
        );
        found.extend(over_budget(&file, text, &advice));
    }
    // Reference files belong to the root and to each folder with an `AGENTS.md`.
    if agents.is_some() || dir == root {
        for path in markdown_files(&dir.join(REFS_DIR)) {
            let file = relative(&path);
            let text = std::fs::read_to_string(&path).unwrap();
            let advice = "split it by topic or drop what the code or a skill already says";
            found.extend(over_budget(&file, &text, advice));
            // The name as the `AGENTS.md` of this folder or the one of the root writes it.
            let local = path.strip_prefix(dir).unwrap().to_string_lossy();
            let local = local.replace('\\', "/");
            if !agents.as_ref().is_some_and(|a| a.contains(&local)) {
                found.push(format!(
                    "{file}: AGENTS.md does not name this file; add \"Before changing X, read \
                     `{local}`\" to the AGENTS.md of that folder, or delete the file"
                ));
            }
        }
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        let skip = name.starts_with('.') || ["node_modules", "target", "dist"].contains(&&*name);
        if entry.file_type().unwrap().is_dir() && !skip {
            visit(root, &entry.path(), found);
        }
    }
}

fn markdown_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(markdown_files(&path));
        } else if path.extension().is_some_and(|e| e == "md") {
            files.push(path);
        }
    }
    files
}

/// Characters, not bytes or lines; a checkout with CRLF line ends counts like one without.
fn over_budget(file: &str, text: &str, advice: &str) -> Option<String> {
    let characters = text.replace("\r\n", "\n").chars().count();
    (characters > BUDGET)
        .then(|| format!("{file}: {characters} characters, more than {BUDGET}; {advice}"))
}

#[test]
fn agents_md_and_its_reference_files_are_small_and_named() {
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
    let full = format!("{}\r\n", "é".repeat(BUDGET - 1));
    write(root, "AGENTS.md", &full);
    write(root, ".hidden/AGENTS.md", &"a".repeat(BUDGET + 1));
    assert_eq!(problems(root), Vec::<String>::new());

    let read = "Before changing X, read docs/agents-md-refs/x.md.";
    write(root, "sub/AGENTS.md", &"a".repeat(BUDGET + 1));
    write(root, "AGENTS.md", read);
    write(root, "docs/agents-md-refs/x.md", &"a".repeat(BUDGET + 1));
    let found = problems(root);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("docs/agents-md-refs/x.md: 8001 characters"));
    assert!(found[0].contains("split it by topic"), "{}", found[0]);
    assert!(found[1].starts_with("sub/AGENTS.md: 8001 characters"));
    assert!(found[1].contains("move what only some tasks need"));
}

#[test]
fn a_reference_file_that_agents_md_does_not_name_fails_with_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "AGENTS.md",
        "Before changing X, read docs/agents-md-refs/x.md.",
    );
    write(root, "docs/agents-md-refs/x.md", "x");
    write(root, "sub/AGENTS.md", "rules");
    write(root, "sub/docs/agents-md-refs/x.md", "x");
    write(root, "docs/agents-md-refs/y.md", "y");

    let found = problems(root);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("docs/agents-md-refs/y.md: AGENTS.md does not name"));
    assert!(found[0].contains("add \"Before changing X, read `docs/agents-md-refs/y.md`\""));
    assert!(found[1].starts_with("sub/docs/agents-md-refs/x.md: AGENTS.md does not name"));
}
