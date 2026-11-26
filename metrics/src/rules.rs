//! Verbosity rules: ast-grep YAML rules run over the raw source. Core rules
//! are embedded in the binary; a project can add local rules.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ast_grep_config::{GlobalRules, RuleConfig, from_yaml_string};
use ast_grep_core::tree_sitter::LanguageExt;
use ast_grep_language::Rust;

use crate::error::Error;
use crate::prod::ProdFile;

/// The core rules, sorted by id. Changing any of them changes `version`.
const CORE: &[&str] = &[
    include_str!("../rules/allow-lint.yml"),
    include_str!("../rules/clone-then-borrow.yml"),
    include_str!("../rules/empty-guard.yml"),
    include_str!("../rules/manual-collect.yml"),
    include_str!("../rules/manual-fold.yml"),
    include_str!("../rules/manual-let-else.yml"),
    include_str!("../rules/needless-collect.yml"),
    include_str!("../rules/string-new.yml"),
];

pub struct Rules(Vec<RuleConfig<Rust>>);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    pub path: PathBuf,
    /// 1-based.
    pub line: usize,
    pub rule: String,
}

impl Rules {
    pub fn ids(&self) -> Vec<String> {
        self.0.iter().map(|r| r.id.clone()).collect()
    }
}

pub fn core() -> Rules {
    let rules = CORE
        .iter()
        .flat_map(|yaml| parse(yaml).expect("core rules are valid"))
        .collect();
    Rules(rules)
}

/// Every `*.yml` and `*.yaml` file in `dir`, in name order.
pub fn load_local(dir: &Path) -> Result<Rules, Error> {
    let config_error = |msg: String| Error::Config(format!("local rules {}: {msg}", dir.display()));
    let entries = fs::read_dir(dir).map_err(|e| config_error(e.to_string()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext == "yml" || ext == "yaml")
        })
        .collect();
    paths.sort();
    let mut rules = Vec::new();
    for path in paths {
        let yaml = fs::read_to_string(&path).map_err(|e| config_error(e.to_string()))?;
        let parsed = parse(&yaml).map_err(|e| config_error(format!("{}: {e}", path.display())))?;
        rules.extend(parsed);
    }
    Ok(Rules(rules))
}

fn parse(yaml: &str) -> Result<Vec<RuleConfig<Rust>>, String> {
    from_yaml_string::<Rust>(yaml, &GlobalRules::default()).map_err(|e| e.to_string())
}

