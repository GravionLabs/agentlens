//! Helpers for adapter tests: build a throw-away home directory from fixtures.
#![allow(dead_code)]

pub mod generate;

use std::fs;
use std::path::{Path, PathBuf};

use agentlens_core::env::Env;
use tempfile::TempDir;

/// A temporary home directory that is deleted on drop.
pub struct TempHome {
    dir: TempDir,
}

impl TempHome {
    pub fn new() -> Self {
        TempHome {
            dir: tempfile::tempdir().expect("create temp dir"),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Writes `contents` to `rel` (relative to home), creating parent directories.
    pub fn write(&self, rel: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        // With the separator of the platform, as the adapters report a path.
        let mut path = self.dir.path().to_path_buf();
        path.extend(rel.split('/'));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    /// Copies a file from `tests/fixtures/<fixture>` to `rel` in the home directory.
    pub fn copy_fixture(&self, fixture: &str, rel: &str) -> PathBuf {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture);
        self.write(
            rel,
            fs::read(&src).unwrap_or_else(|e| panic!("read fixture {}: {e}", src.display())),
        )
    }

    /// Sets the modification time of the file at `path` to the RFC 3339 instant `at`.
    pub fn set_modified(&self, path: &Path, at: &str) {
        let at: jiff::Timestamp = at.parse().expect("an instant");
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(at.into()))
            .expect("set the modification time");
    }

    pub fn env(&self) -> Env {
        Env::for_home(self.dir.path())
    }
}

impl Default for TempHome {
    fn default() -> Self {
        Self::new()
    }
}
