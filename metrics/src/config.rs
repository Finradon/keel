//! The optional per-project config, `<dir>/keel-metrics.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Deserialize;

use crate::error::Error;

pub const FILE_NAME: &str = "keel-metrics.toml";

pub struct Config {
    /// When set, only files matching it are measured.
    pub include: Option<GlobSet>,
    /// Added to the default excludes.
    pub exclude: GlobSet,
    /// Absolute path of the local ast-grep rule directory.
    pub local_rules: Option<PathBuf>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    paths: RawPaths,
    #[serde(default)]
    rules: RawRules,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPaths {
    #[serde(default)]
    include: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawRules {
    local: Option<String>,
}

pub fn load(root: &Path) -> Result<Config, Error> {
    let path = root.join(FILE_NAME);
    let raw: RawConfig = match fs::read_to_string(&path) {
        Ok(text) => {
            toml::from_str(&text).map_err(|e| Error::Config(format!("{FILE_NAME}: {e}")))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => RawConfig::default(),
        Err(e) => {
            return Err(Error::Io {
                path,
                message: e.to_string(),
            });
        }
    };
    let include = if raw.paths.include.is_empty() {
        None
    } else {
        Some(glob_set(&raw.paths.include)?)
    };
    Ok(Config {
        include,
        exclude: glob_set(&raw.paths.exclude)?,
        local_rules: raw.rules.local.map(|dir| root.join(dir)),
    })
}

/// Each pattern also matches everything below it, so directory globs work.
fn glob_set(patterns: &[String]) -> Result<GlobSet, Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let trimmed = pattern.trim_end_matches('/');
        for p in [trimmed.to_string(), format!("{trimmed}/**")] {
            let glob =
                Glob::new(&p).map_err(|e| Error::Config(format!("glob {pattern:?}: {e}")))?;
            builder.add(glob);
        }
    }
    builder.build().map_err(|e| Error::Config(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use std::fs;
    use tempfile::TempDir;

    fn project(toml: &str) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("keel-metrics.toml"), toml).unwrap();
        dir
    }

    #[test]
    fn missing_file_gives_default() {
        let dir = TempDir::new().unwrap();
        let cfg = load(dir.path()).unwrap();
        assert!(cfg.include.is_none());
        assert!(cfg.exclude.is_empty());
        assert!(cfg.local_rules.is_none());
    }

    #[test]
    fn unknown_key_is_config_error() {
        let dir = project("[paths]\nfoo = 1\n");
        assert!(matches!(load(dir.path()), Err(Error::Config(_))));
    }

    #[test]
    fn bad_glob_is_config_error() {
        let dir = project("[paths]\ninclude = [\"a/[b\"]\n");
        assert!(matches!(load(dir.path()), Err(Error::Config(_))));
    }

    #[test]
    fn local_rules_resolved_against_root() {
        let dir = project("[rules]\nlocal = \".keel-rules\"\n");
        let cfg = load(dir.path()).unwrap();
        assert_eq!(cfg.local_rules, Some(dir.path().join(".keel-rules")));
    }
}
