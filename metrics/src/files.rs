//! Which files count as production code.

use std::path::{Path, PathBuf};

use walkdir::{DirEntry, WalkDir};

use crate::config::Config;
use crate::error::Error;

const EXCLUDED_DIRS: &[&str] = &["target", "tests", "benches", "examples"];

/// Production `.rs` files under `root`, relative to it and sorted.
/// `.gitignore` is deliberately not read: a candidate must not be able to
/// hide code from measurement by editing it.
pub fn discover(root: &Path, cfg: &Config) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !is_skipped_dir_or_hidden(e));
    for entry in walker {
        let entry = entry.map_err(|e| Error::Io {
            path: e.path().unwrap_or(root).to_path_buf(),
            message: e.to_string(),
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .expect("walk stays under root");
        if is_production(rel, cfg) {
            files.push(rel.to_path_buf());
        }
    }
    files.sort();
    Ok(files)
}

fn is_skipped_dir_or_hidden(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    name.starts_with('.') || (entry.file_type().is_dir() && EXCLUDED_DIRS.contains(&name.as_ref()))
}

fn is_production(rel: &Path, cfg: &Config) -> bool {
    let is_rust = rel.extension().is_some_and(|ext| ext == "rs");
    let is_build_script = rel.file_name().is_some_and(|name| name == "build.rs");
    let included = cfg.include.as_ref().is_none_or(|set| set.is_match(rel));
    is_rust && !is_build_script && included && !cfg.exclude.is_match(rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use std::fs;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    const TREE: &[&str] = &[
        "src/lib.rs",
        "src/a/b.rs",
        "build.rs",
        "tests/t.rs",
        "benches/b.rs",
        "examples/e.rs",
        "target/debug/x.rs",
        ".worktrees/c/src/lib.rs",
        "src/.hidden/h.rs",
        "notes.txt",
        "crates/xtask/src/main.rs",
    ];

    fn tree(toml: Option<&str>) -> TempDir {
        let dir = TempDir::new().unwrap();
        for rel in TREE {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "fn x() {}\n").unwrap();
        }
        if let Some(toml) = toml {
            fs::write(dir.path().join("slop-metrics.toml"), toml).unwrap();
        }
        dir
    }

    fn found(dir: &Path) -> Vec<PathBuf> {
        discover(dir, &config::load(dir).unwrap()).unwrap()
    }

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn default_excludes() {
        let dir = tree(None);
        assert_eq!(
            found(dir.path()),
            paths(&["crates/xtask/src/main.rs", "src/a/b.rs", "src/lib.rs"])
        );
    }

    #[test]
    fn include_narrows() {
        let dir = tree(Some("[paths]\ninclude = [\"src\"]\n"));
        assert_eq!(found(dir.path()), paths(&["src/a/b.rs", "src/lib.rs"]));
    }

    #[test]
    fn exclude_widens() {
        let dir = tree(Some("[paths]\nexclude = [\"crates/xtask/**\"]\n"));
        assert_eq!(found(dir.path()), paths(&["src/a/b.rs", "src/lib.rs"]));
    }

    #[test]
    fn gitignore_is_ignored() {
        let dir = tree(None);
        fs::write(dir.path().join(".gitignore"), "src/\n").unwrap();
        assert!(found(dir.path()).contains(&PathBuf::from("src/lib.rs")));
    }
}
