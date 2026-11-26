//! Which files count as production code.

use std::path::{Path, PathBuf};

use walkdir::{DirEntry, WalkDir};

use crate::config::Config;
use crate::error::Error;

const EXCLUDED_DIRS: &[&str] = &["target", "tests", "benches", "examples"];
const NON_TEST_DIRS: &[&str] = &["target", "benches", "examples"];

/// Production `.rs` files under `root`, relative to it and sorted.
/// `.gitignore` is deliberately not read: a candidate must not be able to
/// hide code from measurement by editing it.
pub fn discover(root: &Path, cfg: &Config) -> Result<Vec<PathBuf>, Error> {
    let files = walk(root, EXCLUDED_DIRS)?;
    Ok(files
        .into_iter()
        .filter(|rel| is_production(rel, cfg))
        .collect())
}

/// `.rs` files under a `tests` directory, skipping the same hidden and
/// `target`, `benches` and `examples` directories. `paths.exclude` applies;
/// `paths.include` does not, because it usually names source directories.
pub fn discover_tests(root: &Path, cfg: &Config) -> Result<Vec<PathBuf>, Error> {
    let files = walk(root, NON_TEST_DIRS)?;
    Ok(files
        .into_iter()
        .filter(|rel| {
            is_rust(rel)
                && rel.components().any(|c| c.as_os_str() == "tests")
                && !cfg.exclude.is_match(rel)
        })
        .collect())
}

/// Every file under `root`, relative to it and sorted, skipping hidden
/// directories and the named ones.
fn walk(root: &Path, skipped_dirs: &[&str]) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !is_skipped(e, skipped_dirs));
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
        files.push(rel.to_path_buf());
    }
    files.sort();
    Ok(files)
}

fn is_skipped(entry: &DirEntry, skipped_dirs: &[&str]) -> bool {
    let name = entry.file_name().to_string_lossy();
    name.starts_with('.') || (entry.file_type().is_dir() && skipped_dirs.contains(&name.as_ref()))
}

fn is_rust(rel: &Path) -> bool {
    rel.extension().is_some_and(|ext| ext == "rs")
}

fn is_production(rel: &Path, cfg: &Config) -> bool {
    let is_build_script = rel.file_name().is_some_and(|name| name == "build.rs");
    let included = cfg.include.as_ref().is_none_or(|set| set.is_match(rel));
    is_rust(rel) && !is_build_script && included && !cfg.exclude.is_match(rel)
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
            fs::write(dir.path().join("keel-metrics.toml"), toml).unwrap();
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
    fn test_files() {
        let dir = tree(Some("[paths]\nexclude = [\"crates/xtask/**\"]\n"));
        for rel in ["src/tests/m.rs", "crates/xtask/tests/t.rs"] {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "fn x() {}\n").unwrap();
        }
        let cfg = config::load(dir.path()).unwrap();
        assert_eq!(
            discover_tests(dir.path(), &cfg).unwrap(),
            paths(&["src/tests/m.rs", "tests/t.rs"])
        );
    }

    #[test]
    fn gitignore_is_ignored() {
        let dir = tree(None);
        fs::write(dir.path().join(".gitignore"), "src/\n").unwrap();
        assert!(found(dir.path()).contains(&PathBuf::from("src/lib.rs")));
    }
}