/// One hit per rule and flagged line, kept only on production lines.
pub fn scan(rules: &Rules, f: &ProdFile) -> Vec<Hit> {
    let root = Rust.ast_grep(&f.source);
    let mut hits = BTreeSet::new();
    for rule in &rules.0 {
        for m in root.root().find_all(&rule.matcher) {
            let first = m.start_pos().line() + 1;
            let last = m.end_pos().line() + 1;
            for line in (first..=last).filter(|l| f.lines.contains(l)) {
                hits.insert(Hit {
                    path: f.path.clone(),
                    line,
                    rule: rule.id.clone(),
                });
            }
        }
    }
    hits.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prod::parse_str;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    fn hits(rule: &str, src: &str) -> Vec<usize> {
        let f = parse_str(Path::new("src/x.rs"), src).unwrap();
        scan(&core(), &f)
            .into_iter()
            .filter(|h| h.rule == rule)
            .map(|h| h.line)
            .collect()
    }

    fn in_fn(body: &str) -> String {
        format!("fn f() {{\n{body}\n}}\n")
    }

    #[test]
    fn core_rules_parse() {
        let ids: Vec<String> = core().ids();
        assert_eq!(
            ids,
            [
                "allow-lint",
                "clone-then-borrow",
                "empty-guard",
                "manual-collect",
                "manual-fold",
                "manual-let-else",
                "needless-collect",
                "string-new"
            ]
        );
    }

    #[test]
    fn allow_lint_positive() {
        assert_eq!(hits("allow-lint", "#[allow(dead_code)]\nfn a() {}\n"), [1]);
        assert_eq!(hits("allow-lint", "#[expect(unused)]\nfn a() {}\n"), [1]);
        assert_eq!(
            hits("allow-lint", "#![allow(clippy::all)]\nfn a() {}\n"),
            [1]
        );
    }

    #[test]
    fn allow_lint_cfg_attr() {
        let src = "#[cfg_attr(all(), allow(dead_code))]\nfn a() {}\n";
        assert_eq!(hits("allow-lint", src), [1]);
        let expect = "#[cfg_attr(feature = \"x\", expect(unused))]\nfn a() {}\n";
        assert_eq!(hits("allow-lint", expect), [1]);
        assert!(
            hits(
                "allow-lint",
                "#[cfg_attr(test, derive(Debug))]\nstruct S;\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn allow_lint_negative() {
        assert!(hits("allow-lint", "#[derive(Debug)]\nstruct S;\n").is_empty());
        let in_test =
            "fn a() {}\n#[cfg(test)]\nmod tests {\n    #[allow(unused)]\n    fn b() {}\n}\n";
        assert!(hits("allow-lint", in_test).is_empty());
    }

    #[test]
    fn manual_collect_positive() {
        let vec =
            in_fn("    let mut v = Vec::new();\n    for x in xs {\n        v.push(x * 2);\n    }");
        assert!(hits("manual-collect", &vec).contains(&3));
        let string = in_fn(
            "    let mut s = String::new();\n    for x in xs {\n        s.push_str(x);\n    }",
        );
        assert!(hits("manual-collect", &string).contains(&3));
        let map = in_fn(
            "    let mut m = HashMap::new();\n    for (k, v) in xs {\n        m.insert(k, v);\n    }",
        );
        assert!(hits("manual-collect", &map).contains(&3));
    }

    #[test]
    fn manual_collect_negative() {
        let src = in_fn(
            "    let mut v = Vec::new();\n    for x in xs {\n        if x > 0 { v.push(x) } else { log(x) }\n    }",
        );
        assert!(hits("manual-collect", &src).is_empty());
    }

    #[test]
    fn manual_collect_needs_same_binding() {
        let src =
            in_fn("    let mut v = Vec::new();\n    for x in xs {\n        w.push(x);\n    }");
        assert!(hits("manual-collect", &src).is_empty());
    }

    #[test]
    fn manual_fold_positive() {
        let src = in_fn("    let mut s = 0;\n    for x in xs {\n        s += x;\n    }");
        assert!(hits("manual-fold", &src).contains(&3));
    }

    #[test]
    fn manual_fold_negative() {
        let src =
            in_fn("    let mut s = 0;\n    for x in xs {\n        s += x;\n        log(s);\n    }");
        assert!(hits("manual-fold", &src).is_empty());
    }

    #[test]
    fn empty_guard_positive() {
        let src = in_fn("    if !v.is_empty() {\n        for x in &v { g(x); }\n    }");
        assert_eq!(hits("empty-guard", &src), [2, 3, 4]);
    }

    #[test]
    fn empty_guard_iter_forms() {
        for source in [
            "v",
            "&v",
            "&mut v",
            "v.iter()",
            "v.iter_mut()",
            "v.into_iter()",
        ] {
            let src = in_fn(&format!(
                "    if !v.is_empty() {{\n        for x in {source} {{ g(x); }}\n    }}"
            ));
            assert_eq!(hits("empty-guard", &src), [2, 3, 4], "{source}");
        }
    }

    #[test]
    fn empty_guard_needs_same_collection() {
        let src = in_fn("    if !errs.is_empty() {\n        for l in lines { g(l); }\n    }");
        assert!(hits("empty-guard", &src).is_empty());
    }

    #[test]
    fn empty_guard_negative() {
        let with_else = in_fn(
            "    if !v.is_empty() {\n        for x in &v { g(x); }\n    } else {\n        h();\n    }",
        );
        assert!(hits("empty-guard", &with_else).is_empty());
        let more =
            in_fn("    if !v.is_empty() {\n        for x in &v { g(x); }\n        h();\n    }");
        assert!(hits("empty-guard", &more).is_empty());
    }

    #[test]
    fn needless_collect_positive() {
        for tail in ["len()", "iter()", "into_iter()"] {
            let src = in_fn(&format!(
                "    let n = xs.iter().collect::<Vec<_>>().{tail};"
            ));
            assert_eq!(hits("needless-collect", &src), [2], "{tail}");
        }
    }

    #[test]
    fn needless_collect_negative() {
        let src = in_fn("    let v: Vec<_> = xs.iter().collect();");
        assert!(hits("needless-collect", &src).is_empty());
    }

    #[test]
    fn manual_let_else_positive() {
        let wild = in_fn("    let x = match o { Some(x) => x, _ => return };");
        assert_eq!(hits("manual-let-else", &wild), [2]);
        let none = in_fn(
            "    let x = match o {\n        Some(x) => x,\n        None => return 0,\n    };",
        );
        assert_eq!(hits("manual-let-else", &none), [2, 3, 4, 5]);
    }

    #[test]
    fn manual_let_else_negative() {
        let src = in_fn("    let x = match o { Some(x) => x, None => 0 };");
        assert!(hits("manual-let-else", &src).is_empty());
    }

    #[test]
    fn string_new_positive() {
        assert_eq!(
            hits("string-new", &in_fn("    let a = String::from(\"\");")),
            [2]
        );
        assert_eq!(
            hits("string-new", &in_fn("    let a = \"\".to_string();")),
            [2]
        );
    }

    #[test]
    fn string_new_negative() {
        assert!(hits("string-new", &in_fn("    let a = String::from(\"a\");")).is_empty());
    }

    #[test]
    fn clone_then_borrow_positive() {
        assert_eq!(hits("clone-then-borrow", &in_fn("    g(&x.clone());")), [2]);
    }

    #[test]
    fn clone_then_borrow_negative() {
        assert!(hits("clone-then-borrow", &in_fn("    g(x.clone());")).is_empty());
    }

    #[test]
    fn line_numbers_one_based() {
        assert_eq!(hits("allow-lint", "#[allow(x)]\nfn a() {}\n"), [1]);
    }

    #[test]
    fn multi_line_match_flags_each_line() {
        let src =
            in_fn("    let x = match o {\n        Some(x) => x,\n        _ => return,\n    };");
        let f = parse_str(Path::new("src/x.rs"), &src).unwrap();
        let n = scan(&core(), &f)
            .iter()
            .filter(|h| h.rule == "manual-let-else")
            .count();
        assert_eq!(n, 4);
    }

    #[test]
    fn local_rules_load() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("todo.yml"),
            "id: no-todo\nlanguage: rust\nrule:\n  pattern: todo!()\n",
        )
        .unwrap();
        assert_eq!(load_local(dir.path()).unwrap().ids(), ["no-todo"]);

        fs::write(
            dir.path().join("py.yml"),
            "id: py\nlanguage: python\nrule:\n  pattern: pass\n",
        )
        .unwrap();
        assert!(matches!(load_local(dir.path()), Err(Error::Config(_))));

        let missing = dir.path().join("nope");
        assert!(matches!(load_local(&missing), Err(Error::Config(_))));
    }
}
